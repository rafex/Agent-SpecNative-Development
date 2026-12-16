"""Versioned SQLite schemas shared by every implementation of the agent.

Each database keeps its schema in numbered ``.sql`` files, one directory per
database, and records the last applied number in ``PRAGMA user_version``. The
algorithm below is the contract documented in ``docs/sqlite-contract.md``; the
agent written in Rust implements the same few steps against the same files.
"""
from __future__ import annotations

import re
import sqlite3
from importlib import resources
from pathlib import Path

MIGRATION_NAME = re.compile(r"^(\d{4})_[a-z0-9_]+\.sql$")


class MigrationError(RuntimeError):
    """The schema files or the database cannot be reconciled."""


def schema_directory(name: str) -> Path:
    """Directory with the packaged migrations of the database called *name*."""
    return Path(str(resources.files("specnative_pilot") / "resources" / "sql" / name))


def migration_files(directory: Path) -> list[tuple[int, Path]]:
    """Return ``(number, path)`` for every migration, in order, rejecting gaps."""
    found = []
    for path in sorted(directory.glob("*.sql")):
        match = MIGRATION_NAME.match(path.name)
        if not match:
            raise MigrationError(f"Nombre de migración no válido: {path.name}")
        found.append((int(match.group(1)), path))
    numbers = [number for number, _ in found]
    if numbers != list(range(1, len(numbers) + 1)):
        raise MigrationError(f"Las migraciones de {directory.name} deben numerarse 0001, 0002… sin huecos")
    return found


def user_version(connection: sqlite3.Connection) -> int:
    return connection.execute("PRAGMA user_version").fetchone()[0]


def _user_tables(connection: sqlite3.Connection) -> set[str]:
    rows = connection.execute("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'")
    return {row[0] for row in rows}


def _adopt_legacy(connection: sqlite3.Connection, baseline: Path) -> None:
    """Add the columns a pre-versioning database lacks, as the baseline defines them.

    The expected columns come from the baseline file itself, applied to a scratch
    in-memory database, so there is no second list of columns to keep in step.
    """
    reference = sqlite3.connect(":memory:")
    try:
        reference.executescript(baseline.read_text(encoding="utf-8"))
        for table in _user_tables(reference) & _user_tables(connection):
            have = {row[1] for row in connection.execute(f'PRAGMA table_info("{table}")')}
            for _, name, kind, notnull, default, primary_key in reference.execute(f'PRAGMA table_info("{table}")'):
                if name in have:
                    continue
                if primary_key or (notnull and default is None):
                    raise MigrationError(f"No se puede adoptar {table}.{name}: falta y no admite valor por defecto")
                declaration = f'"{name}" {kind}' + (" NOT NULL" if notnull else "")
                if default is not None:
                    declaration += f" DEFAULT {default}"
                connection.execute(f'ALTER TABLE "{table}" ADD COLUMN {declaration}')
    finally:
        reference.close()


def migrate(connection: sqlite3.Connection, directory: Path) -> int:
    """Bring *connection* to the latest schema in *directory*; return the version reached.

    * A database already at the newest version is left alone.
    * A database stamped with a newer version than the files know is refused: it
      was written by a newer agent and must not be touched.
    * A database without a version that already holds tables was created before
      versioning: its missing columns are added from the baseline, then it is
      migrated like any other.
    * Each migration runs in its own transaction together with the version bump.
    """
    migrations = migration_files(directory)
    if not migrations:
        raise MigrationError(f"No hay migraciones en {directory}")
    latest = migrations[-1][0]
    current = user_version(connection)
    if current > latest:
        raise MigrationError(f"La base tiene la versión {current} y este agente sólo conoce hasta la {latest}")
    if current == 0 and _user_tables(connection):
        _adopt_legacy(connection, migrations[0][1])
        connection.commit()
    for number, path in migrations:
        if number <= current:
            continue
        script = path.read_text(encoding="utf-8")
        try:
            connection.executescript(f"BEGIN;\n{script}\nPRAGMA user_version = {number};\nCOMMIT;")
        except sqlite3.Error as error:
            if connection.in_transaction:
                connection.rollback()
            raise MigrationError(f"Falló {path.name}: {error}") from error
    return latest


def database_path(repo: Path, name: str) -> Path:
    """Where the database called *name* lives inside *repo*: ``.specnative/agent/<name>.sqlite3``."""
    return repo / ".specnative" / "agent" / f"{name}.sqlite3"


def describe_schema(directory: Path) -> str:
    """Deterministic listing of the schema the migrations in *directory* produce.

    It is what ``docs/sqlite-contract.md`` publishes, so another implementation of
    the agent can compare its own result against it, and a test keeps the two equal.
    """
    connection = sqlite3.connect(":memory:")
    try:
        version = migrate(connection, directory)
        lines = [f"user_version = {version}"]
        objects = connection.execute(
            "SELECT type, name, tbl_name FROM sqlite_master "
            "WHERE type IN ('table', 'view', 'index') AND name NOT LIKE 'sqlite_%' "
            "ORDER BY CASE type WHEN 'table' THEN 0 WHEN 'view' THEN 1 ELSE 2 END, name"
        ).fetchall()
        virtual = {name: sql for kind, name, sql in connection.execute(
            "SELECT type, name, sql FROM sqlite_master WHERE sql LIKE 'CREATE VIRTUAL TABLE%'")}
        for kind, name, table in objects:
            if any(name.startswith(f"{owner}_") for owner in virtual):
                continue  # shadow tables that SQLite creates for a virtual table
            if name in virtual:
                lines.append("virtual " + " ".join(virtual[name].split()))
            elif kind == "table":
                lines.append(f"table {name}")
                for _, column, declared, notnull, default, primary_key in connection.execute(f'PRAGMA table_info("{name}")'):
                    flags = (" NOT NULL" if notnull else "") + (f" DEFAULT {default}" if default is not None else "")
                    lines.append(f"  {column} {declared}{flags}{' PRIMARY KEY' if primary_key else ''}")
                for _, index, unique, origin, _ in connection.execute(f'PRAGMA index_list("{name}")'):
                    if unique and origin == "u":
                        columns = ", ".join(row[2] for row in connection.execute(f'PRAGMA index_info("{index}")'))
                        lines.append(f"  UNIQUE ({columns})")
            elif kind == "view":
                lines.append(f"view {name}")
            else:
                lines.append(f"index {name} ON {table}")
        return "\n".join(lines)
    finally:
        connection.close()
