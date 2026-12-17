-- Project index: a rebuildable, read-only picture of spec-native/.
-- Derived from the MCP export; never the source of truth. Deleting the file
-- loses nothing. Foreign keys are not enforced on purpose: the Markdown may be
-- inconsistent, and the views below report that instead of refusing to index.

CREATE TABLE specs (
    id TEXT PRIMARY KEY,
    initiative TEXT NOT NULL,
    state TEXT,
    owner TEXT,
    created_at TEXT,
    updated_at TEXT,
    path TEXT NOT NULL
);

CREATE TABLE tasks (
    id TEXT PRIMARY KEY,
    initiative TEXT NOT NULL,
    spec_id TEXT,
    title TEXT NOT NULL,
    state TEXT NOT NULL,
    priority TEXT,
    owner TEXT,
    source TEXT NOT NULL
);

CREATE TABLE task_dependencies (
    task_id TEXT NOT NULL,
    depends_on TEXT NOT NULL,
    PRIMARY KEY (task_id, depends_on)
);

CREATE TABLE task_files (
    task_id TEXT NOT NULL,
    path TEXT NOT NULL,
    PRIMARY KEY (task_id, path)
);

CREATE TABLE decisions (
    id TEXT PRIMARY KEY,
    title TEXT,
    status TEXT,
    path TEXT NOT NULL
);

-- Links between artifacts, named after the TOML key that declares them
-- (related_tasks, related_decisions, related_specs).
CREATE TABLE links (
    source TEXT NOT NULL,
    target TEXT NOT NULL,
    relation TEXT NOT NULL,
    PRIMARY KEY (source, target, relation)
);

-- source_hash, built_at, counts and warnings of the last build.
CREATE TABLE meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE INDEX tasks_by_initiative ON tasks (initiative, state);
CREATE INDEX dependencies_by_target ON task_dependencies (depends_on);
CREATE INDEX task_files_by_path ON task_files (path);

-- Tasks that are still todo and whose dependencies are all done.
CREATE VIEW ready_tasks AS
SELECT t.*
FROM tasks t
WHERE t.state = 'todo'
  AND NOT EXISTS (
      SELECT 1
      FROM task_dependencies d
      LEFT JOIN tasks p ON p.id = d.depends_on
      WHERE d.task_id = t.id AND COALESCE(p.state, '') <> 'done'
  );

-- Dependencies that name a task which does not exist.
CREATE VIEW dangling_dependencies AS
SELECT d.task_id, d.depends_on
FROM task_dependencies d
LEFT JOIN tasks p ON p.id = d.depends_on
WHERE p.id IS NULL;

-- Links whose target is neither a spec, a task nor a decision.
CREATE VIEW dangling_links AS
SELECT l.source, l.target, l.relation
FROM links l
WHERE l.target NOT IN (SELECT id FROM specs UNION SELECT id FROM tasks UNION SELECT id FROM decisions);
