from __future__ import annotations

import argparse
import os
import sys
from pathlib import Path

from .mcp_discovery import find_global_mcp, find_local_mcp, resolve_project_repo
from .mcp_provider import resolve_remote_mcp

NO_MCP_MESSAGE = (
    "asn-mcp: no se encontró el servidor MCP de SpecNative.\n"
    "Instálalo una vez para tu usuario con el instalador del framework:\n"
    "    python3 install.py --global\n"
    "(https://github.com/rafex/SpecNative-Development/releases). También puedes indicar uno con\n"
    "--mcp-python y --mcp-script, o dejarlo en .specnative/specnative_mcp.py."
)


def resolve_command(repo: Path, extra: list[str]) -> list[str] | None:
    """Pick the framework's MCP: the project's own, the user-wide install, or a verified release."""
    local = find_local_mcp(repo)
    if local is not None:
        return [sys.executable, str(local), "--repo", str(repo), *extra]
    runtime = find_global_mcp()
    if runtime is not None:
        return [str(runtime.python), str(runtime.script), "--repo", str(repo), *extra]
    remote = resolve_remote_mcp()
    if remote is not None:
        return [sys.executable, str(remote.path), "--repo", str(repo), *extra]
    return None


def main() -> int:
    parser = argparse.ArgumentParser(description="SpecNative MCP server launcher")
    parser.add_argument("--repo", type=Path)
    args, extra = parser.parse_known_args()
    repo = args.repo.resolve() if args.repo else resolve_project_repo(Path.cwd())
    command = resolve_command(repo, extra)
    if command is None:
        print(NO_MCP_MESSAGE, file=sys.stderr)
        return 2
    os.execv(command[0], command)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
