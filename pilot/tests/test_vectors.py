import sqlite3
import struct

import pytest

from specnative_pilot import vectors

sqlite_vec = vectors.import_sqlite_vec()
needs_vec = pytest.mark.skipif(sqlite_vec is None, reason="sqlite-vec no está instalado")


def connect():
    connection = sqlite3.connect(":memory:")
    vectors.load_extension(connection, sqlite_vec)
    return connection


def test_fingerprint_depends_on_url_and_model_and_is_stable():
    base = vectors.profile_fingerprint("m", "https://a.test/v1")
    assert base == vectors.profile_fingerprint("m", "https://a.test/v1")
    assert len(base) == 20
    assert base != vectors.profile_fingerprint("m2", "https://a.test/v1")
    assert base != vectors.profile_fingerprint("m", "https://b.test/v1")
    assert vectors.profile_fingerprint("m", None) == vectors.profile_fingerprint("m", "")


def test_fingerprint_keeps_the_value_existing_databases_were_built_with():
    # Computed from the original formula, sha256(url + NUL + model)[:20]. Tables named
    # after this value already exist in users' memory databases, so it must not change.
    assert vectors.profile_fingerprint("nomic", "https://api.test/v1") == "2ecbb4a24a9b9fb51d0c"


def test_table_name_keeps_only_hex_characters():
    assert vectors.table_name("memory_vectors_", "ab12-zz;DROP") == "memory_vectors_ab12"


def test_serialize_is_float32_in_native_order():
    data = vectors.serialize([1.0, -2.5])
    assert len(data) == 8
    assert struct.unpack("2f", data) == (1.0, -2.5)


def test_table_exists():
    connection = sqlite3.connect(":memory:")
    assert not vectors.table_exists(connection, "t")
    connection.execute("CREATE TABLE t (x)")
    assert vectors.table_exists(connection, "t")


def test_missing_extension_is_reported_as_none(monkeypatch):
    import builtins

    real = builtins.__import__

    def refuse(name, *args, **kwargs):
        if name == "sqlite_vec":
            raise ImportError
        return real(name, *args, **kwargs)

    monkeypatch.setattr(builtins, "__import__", refuse)
    assert vectors.import_sqlite_vec() is None


@needs_vec
def test_load_extension_leaves_loading_disabled():
    connection = connect()
    assert connection.execute("SELECT vec_version()").fetchone()[0].startswith("v")
    with pytest.raises(sqlite3.OperationalError):
        connection.load_extension("nonexistent")


@needs_vec
def test_nearest_returns_closest_first_with_distances():
    connection = connect()
    vectors.create_table(connection, "v", 3, "+initiative TEXT")
    for rowid, vector in ((1, [1, 0, 0]), (2, [0, 1, 0]), (3, [0.9, 0.1, 0])):
        connection.execute("INSERT INTO v(rowid, embedding, initiative) VALUES (?, ?, 'x')", (rowid, vectors.serialize(vector)))
    result = vectors.nearest(connection, "v", [1, 0, 0], 2)
    assert [rowid for rowid, _ in result] == [1, 3]
    assert result[0][1] == pytest.approx(0.0)
    assert result[0][1] < result[1][1]


@needs_vec
def test_create_table_without_auxiliary_columns():
    connection = connect()
    vectors.create_table(connection, "plain", 2)
    connection.execute("INSERT INTO plain(rowid, embedding) VALUES (1, ?)", (vectors.serialize([0.5, 0.5]),))
    assert vectors.nearest(connection, "plain", [0.5, 0.5], 1)[0][0] == 1


def test_history_does_not_define_these_primitives_again():
    import inspect

    from specnative_pilot import history

    source = inspect.getsource(history)
    for fragment in ("struct.pack", "CREATE VIRTUAL TABLE", "enable_load_extension", "embedding MATCH", "hashlib.sha256(raw"):
        assert fragment not in source, fragment
