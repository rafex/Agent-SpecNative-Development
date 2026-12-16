import json
import shutil
import sqlite3

import pytest

from specnative_pilot import cli
from specnative_pilot.database import migrate, schema_directory
from specnative_pilot.project_index import build, index_path
from specnative_pilot.project_search import IndexNotReady, fts_query, search

DOCS = {
    "spec-native/specs/demo/SPEC.md": (
        "# SPEC.md\n\n## Resumen\n\nBuscar documentos por significado con vectores.\n\n"
        "## Dependencias\n\nLa tarea TASK-DEMO-0003 depende de la tarea anterior.\n"),
    "spec-native/decisions/DEC-0001-x.md": "# DEC-0001\n\n## Decisión\n\nUsar SQLite estándar y no un motor aparte.\n",
    "spec-native/tasks/demo/TASKS.md": "# TASKS.md\n\n### TASK-DEMO-0003 - Migrar\n\nMigrar el agente a Rust.\n",
}
EXPORT = {
    "specs": [{"id": "SPEC-1", "_path": "spec-native/specs/demo/SPEC.md"}],
    "task_files": [{"initiative": "demo", "spec_id": "SPEC-1", "_path": "spec-native/tasks/demo/TASKS.md"}],
    "tasks": [], "decisions": [{"id": "DEC-0001", "title": "x", "_path": "spec-native/decisions/DEC-0001-x.md"}],
}


@pytest.fixture
def repo(tmp_path):
    for relative, text in DOCS.items():
        path = tmp_path / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")
    build(tmp_path, lambda detailed: json.dumps(EXPORT))
    return tmp_path


def test_fts_query_quotes_every_word_and_adds_identifiers_as_phrases():
    assert fts_query("dependencias de tareas") == '"dependencias" OR "de" OR "tareas"'
    assert fts_query("TASK-DEMO-0003") == '"TASK" OR "DEMO" OR "0003" OR "TASK DEMO 0003"'
    assert fts_query("   ¿¡!? ") is None


def test_a_search_finds_the_paragraph_with_its_document_and_title(repo):
    hit = search(repo, "significado vectores")[0]
    assert hit.path == "spec-native/specs/demo/SPEC.md"
    assert hit.heading == "SPEC.md > Resumen"
    assert "«" in hit.snippet and hit.kind == "spec"


def test_accents_and_case_do_not_matter(repo):
    assert search(repo, "DECISION")[0].path == "spec-native/decisions/DEC-0001-x.md"
    assert search(repo, "decisión")[0].path == "spec-native/decisions/DEC-0001-x.md"


def test_an_identifier_with_hyphens_does_not_break_the_query(repo):
    paths = [hit.path for hit in search(repo, "TASK-DEMO-0003")]
    assert "spec-native/tasks/demo/TASKS.md" in paths and "spec-native/specs/demo/SPEC.md" in paths


@pytest.mark.parametrize("query", ['"', "a AND", "x*", "col:valor", "NEAR(", "(a OR b", "--", "'; DROP TABLE chunks; --"])
def test_characters_that_are_fts5_syntax_never_raise(repo, query):
    search(repo, query)
    assert sqlite3.connect(index_path(repo)).execute("SELECT COUNT(*) FROM chunks").fetchone()[0] > 0


def test_a_title_match_outranks_a_body_match(repo):
    assert search(repo, "dependencias")[0].heading == "SPEC.md > Dependencias"


def test_the_limit_is_respected_and_nothing_found_is_an_empty_list(repo):
    assert len(search(repo, "de la el tarea agente", limit=2)) <= 2
    assert search(repo, "inexistentepalabra") == []
    assert search(repo, "???") == []


def test_only_paragraphs_are_returned_never_documents_or_titles(repo):
    connection = sqlite3.connect(index_path(repo))
    assert connection.execute("SELECT COUNT(*) FROM chunks_fts").fetchone()[0] == connection.execute(
        "SELECT COUNT(*) FROM chunks WHERE level = 'paragraph'").fetchone()[0]


def test_searching_without_an_index_says_how_to_create_it(tmp_path):
    with pytest.raises(IndexNotReady, match="asn index build"):
        search(tmp_path, "algo")


def test_an_index_built_before_search_existed_asks_for_a_rebuild(tmp_path):
    old = tmp_path / "old"
    old.mkdir()
    shutil.copy(schema_directory("index") / "0001_index.sql", old / "0001_index.sql")
    path = index_path(tmp_path)
    path.parent.mkdir(parents=True)
    connection = sqlite3.connect(path)
    migrate(connection, old)
    connection.close()
    with pytest.raises(IndexNotReady, match="asn index build"):
        search(tmp_path, "algo")


def test_a_version_one_index_is_upgraded_by_the_search_migration(tmp_path):
    old = tmp_path / "old"
    old.mkdir()
    shutil.copy(schema_directory("index") / "0001_index.sql", old / "0001_index.sql")
    connection = sqlite3.connect(":memory:")
    migrate(connection, old)
    connection.execute("INSERT INTO tasks VALUES ('T', 'i', NULL, 't', 'todo', NULL, NULL, 's')")
    assert migrate(connection, schema_directory("index")) == 2
    assert connection.execute("SELECT COUNT(*) FROM tasks").fetchone()[0] == 1
    assert connection.execute("SELECT COUNT(*) FROM chunks").fetchone()[0] == 0


def test_the_index_file_is_opened_read_only(repo):
    before = index_path(repo).read_bytes()
    search(repo, "significado")
    assert index_path(repo).read_bytes() == before


def run_cli(monkeypatch, capsys, *arguments):
    monkeypatch.setattr("sys.argv", ["asn", "index", *arguments])
    code = cli.main()
    return code, capsys.readouterr().out


def test_cli_search_prints_path_title_and_snippet(repo, monkeypatch, capsys):
    code, output = run_cli(monkeypatch, capsys, "search", "significado", "--repo", str(repo))
    assert code == 0
    assert "1. spec-native/specs/demo/SPEC.md  ›  SPEC.md > Resumen" in output and "«significado»" in output


def test_cli_search_without_results_or_index(repo, tmp_path_factory, monkeypatch, capsys):
    assert run_cli(monkeypatch, capsys, "search", "inexistentepalabra", "--repo", str(repo)) == (0, "Sin resultados.\n")
    code, output = run_cli(monkeypatch, capsys, "search", "x", "--repo", str(tmp_path_factory.mktemp("vacio")))
    assert code == 1 and "asn index build" in output


def test_cli_search_requires_text_and_text_requires_search(repo, monkeypatch, capsys):
    for arguments in (("search", "--repo", str(repo)), ("status", "algo", "--repo", str(repo))):
        monkeypatch.setattr("sys.argv", ["asn", "index", *arguments])
        with pytest.raises(SystemExit):
            cli.main()
