import json
import os
import sqlite3
import time

import pytest

from specnative_pilot import cli, project_index
from specnative_pilot.project_index import MISSING_TASKS_WARNING, build, index_path, is_current, mcp_export

SPEC = {"id": "SPEC-1", "state": "active", "owner": "rafex", "created_at": "2026-12-01", "updated_at": "2026-12-02",
        "related_tasks": ["TASK-X-0001", "TASK-X-0002"], "related_decisions": ["DEC-0001"],
        "_path": "spec-native/specs/demo/SPEC.md"}


def task(number, state="todo", dependencies=(), files=()):
    return {"id": f"TASK-X-000{number}", "title": f"Tarea {number}", "state": state, "priority": "p1",
            "owner": "rafex", "dependencies": list(dependencies), "expected_files": list(files),
            "initiative": "demo", "source": "spec-native/tasks/demo/TASKS.md"}


def source(**overrides):
    data = {
        "specs": [SPEC],
        "task_files": [{"initiative": "demo", "spec_id": "SPEC-1", "_path": "spec-native/tasks/demo/TASKS.md"}],
        "tasks": [task(1, "done", files=["src/a.py"]), task(2, dependencies=["TASK-X-0001"], files=["src/a.py", "src/b.py"]),
                  task(3, dependencies=["TASK-X-0002"]), task(4, dependencies=["TASK-X-0099"])],
        "decisions": [{"id": "DEC-0001", "title": "Usar SQLite", "status": "accepted",
                       "related_specs": ["SPEC-1"], "_path": "spec-native/decisions/DEC-0001-x.md"}],
    }
    data.update(overrides)
    return data


def exporter(data=None, calls=None):
    payload = json.dumps(source() if data is None else data)

    def export(detailed):
        if calls is not None:
            calls.append(detailed)
        return payload
    return export


SPEC_TEXT = "# SPEC.md\n\n## Resumen\n\nBuscar por significado.\n\n## Requisitos\n\nDebe usar sqlite-vec.\n"
TASKS_TEXT = "# TASKS.md\n\n### TASK-X-0001 - Primera\n\nTarea inicial.\n"
DECISION_TEXT = "# DEC-0001\n\n## Decisión\n\nUsar SQLite.\n"


@pytest.fixture(autouse=True)
def documents(tmp_path):
    """The index reads the text of the documents the export names, so they must exist."""
    for relative, text in ((SPEC["_path"], SPEC_TEXT), ("spec-native/tasks/demo/TASKS.md", TASKS_TEXT),
                           ("spec-native/decisions/DEC-0001-x.md", DECISION_TEXT)):
        path = tmp_path / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")


def rows(repo, query, *parameters):
    connection = sqlite3.connect(index_path(repo))
    try:
        return connection.execute(query, parameters).fetchall()
    finally:
        connection.close()


def test_build_creates_a_private_versioned_index(tmp_path):
    report = build(tmp_path, exporter())
    path = index_path(tmp_path)
    assert report.path == path and path.name == "index.sqlite3"
    assert oct(path.stat().st_mode & 0o777) == "0o600"
    assert oct(path.parent.stat().st_mode & 0o777) == "0o700"
    assert rows(tmp_path, "PRAGMA user_version") == [(2,)]
    assert {key: report.counts[key] for key in ("specs", "tasks", "task_dependencies", "decisions", "links")} == {
        "specs": 1, "tasks": 4, "task_dependencies": 3, "decisions": 1, "links": 4}
    assert report.counts["chunks"] > 0
    assert report.warnings == []


def test_specs_tasks_and_decisions_are_stored(tmp_path):
    build(tmp_path, exporter())
    assert rows(tmp_path, "SELECT id, initiative, state, path FROM specs") == [("SPEC-1", "demo", "active", SPEC["_path"])]
    assert rows(tmp_path, "SELECT spec_id, state FROM tasks WHERE id = 'TASK-X-0002'") == [("SPEC-1", "todo")]
    assert rows(tmp_path, "SELECT id, status FROM decisions") == [("DEC-0001", "accepted")]


def test_links_and_expected_files_support_traceability_queries(tmp_path):
    build(tmp_path, exporter())
    assert rows(tmp_path, "SELECT relation, target FROM links WHERE source = 'SPEC-1' ORDER BY target") == [
        ("related_decisions", "DEC-0001"), ("related_tasks", "TASK-X-0001"), ("related_tasks", "TASK-X-0002")]
    assert rows(tmp_path, "SELECT task_id FROM task_files WHERE path = 'src/a.py' ORDER BY task_id") == [
        ("TASK-X-0001",), ("TASK-X-0002",)]
    assert rows(tmp_path, "SELECT task_id FROM task_dependencies WHERE depends_on = 'TASK-X-0001'") == [("TASK-X-0002",)]


def test_ready_tasks_need_every_dependency_done(tmp_path):
    build(tmp_path, exporter())
    # 0002 depends on a done task; 0003 on a todo one; 0004 on a task that does not exist
    assert rows(tmp_path, "SELECT id FROM ready_tasks") == [("TASK-X-0002",)]


def test_views_report_broken_references(tmp_path):
    report = build(tmp_path, exporter())
    assert rows(tmp_path, "SELECT task_id, depends_on FROM dangling_dependencies") == [("TASK-X-0004", "TASK-X-0099")]
    assert report.dangling_dependencies == 1
    assert rows(tmp_path, "SELECT source, target FROM dangling_links") == []
    data = source(decisions=[])
    build(tmp_path, exporter(data))
    assert rows(tmp_path, "SELECT target FROM dangling_links") == [("DEC-0001",)]


def test_rebuilding_replaces_the_content_and_leaves_no_scratch_file(tmp_path):
    build(tmp_path, exporter())
    build(tmp_path, exporter(source(tasks=[task(1, "done")])))
    assert rows(tmp_path, "SELECT COUNT(*) FROM tasks") == [(1,)]
    assert sorted(path.name for path in index_path(tmp_path).parent.iterdir()) == ["index.sqlite3"]


def test_a_failing_build_keeps_the_previous_index(tmp_path):
    build(tmp_path, exporter())
    before = index_path(tmp_path).read_bytes()
    broken = source(tasks=[{"title": "sin id", "initiative": "demo"}])
    with pytest.raises(KeyError):
        build(tmp_path, exporter(broken))
    assert index_path(tmp_path).read_bytes() == before
    assert sorted(path.name for path in index_path(tmp_path).parent.iterdir()) == ["index.sqlite3"]


def test_an_mcp_without_detailed_export_degrades_with_a_warning(tmp_path):
    calls = []
    plain = source()
    del plain["tasks"], plain["decisions"]

    def export(detailed):
        calls.append(detailed)
        if detailed:
            raise RuntimeError("Unexpected keyword argument: detailed")
        return json.dumps(plain)

    report = build(tmp_path, export)
    assert calls == [True, False]
    assert report.warnings == [MISSING_TASKS_WARNING]
    assert report.counts["specs"] == 1 and report.counts["tasks"] == 0
    assert json.loads(rows(tmp_path, "SELECT value FROM meta WHERE key = 'warnings'")[0][0]) == [MISSING_TASKS_WARNING]


def test_an_mcp_that_ignores_detailed_also_degrades(tmp_path):
    plain = source()
    del plain["tasks"], plain["decisions"]
    assert build(tmp_path, exporter(plain)).warnings == [MISSING_TASKS_WARNING]


def test_is_current_follows_the_source(tmp_path):
    assert is_current(tmp_path, exporter())[0] is False
    build(tmp_path, exporter())
    assert is_current(tmp_path, exporter()) [0] is True
    current, reason = is_current(tmp_path, exporter(source(tasks=[task(1, "todo")])))
    assert current is False and "desactualizado" in reason


def test_editing_a_document_without_touching_the_export_makes_the_index_stale(tmp_path):
    build(tmp_path, exporter())
    assert is_current(tmp_path, exporter())[0] is True
    (tmp_path / SPEC["_path"]).write_text(SPEC_TEXT + "\nUn párrafo nuevo.\n", encoding="utf-8")
    current, reason = is_current(tmp_path, exporter())
    assert current is False and "desactualizado" in reason


def test_a_declared_document_that_does_not_exist_is_reported_not_fatal(tmp_path):
    (tmp_path / "spec-native/decisions/DEC-0001-x.md").unlink()
    report = build(tmp_path, exporter())
    assert any("DEC-0001-x.md" in warning for warning in report.warnings)
    assert report.counts["decisions"] == 1


def test_a_path_outside_the_repository_is_never_read(tmp_path):
    outside = tmp_path.parent / "secret.md"
    outside.write_text("# secreto\n\nclave privada\n", encoding="utf-8")
    data = source()
    data["decisions"][0]["_path"] = "../secret.md"
    report = build(tmp_path, exporter(data))
    assert any("fuera del repositorio" in warning for warning in report.warnings)
    assert rows(tmp_path, "SELECT COUNT(*) FROM chunks WHERE text LIKE '%clave privada%'") == [(0,)]


def test_is_current_survives_an_unreadable_index(tmp_path):
    index_path(tmp_path).parent.mkdir(parents=True)
    index_path(tmp_path).write_bytes(b"not a database")
    assert is_current(tmp_path, exporter())[0] is False


def test_mcp_export_passes_detailed_only_when_asked():
    seen = []

    def call(name, **arguments):
        seen.append((name, arguments))
        return {"specs": []}

    export = mcp_export(call)
    assert json.loads(export(True)) == {"specs": []}
    export(False)
    assert seen == [("export_index", {"detailed": True}), ("export_index", {})]


class FakeMcp:
    def __init__(self, repo, python=None, script=None):
        self.repo = repo

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        return None

    def call(self, name, **arguments):
        assert name == "export_index"
        return json.dumps(source())


def run_cli(monkeypatch, capsys, *arguments):
    monkeypatch.setattr("sys.argv", ["asn", "index", *arguments])
    monkeypatch.setattr("specnative_pilot.mcp.SpecNativeMcp", FakeMcp)
    code = cli.main()
    return code, capsys.readouterr().out


def test_cli_index_build_then_status(tmp_path, monkeypatch, capsys):
    code, output = run_cli(monkeypatch, capsys, "build", "--repo", str(tmp_path))
    assert code == 0 and "tasks: 4" in output and "1 dependencia(s)" in output
    code, output = run_cli(monkeypatch, capsys, "status", "--repo", str(tmp_path))
    assert code == 0 and "al día" in output


def test_cli_index_status_fails_when_there_is_no_index(tmp_path, monkeypatch, capsys):
    code, output = run_cli(monkeypatch, capsys, "status", "--repo", str(tmp_path))
    assert code == 1 and "no existe" in output


def test_cli_index_requires_a_subcommand(tmp_path, monkeypatch, capsys):
    monkeypatch.setattr("sys.argv", ["asn", "index", "--repo", str(tmp_path)])
    with pytest.raises(SystemExit):
        cli.main()


def test_rebuilding_a_large_index_is_fast(tmp_path):
    many = [task(1, "done")] + [dict(task(2), id=f"TASK-X-{n:04d}", dependencies=["TASK-X-0001"]) for n in range(2, 1002)]
    started = time.perf_counter()
    build(tmp_path, exporter(source(tasks=many)))
    assert time.perf_counter() - started < 2
