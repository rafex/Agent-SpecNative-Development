"""Split a Markdown document into the three linked levels of the search strategy (DEC-0005).

* **document**: the entry key. Its text is the title, the outline of its titles and
  the opening of its prose, cut to ``MAX_CHARS``.
* **heading**: one per title, with the text that sits directly under it.
* **paragraph**: each paragraph under a title. A paragraph larger than
  ``MAX_CHARS`` is cut at line boundaries so that it fits an embedding model.

Every chunk names its parent by position in the returned list. Headings inside
fenced code blocks are not headings, and blank lines inside them do not split a
paragraph. A heading carries its ancestors ("SPEC.md > Requisitos") so a chunk says
where it comes from.
"""
from __future__ import annotations

import hashlib
import re
from dataclasses import dataclass

MAX_CHARS = 1500
PREAMBLE = "(inicio)"
DOCUMENT, HEADING_LEVEL, PARAGRAPH = "document", "heading", "paragraph"
HEADING = re.compile(r"^(#{1,6})\s+(.+?)\s*#*\s*$")
FENCE = re.compile(r"^\s*(```|~~~)")


@dataclass(frozen=True)
class Chunk:
    level: str
    heading: str
    text: str
    position: int
    text_hash: str
    parent: int | None


def content_hash(heading: str, text: str) -> str:
    """Identity of what would be embedded. Equal for a one-paragraph title and its paragraph."""
    return hashlib.sha256(f"{heading}\n{text}".encode("utf-8")).hexdigest()


def _cut(paragraph: str, limit: int) -> list[str]:
    """Cut one oversized paragraph at line boundaries, and inside a line only if it must."""
    pieces, current = [], ""
    for line in paragraph.split("\n"):
        while len(line) > limit:
            if current:
                pieces.append(current)
                current = ""
            pieces.append(line[:limit])
            line = line[limit:]
        if current and len(current) + 1 + len(line) > limit:
            pieces.append(current)
            current = line
        else:
            current = f"{current}\n{line}" if current else line
    if current:
        pieces.append(current)
    return pieces


def _paragraphs(lines: list[str]) -> list[str]:
    """Blocks separated by blank lines; a fenced block is never split."""
    blocks, current, in_fence = [], [], False
    for line in lines:
        if FENCE.match(line):
            in_fence = not in_fence
        if not line.strip() and not in_fence:
            if current:
                blocks.append("\n".join(current).strip())
                current = []
        else:
            current.append(line)
    if current:
        blocks.append("\n".join(current).strip())
    return [block for block in blocks if block]


def _sections(text: str) -> tuple[str | None, list[tuple[str, list[str]]]]:
    """Return the first level-1 title and the ``(heading path, lines)`` of every section."""
    sections: list[tuple[str, list[str]]] = []
    stack: list[tuple[int, str]] = []
    title, heading, lines, in_fence = None, PREAMBLE, [], False
    for line in text.splitlines():
        if FENCE.match(line):
            in_fence = not in_fence
        match = None if in_fence else HEADING.match(line)
        if not match:
            lines.append(line)
            continue
        sections.append((heading, lines))
        level = len(match.group(1))
        if level == 1 and title is None:
            title = match.group(2)
        while stack and stack[-1][0] >= level:
            stack.pop()
        stack.append((level, match.group(2)))
        heading, lines = " > ".join(name for _, name in stack), []
    sections.append((heading, lines))
    return title, sections


def _opening(section_paragraphs: list[list[str]]) -> str:
    """First paragraph of prose in the document, skipping fenced blocks such as metadata."""
    for paragraphs in section_paragraphs:
        for paragraph in paragraphs:
            if not FENCE.match(paragraph):
                return paragraph
    return ""


def split_document(text: str, fallback_title: str, max_chars: int = MAX_CHARS) -> list[Chunk]:
    """Return the document chunk first, then each title followed by its paragraphs."""
    title, sections = _sections(text)
    title = title or fallback_title
    parsed = [(heading, _paragraphs(lines)) for heading, lines in sections]
    parsed = [(heading, paragraphs) for heading, paragraphs in parsed if paragraphs]
    outline = "\n".join(heading for heading, _ in parsed if heading != PREAMBLE)
    document_text = "\n\n".join(part for part in (outline, _opening([p for _, p in parsed])) if part)[:max_chars]

    chunks = [Chunk(DOCUMENT, title, document_text, 0, content_hash(title, document_text), None)]

    def add(level: str, heading: str, body: str, parent: int) -> int:
        chunks.append(Chunk(level, heading, body, len(chunks), content_hash(heading, body), parent))
        return len(chunks) - 1

    for heading, paragraphs in parsed:
        own_text = "\n\n".join(paragraphs)[:max_chars]
        section = add(HEADING_LEVEL, heading, own_text, 0)
        for paragraph in paragraphs:
            for piece in _cut(paragraph, max_chars) if len(paragraph) > max_chars else [paragraph]:
                add(PARAGRAPH, heading, piece, section)
    return chunks
