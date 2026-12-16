import importlib.util
import sys
from pathlib import Path

import pytest

from specnative_pilot import mcp_discovery
from specnative_pilot.mcp_discovery import find_global_mcp, find_local_mcp, global_runtime_root, resolve_project_repo


def test_finds_mcp_in_current_project(tmp_path):
    script = tmp_path / ".specnative" / "specnative_mcp.py"
    script.parent.mkdir()
    script.write_text("# local\n", encoding="utf-8")

    assert find_local_mcp(tmp_path) == script
    assert resolve_project_repo(tmp_path / "src") == tmp_path


def test_finds_nearest_mcp_in_parent(tmp_path):
    script = tmp_path / ".specnative" / "specnative_mcp.py"
    script.parent.mkdir()
    script.write_text("# local\n", encoding="utf-8")
    nested = tmp_path / "src" / "feature"
    nested.mkdir(parents=True)

    assert find_local_mcp(nested) == script


def test_missing_mcp_keeps_explicit_start_as_project(tmp_path):
    nested = tmp_path / "src"
    nested.mkdir()

    assert find_local_mcp(nested) is None
    assert resolve_project_repo(nested) == nested


def test_global_runtime_is_found_with_the_python_it_was_installed_for(tmp_path, monkeypatch):
    monkeypatch.setattr(sys, "platform", "linux")
    monkeypatch.setenv("XDG_DATA_HOME", str(tmp_path))
    root = tmp_path / "specnative"
    (root / ".venv" / "bin").mkdir(parents=True)
    (root / "specnative_mcp.py").write_text("# framework\n", encoding="utf-8")
    (root / ".venv" / "bin" / "python3").write_text("", encoding="utf-8")
    runtime = find_global_mcp()
    assert runtime.script == root / "specnative_mcp.py"
    assert runtime.python == root / ".venv" / "bin" / "python3"


def test_global_runtime_without_its_own_venv_uses_the_current_python(tmp_path, monkeypatch):
    monkeypatch.setattr(sys, "platform", "linux")
    monkeypatch.setenv("XDG_DATA_HOME", str(tmp_path))
    (tmp_path / "specnative").mkdir()
    (tmp_path / "specnative" / "specnative_mcp.py").write_text("# framework\n", encoding="utf-8")
    assert find_global_mcp().python == Path(sys.executable)


def test_no_global_runtime_means_none(tmp_path, monkeypatch):
    monkeypatch.setenv("XDG_DATA_HOME", str(tmp_path))
    assert find_global_mcp() is None


FRAMEWORK_INSTALLER = Path(__file__).resolve().parents[3] / "SpecNative-Development" / "install.py"


@pytest.mark.skipif(not FRAMEWORK_INSTALLER.exists(), reason="no hay un checkout del framework junto a este repositorio")
@pytest.mark.parametrize("platform", ["linux", "darwin", "win32"])
def test_global_runtime_location_matches_the_frameworks_installer(platform, tmp_path, monkeypatch):
    """The path convention is copied from install.py, a release asset; this fails if they diverge."""
    spec = importlib.util.spec_from_file_location("framework_install", FRAMEWORK_INSTALLER)
    installer = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(installer)
    monkeypatch.setenv("HOME", str(tmp_path))
    monkeypatch.setenv("USERPROFILE", str(tmp_path))
    monkeypatch.delenv("XDG_DATA_HOME", raising=False)
    monkeypatch.delenv("LOCALAPPDATA", raising=False)
    monkeypatch.setattr(Path, "home", classmethod(lambda cls: tmp_path))
    for module in (installer, mcp_discovery):
        monkeypatch.setattr(module.sys, "platform", platform)
    assert global_runtime_root() == installer.global_runtime_root()
