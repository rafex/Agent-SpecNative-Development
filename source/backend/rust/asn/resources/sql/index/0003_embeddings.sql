-- Embedding cache of the project index, keyed by the chunk text hash and the
-- embedding profile fingerprint. Unlike the rest of the index it is carried over
-- from the previous file on every rebuild, so an unchanged chunk is never sent to
-- the embeddings endpoint again. The vec0 tables of each level are filled from
-- it after the build; they are created at run time because they need sqlite-vec
-- and the vector dimension.

CREATE TABLE embeddings (
    text_hash TEXT NOT NULL,
    fingerprint TEXT NOT NULL,
    dimension INTEGER NOT NULL,
    vector BLOB NOT NULL,
    PRIMARY KEY (text_hash, fingerprint)
);
