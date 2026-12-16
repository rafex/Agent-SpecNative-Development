-- Memory database: visible turns, per-request call metadata and bookkeeping.
-- Baseline of the versioned schema. Written with IF NOT EXISTS because
-- databases created before versioning already hold these tables; they are
-- adopted, not recreated (see docs/sqlite-contract.md).

CREATE TABLE IF NOT EXISTS calls (
    id INTEGER PRIMARY KEY,
    timestamp TEXT NOT NULL,
    model TEXT,
    endpoint TEXT,
    elapsed_ms REAL NOT NULL,
    success INTEGER NOT NULL,
    error_type TEXT,
    status_code INTEGER,
    finish_reason TEXT,
    request_type TEXT NOT NULL DEFAULT 'chat',
    cached_tokens INTEGER,
    input_tokens INTEGER,
    output_tokens INTEGER
);

CREATE TABLE IF NOT EXISTS turns (
    id INTEGER PRIMARY KEY,
    timestamp TEXT NOT NULL,
    session_id TEXT,
    initiative TEXT NOT NULL,
    user_message TEXT NOT NULL,
    assistant_message TEXT NOT NULL,
    source_hash TEXT UNIQUE
);

CREATE TABLE IF NOT EXISTS metadata (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
