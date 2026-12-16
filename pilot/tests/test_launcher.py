import sys

import pytest

from specnative_pilot import mcp_launcher
from specnative_pilot.mcp_discovery import McpRuntime


def run(monkeypatch, tmp_path, *, local=None, runtime=None, remote=None, extra=()):
    """Run the launcher with chosen sources and return (exit code, exec'd command)."""
    executed = {}
    monkeypatch.setattr(sys, "argv", ["asn-mcp", "--repo", str(tmp_path), *extra])
    monkeypatch.setattr(mcp_launcher.os, "execv", lambda python, command: executed.update(python=python, command=command))
    monkeypatch.setattr(mcp_launcher, "find_local_mcp", lambda repo: local)
    monkeypatch.setattr(mcp_launcher, "find_global_mcp", lambda: runtime)
    monkeypatch.setattr(mcp_launcher, "resolve_remote_mcp", lambda: remote)
    return mcp_launcher.main(), executed


class Remote:
    path = "/cache/specnative_mcp.py"


def test_local_mcp_is_selected_before_everything_else(tmp_path, monkeypatch):
    local = tmp_path / ".specnative" / "specnative_mcp.py"
    code, executed = run(monkeypatch, tmp_path, local=local, runtime=McpRuntime("/g/python", "/g/mcp.py"), remote=Remote())
    assert executed["command"][:3] == [sys.executable, str(local), "--repo"]


def test_the_global_runtime_the_framework_installed_comes_second(tmp_path, monkeypatch):
    code, executed = run(monkeypatch, tmp_path, runtime=McpRuntime("/g/python", "/g/mcp.py"), remote=Remote())
    assert executed["python"] == "/g/python"
    assert executed["command"] == ["/g/python", "/g/mcp.py", "--repo", str(tmp_path)]


def test_the_verified_release_is_the_last_source(tmp_path, monkeypatch):
    code, executed = run(monkeypatch, tmp_path, remote=Remote())
    assert executed["command"][:2] == [sys.executable, "/cache/specnative_mcp.py"]


def test_extra_arguments_such_as_the_write_flag_reach_the_server(tmp_path, monkeypatch):
    code, executed = run(monkeypatch, tmp_path, runtime=McpRuntime("/g/python", "/g/mcp.py"), extra=["--enable-write-tools"])
    assert executed["command"][-1] == "--enable-write-tools"


def test_without_any_server_it_explains_how_to_install_one_and_never_falls_back(tmp_path, monkeypatch, capsys):
    code, executed = run(monkeypatch, tmp_path)
    assert code == 2 and executed == {}
    error = capsys.readouterr().err
    assert "install.py --global" in error and "--mcp-python" in error


def test_the_launcher_cannot_start_a_bundled_server(tmp_path, monkeypatch):
    import inspect

    assert "mcp_server" not in inspect.getsource(mcp_launcher)
