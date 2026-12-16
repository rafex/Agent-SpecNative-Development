"""Rebuildable SQLite index of ``spec-native/``, fed by the SpecNative MCP.

The Markdown files stay the source of truth. This index is a derived copy that
answers structural questions (which tasks are ready, what depends on what, which
tasks touch a file) without opening documents. It is rebuilt whole into a
temporary file and swapped in, so an interrupted build never damages the
previous index, and it can be deleted at any time.
"""
from __future__ import annotations

import hashlib
import json
import os
import sqlite3
from dataclasses import dataclass, field
from datetime import datetime, timezone
from pathlib import Path
from typing import Any, Callable

from .chunks import split_document
from .database import database_path, migrate, schema_directory

Export = Callable[[bool], str]
"""Calls the MCP ``export_index`` tool; the argument is ``detailed``."""

MISSING_TASKS_WARNING = (
    "El MCP no exporta tareas ni decisiones (hace falta un framework con export_index(detailed)); "
    "se indexaron sólo las specs."
)


@dataclass
class IndexReport:
    path: Path
    counts: dict[str, int]
    source_hash: str
    warnings: list[str] = field(default_factory=list)
    dangling_dependencies: int = 0


def index_path(repo: Path) -> Path:
    return database_path(repo, "index")


def mcp_export(call: Callable[..., Any]) -> Export:
    """Adapt ``SpecNativeMcp.call`` to the :data:`Export` signature."""
    def export(detailed: bool) -> str:
        result = call("export_index", detailed=True) if detailed else call("export_index")
        return result if isinstance(result, str) else json.dumps(result)
    return export


def fetch_source(export: Export) -> tuple[dict[str, Any], list[str]]:
    """Ask the MCP for everything it can export, degrading with a warning if it cannot.

    An MCP that predates ``detailed`` either rejects the argument or ignores it;
    both cases end with no ``tasks`` key and a warning, never with an error.
    """
    try:
        data = json.loads(export(True))
    except Exception:
        data = json.loads(export(False))
    if "tasks" not in data:
        return data, [MISSING_TASKS_WARNING]
    return data, []


@dataclass
class Document:
    path: str
    kind: str
    doc_id: str | None
    text: str


@dataclass
class Snapshot:
    data: dict[str, Any]
    documents: list[Document]
    warnings: list[str]

    @property
    def digest(self) -> str:
        """Hash of the export and of every document, so a prose edit makes the index stale."""
        content = {document.path: hashlib.sha256(document.text.encode("utf-8")).hexdigest() for document in self.documents}
        payload = json.dumps({"export": self.data, "documents": content}, sort_keys=True, ensure_ascii=False)
        return hashlib.sha256(payload.encode("utf-8")).hexdigest()


def read_documents(repo: Path, data: dict[str, Any]) -> tuple[list[Document], list[str]]:
    """Read the Markdown files the MCP declared in its export; never any other path."""
    declared = (
        [("spec", item["_path"], item.get("id")) for item in data.get("specs", []) if item.get("_path")]
        + [("tasks", item["_path"], item.get("initiative")) for item in data.get("task_files", []) if item.get("_path")]
        + [("decision", item["_path"], item.get("id")) for item in data.get("decisions", []) if item.get("_path")]
    )
    root = repo.resolve()
    documents, warnings, seen = [], [], set()
    for kind, relative, doc_id in declared:
        if relative in seen:
            continue
        seen.add(relative)
        path = (root / relative).resolve()
        if not path.is_relative_to(root):
            warnings.append(f"Se ignoró {relative}: queda fuera del repositorio.")
        elif not path.is_file():
            warnings.append(f"No se encontró {relative}, declarado por el MCP.")
        else:
            documents.append(Document(relative, kind, doc_id, path.read_text(encoding="utf-8")))
    return documents, warnings


def snapshot(repo: Path, export: Export) -> Snapshot:
    """Everything an index is built from: the MCP export plus the text of the documents it names."""
    data, warnings = fetch_source(export)
    documents, missing = read_documents(repo, data)
    return Snapshot(data, documents, warnings + missing)


def _initiative_of(path: str) -> str:
    return Path(path).parent.name


def _populate(connection: sqlite3.Connection, data: dict[str, Any]) -> dict[str, int]:
    spec_of_initiative = {
        task_file.get("initiative") or _initiative_of(task_file["_path"]): task_file.get("spec_id")
        for task_file in data.get("task_files", [])
    }
    for spec in data.get("specs", []):
        if not spec.get("id"):
            continue
        connection.execute(
            "INSERT OR REPLACE INTO specs VALUES (?, ?, ?, ?, ?, ?, ?)",
            (spec["id"], _initiative_of(spec["_path"]), spec.get("state"), spec.get("owner"),
             spec.get("created_at"), spec.get("updated_at"), spec["_path"]),
        )
        for relation in ("related_tasks", "related_decisions"):
            for target in spec.get(relation) or []:
                connection.execute("INSERT OR IGNORE INTO links VALUES (?, ?, ?)", (spec["id"], target, relation))
    for task in data.get("tasks", []):
        connection.execute(
            "INSERT OR REPLACE INTO tasks VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            (task["id"], task["initiative"], spec_of_initiative.get(task["initiative"]), task.get("title") or task["id"],
             task.get("state") or "todo", task.get("priority"), task.get("owner"), task.get("source") or ""),
        )
        for dependency in task.get("dependencies") or []:
            connection.execute("INSERT OR IGNORE INTO task_dependencies VALUES (?, ?)", (task["id"], dependency))
        for path in task.get("expected_files") or []:
            connection.execute("INSERT OR IGNORE INTO task_files VALUES (?, ?)", (task["id"], path))
    for decision in data.get("decisions", []):
        if not decision.get("id"):
            continue
        connection.execute(
            "INSERT OR REPLACE INTO decisions VALUES (?, ?, ?, ?)",
            (decision["id"], decision.get("title"), decision.get("status"), decision["_path"]),
        )
        for relation in ("related_specs", "related_tasks"):
            for target in decision.get(relation) or []:
                connection.execute("INSERT OR IGNORE INTO links VALUES (?, ?, ?)", (decision["id"], target, relation))
    return {
        table: connection.execute(f"SELECT COUNT(*) FROM {table}").fetchone()[0]
        for table in ("specs", "tasks", "task_dependencies", "decisions", "links")
    }


def _populate_chunks(connection: sqlite3.Connection, documents: list[Document]) -> int:
    for document in documents:
        ids: dict[int, int] = {}
        for chunk in split_document(document.text, Path(document.path).stem):
            cursor = connection.execute(
                "INSERT INTO chunks (parent_id, level, doc_path, doc_id, kind, heading, position, text, text_hash) "
                "VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
                (ids.get(chunk.parent), chunk.level, document.path, document.doc_id, document.kind,
                 chunk.heading, chunk.position, chunk.text, chunk.text_hash),
            )
            ids[chunk.position] = cursor.lastrowid
    connection.execute("INSERT INTO chunks_fts(chunks_fts) VALUES ('rebuild')")
    return connection.execute("SELECT COUNT(*) FROM chunks").fetchone()[0]


def build(repo: Path, export: Export) -> IndexReport:
    """Rebuild the index of *repo* from the MCP, replacing the old file atomically."""
    captured = snapshot(repo, export)
    data, warnings, digest = captured.data, captured.warnings, captured.digest
    target = index_path(repo)
    target.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
    scratch = target.with_name(target.name + ".building")
    scratch.unlink(missing_ok=True)
    connection = sqlite3.connect(scratch)
    try:
        migrate(connection, schema_directory("index"))
        with connection:
            counts = _populate(connection, data)
            counts["chunks"] = _populate_chunks(connection, captured.documents)
            dangling = connection.execute("SELECT COUNT(*) FROM dangling_dependencies").fetchone()[0]
            meta = {
                "source_hash": digest,
                "built_at": datetime.now(timezone.utc).isoformat(),
                "counts": json.dumps(counts),
                "warnings": json.dumps(warnings, ensure_ascii=False),
            }
            connection.executemany("INSERT INTO meta VALUES (?, ?)", meta.items())
    except BaseException:
        connection.close()
        scratch.unlink(missing_ok=True)
        raise
    connection.close()
    os.chmod(scratch, 0o600)
    os.replace(scratch, target)
    return IndexReport(target, counts, digest, warnings, dangling)


def is_current(repo: Path, export: Export) -> tuple[bool, str]:
    """Return ``(up_to_date, reason)`` comparing the stored hash with the MCP's current export."""
    target = index_path(repo)
    if not target.exists():
        return False, "no existe: ejecuta `asn index build`"
    connection = sqlite3.connect(target)
    try:
        row = connection.execute("SELECT value FROM meta WHERE key = 'source_hash'").fetchone()
        built = connection.execute("SELECT value FROM meta WHERE key = 'built_at'").fetchone()
    except sqlite3.Error:
        return False, "no se puede leer: ejecuta `asn index build`"
    finally:
        connection.close()
    if row and row[0] == snapshot(repo, export).digest:
        return True, f"al día (construido {built[0] if built else '?'})"
    return False, "desactualizado: ejecuta `asn index build`"
