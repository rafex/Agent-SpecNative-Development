import sqlite3

import pytest

from specnative_pilot.database import MigrationError, migrate, migration_files, schema_directory, user_version

MEMORY = schema_directory("memory")

OLD_CALLS = """
CREATE TABLE calls (
    id INTEGER PRIMARY KEY, timestamp TEXT NOT NULL, model TEXT, endpoint TEXT,
    elapsed_ms REAL NOT NULL, success INTEGER NOT NULL, error_type TEXT,
    status_code INTEGER, finish_reason TEXT
);
INSERT INTO calls (timestamp, model, elapsed_ms, success) VALUES ('t1', 'm', 1.5, 1), ('t2', 'm', 2.5, 0);
"""


def schema(connection):
    """Tables and their columns, in a form that can be compared."""
    tables = [row[0] for row in connection.execute(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name")]
    return {name: [tuple(row[1:]) for row in connection.execute(f'PRAGMA table_info("{name}")')] for name in tables}


def write(directory, name, sql):
    (directory / name).write_text(sql, encoding="utf-8")


def test_packaged_memory_schema_is_found():
    assert [number for number, _ in migration_files(MEMORY)] == [1]


def test_new_database_gets_the_schema_and_a_version():
    connection = sqlite3.connect(":memory:")
    assert migrate(connection, MEMORY) == 1
    assert user_version(connection) == 1
    assert set(schema(connection)) == {"calls", "turns", "metadata"}


def test_migrating_twice_changes_nothing():
    connection = sqlite3.connect(":memory:")
    migrate(connection, MEMORY)
    connection.execute("INSERT INTO metadata VALUES ('k', 'v')")
    connection.commit()
    before = schema(connection)
    migrate(connection, MEMORY)
    assert schema(connection) == before
    assert connection.execute("SELECT value FROM metadata").fetchone()[0] == "v"


def test_legacy_database_keeps_its_rows_and_gains_the_missing_columns():
    legacy = sqlite3.connect(":memory:")
    legacy.executescript(OLD_CALLS)
    migrate(legacy, MEMORY)
    assert legacy.execute("SELECT COUNT(*) FROM calls").fetchone()[0] == 2
    assert legacy.execute("SELECT request_type FROM calls").fetchall() == [("chat",), ("chat",)]
    assert user_version(legacy) == 1


def test_adopted_legacy_database_matches_a_new_one():
    legacy, fresh = sqlite3.connect(":memory:"), sqlite3.connect(":memory:")
    legacy.executescript(OLD_CALLS)
    migrate(legacy, MEMORY)
    migrate(fresh, MEMORY)
    assert schema(legacy) == schema(fresh)


def test_database_from_a_newer_agent_is_refused():
    connection = sqlite3.connect(":memory:")
    connection.execute("PRAGMA user_version = 9")
    with pytest.raises(MigrationError, match="9"):
        migrate(connection, MEMORY)


def test_later_migrations_apply_in_order_and_only_once(tmp_path):
    write(tmp_path, "0001_base.sql", "CREATE TABLE t (id INTEGER PRIMARY KEY);")
    write(tmp_path, "0002_more.sql", "ALTER TABLE t ADD COLUMN note TEXT;")
    connection = sqlite3.connect(":memory:")
    assert migrate(connection, tmp_path) == 2
    assert migrate(connection, tmp_path) == 2
    assert [row[1] for row in connection.execute("PRAGMA table_info(t)")] == ["id", "note"]


def test_new_migration_upgrades_a_database_at_the_old_version(tmp_path):
    write(tmp_path, "0001_base.sql", "CREATE TABLE t (id INTEGER PRIMARY KEY);")
    connection = sqlite3.connect(":memory:")
    migrate(connection, tmp_path)
    write(tmp_path, "0002_more.sql", "ALTER TABLE t ADD COLUMN note TEXT;")
    assert migrate(connection, tmp_path) == 2
    assert user_version(connection) == 2


def test_failed_migration_rolls_back_and_keeps_the_version(tmp_path):
    write(tmp_path, "0001_base.sql", "CREATE TABLE t (id INTEGER PRIMARY KEY);")
    write(tmp_path, "0002_bad.sql", "ALTER TABLE t ADD COLUMN ok TEXT;\nCREATE TABLE t (again INTEGER);")
    connection = sqlite3.connect(":memory:")
    with pytest.raises(MigrationError, match="0002_bad.sql"):
        migrate(connection, tmp_path)
    assert user_version(connection) == 1
    assert [row[1] for row in connection.execute("PRAGMA table_info(t)")] == ["id"]


def test_gaps_and_bad_names_are_rejected(tmp_path):
    write(tmp_path, "0001_base.sql", "SELECT 1;")
    write(tmp_path, "0003_skip.sql", "SELECT 1;")
    with pytest.raises(MigrationError, match="sin huecos"):
        migration_files(tmp_path)
    write(tmp_path, "oops.sql", "SELECT 1;")
    with pytest.raises(MigrationError, match="no válido"):
        migration_files(tmp_path)


def test_missing_column_without_default_cannot_be_adopted(tmp_path):
    write(tmp_path, "0001_base.sql", "CREATE TABLE IF NOT EXISTS t (id INTEGER PRIMARY KEY, need TEXT NOT NULL);")
    connection = sqlite3.connect(":memory:")
    connection.execute("CREATE TABLE t (id INTEGER PRIMARY KEY)")
    with pytest.raises(MigrationError, match="t.need"):
        migrate(connection, tmp_path)
