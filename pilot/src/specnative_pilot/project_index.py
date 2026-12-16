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


def source_hash(data: dict[str, Any]) -> str:
    return hashlib.sha256(json.dumps(data, sort_keys=True, ensure_ascii=False).encode("utf-8")).hexdigest()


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


def build(repo: Path, export: Export) -> IndexReport:
    """Rebuild the index of *repo* from the MCP, replacing the old file atomically."""
    data, warnings = fetch_source(export)
    digest = source_hash(data)
    target = index_path(repo)
    target.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
    scratch = target.with_name(target.name + ".building")
    scratch.unlink(missing_ok=True)
    connection = sqlite3.connect(scratch)
    try:
        migrate(connection, schema_directory("index"))
        with connection:
            counts = _populate(connection, data)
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
    data, _ = fetch_source(export)
    if row and row[0] == source_hash(data):
        return True, f"al día (construido {built[0] if built else '?'})"
    return False, "desactualizado: ejecuta `asn index build`"
