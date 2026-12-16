"""Primitives shared by every SQLite database that stores embeddings with ``sqlite-vec``.

They are the small, stable pieces: how an embedding profile is fingerprinted, how
its table is named, how a vector is serialized, how the extension is loaded and
how a nearest-neighbour query is written. What each database does with them (the
memory's background reindex, the project index's embedding cache) stays with that
database.
"""
from __future__ import annotations

import hashlib
import re
import sqlite3
import struct
from typing import Any


def profile_fingerprint(model: str, base_url: str | None) -> str:
    """Identify an embedding profile: a different URL or model means incompatible vectors."""
    raw = f"{base_url or ''}\0{model}"
    return hashlib.sha256(raw.encode("utf-8")).hexdigest()[:20]


def table_name(prefix: str, fingerprint: str) -> str:
    """Name of the ``vec0`` table that holds the vectors of one profile."""
    return prefix + re.sub(r"[^a-f0-9]", "", fingerprint)


def serialize(vector: list[float]) -> bytes:
    """float32 values in the machine's byte order, which is little-endian on every supported target."""
    return struct.pack(f"{len(vector)}f", *vector)


def table_exists(connection: sqlite3.Connection, table: str) -> bool:
    return connection.execute("SELECT 1 FROM sqlite_master WHERE type='table' AND name=?", (table,)).fetchone() is not None


def import_sqlite_vec() -> Any | None:
    """Return the ``sqlite_vec`` module, or ``None`` if it is not installed."""
    try:
        import sqlite_vec
    except ImportError:
        return None
    return sqlite_vec


def load_extension(connection: sqlite3.Connection, module: Any) -> None:
    """Load ``sqlite-vec`` into *connection*, leaving extension loading disabled again even on failure."""
    try:
        connection.enable_load_extension(True)
        module.load(connection)
    finally:
        try:
            connection.enable_load_extension(False)
        except sqlite3.Error:
            pass


def create_table(connection: sqlite3.Connection, table: str, dimension: int, auxiliary: str = "") -> None:
    """Create a ``vec0`` table of *dimension* floats; *auxiliary* adds columns such as ``+initiative TEXT``."""
    columns = f"embedding float[{int(dimension)}]" + (f", {auxiliary}" if auxiliary else "")
    connection.execute(f"CREATE VIRTUAL TABLE {table} USING vec0({columns})")


def nearest(connection: sqlite3.Connection, table: str, vector: list[float], k: int) -> list[tuple[int, float]]:
    """Return up to *k* ``(rowid, distance)`` pairs, closest first."""
    rows = connection.execute(
        f"SELECT rowid, distance FROM {table} WHERE embedding MATCH ? AND k = ? ORDER BY distance",
        (serialize(vector), k),
    ).fetchall()
    return [(int(row[0]), float(row[1])) for row in rows]
