from __future__ import annotations

import os
import sys
from dataclasses import dataclass
from pathlib import Path


MCP_RELATIVE_PATH = Path(".specnative") / "specnative_mcp.py"


def _ancestors(start: Path):
    current = start.resolve()
    if not current.is_dir():
        current = current.parent
    yield current
    yield from current.parents


def find_local_mcp(start: Path) -> Path | None:
    """Return the nearest project MCP while walking toward the filesystem root."""
    for directory in _ancestors(start):
        candidate = directory / MCP_RELATIVE_PATH
        if candidate.is_file():
            return candidate
    return None


def resolve_project_repo(start: Path) -> Path:
    """Use the nearest MCP's project root when invoked from a subdirectory."""
    start = start.resolve()
    local = find_local_mcp(start)
    if local is not None:
        return local.parent.parent.resolve()
    return start if start.is_dir() else start.parent


@dataclass(frozen=True)
class McpRuntime:
    python: Path
    script: Path


def global_runtime_root() -> Path:
    """Where the framework's installer puts the shared MCP (``install.py --global``).

    This mirrors ``global_runtime_root()`` in the framework's ``install.py``, which is a
    release asset and not an importable package. It is a path convention, not logic, and
    ``tests/test_discovery.py`` fails if the two ever disagree.
    """
    if sys.platform == "win32":
        return Path(os.environ.get("LOCALAPPDATA", Path.home() / "AppData" / "Local")) / "SpecNative"
    if sys.platform == "darwin":
        return Path.home() / "Library" / "Application Support" / "SpecNative"
    return Path(os.environ.get("XDG_DATA_HOME", Path.home() / ".local" / "share")) / "specnative"


def find_global_mcp() -> McpRuntime | None:
    """Return the MCP the framework installed once per user, with the Python it was installed for."""
    root = global_runtime_root()
    script = root / "specnative_mcp.py"
    if not script.is_file():
        return None
    venv = root / ".venv" / ("Scripts/python.exe" if sys.platform == "win32" else "bin/python3")
    return McpRuntime(venv if venv.is_file() else Path(sys.executable), script)
