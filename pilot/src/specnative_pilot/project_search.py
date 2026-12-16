"""Search the project index by words (FTS5) and return paragraphs with where they come from."""
from __future__ import annotations

import re
import sqlite3
from dataclasses import dataclass
from pathlib import Path

from .project_index import index_path

WORD = re.compile(r"\w+", re.UNICODE)
IDENTIFIER = re.compile(r"\w+(?:-\w+)+", re.UNICODE)
HEADING_WEIGHT, TEXT_WEIGHT = 5.0, 1.0


class IndexNotReady(RuntimeError):
    """The index is missing or was built before search existed."""


@dataclass(frozen=True)
class Hit:
    path: str
    heading: str
    snippet: str
    score: float
    kind: str
    doc_id: str | None


def fts_query(text: str) -> str | None:
    """Turn free text into a safe FTS5 query: every word, plus each hyphenated identifier as a phrase.

    Words are quoted so that characters FTS5 treats as syntax (``-``, ``:``, ``"``)
    in something like ``TASK-BASE-0003`` cannot break or change the query. Terms are
    OR-ed and ranked by bm25, so rare words weigh more than common ones.
    """
    words = list(dict.fromkeys(WORD.findall(text)))
    if not words:
        return None
    phrases = [" ".join(WORD.findall(identifier)) for identifier in dict.fromkeys(IDENTIFIER.findall(text))]
    return " OR ".join([f'"{word}"' for word in words] + [f'"{phrase}"' for phrase in phrases])


def search(repo: Path, query: str, limit: int = 5) -> list[Hit]:
    match = fts_query(query)
    path = index_path(repo)
    if not path.exists():
        raise IndexNotReady("el índice no existe: ejecuta `asn index build`")
    if match is None:
        return []
    connection = sqlite3.connect(f"file:{path}?mode=ro", uri=True)
    try:
        rows = connection.execute(
            "SELECT c.doc_path, c.heading, snippet(chunks_fts, 1, '«', '»', '…', 24), "
            f"bm25(chunks_fts, {HEADING_WEIGHT}, {TEXT_WEIGHT}), c.kind, c.doc_id "
            "FROM chunks_fts JOIN chunks c ON c.id = chunks_fts.rowid "
            "WHERE chunks_fts MATCH ? ORDER BY 4 LIMIT ?",
            (match, limit),
        ).fetchall()
    except sqlite3.OperationalError as error:
        raise IndexNotReady("el índice no tiene búsqueda: ejecuta `asn index build`") from error
    finally:
        connection.close()
    return [Hit(path, heading, snippet.replace("\n", " "), score, kind, doc_id)
            for path, heading, snippet, score, kind, doc_id in rows]
