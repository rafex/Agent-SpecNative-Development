-- Searchable pieces of the project documents, in the three linked levels of the
-- search strategy: the document, its titles and the paragraphs under each title.
-- Requires SQLite built with FTS5. Rebuilt whole with the rest of the index.

CREATE TABLE chunks (
    id INTEGER PRIMARY KEY,
    parent_id INTEGER,
    level TEXT NOT NULL CHECK (level IN ('document', 'heading', 'paragraph')),
    doc_path TEXT NOT NULL,
    doc_id TEXT,
    kind TEXT NOT NULL,
    heading TEXT NOT NULL,
    position INTEGER NOT NULL,
    text TEXT NOT NULL,
    text_hash TEXT NOT NULL
);

CREATE INDEX chunks_by_parent ON chunks (parent_id);
CREATE INDEX chunks_by_level ON chunks (level, doc_path, position);
CREATE INDEX chunks_by_hash ON chunks (text_hash);

-- Only paragraphs are searched by words; titles and documents exist to narrow the
-- search by meaning and to say where a paragraph comes from.
CREATE VIEW paragraphs AS
SELECT id, heading, text FROM chunks WHERE level = 'paragraph';

-- External-content table over the view: the text lives in chunks, the index only
-- holds terms. Fill it with INSERT INTO chunks_fts(chunks_fts) VALUES ('rebuild').
CREATE VIRTUAL TABLE chunks_fts USING fts5(
    heading, text,
    content = 'paragraphs', content_rowid = 'id',
    tokenize = 'unicode61 remove_diacritics 2'
);
