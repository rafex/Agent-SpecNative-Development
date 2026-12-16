from pathlib import Path

import pytest

from specnative_pilot.mcp import PROJECT_BACKEND, WRITE_BACKEND, WRITE_FLAG, McpCapabilityError, SpecNativeMcp


class Tool:
    def __init__(self, name):
        self.name = name

    def forward(self, **kwargs):
        return {"result": f"{self.name} ok"}


class Client:
    instances = []

    def __init__(self, params, structured_output=True):
        self.params = params
        self.closed = False
        self.instances.append(self)

    def __enter__(self):
        if WRITE_FLAG in self.params.args:
            return [Tool(name) for name in ("write_spec", "write_tasks", "validate", "health_check")]
        return [Tool("read_spec"), Tool("validate")]

    def __exit__(self, *_):
        self.closed = True


def test_approved_write_starts_a_write_enabled_server_only_when_the_main_one_lacks_the_tools(tmp_path, monkeypatch):
    Client.instances = []
    monkeypatch.setattr("specnative_pilot.mcp.MCPClient", Client)
    mcp = SpecNativeMcp(Path(tmp_path))
    mcp.__enter__()
    assert {tool.name for tool in mcp.read_tools} == {"read_spec", "validate"}
    with mcp.approved_calls({"write_spec", "validate", "health_check"}) as call:
        assert call("write_spec", initiative="demo", content="# Spec") == "write_spec ok"
        assert call("validate") == "validate ok"
        with pytest.raises(RuntimeError, match="no fue declarada"):
            call("write_tasks", initiative="demo", content="# Tasks")
    assert mcp.approval_backend == WRITE_BACKEND
    main, approval = (client.params.args for client in Client.instances)
    assert WRITE_FLAG not in main
    assert approval == [*main, WRITE_FLAG]
    assert "specnative_pilot.mcp_launcher" in approval
    mcp.__exit__(None, None, None)
    assert all(client.closed for client in Client.instances)


def test_project_mcp_is_used_when_it_has_all_approved_tools(tmp_path, monkeypatch):
    class FullClient(Client):
        instances = []

        def __enter__(self):
            return [Tool(name) for name in ("write_spec", "validate", "health_check")]

    monkeypatch.setattr("specnative_pilot.mcp.MCPClient", FullClient)
    mcp = SpecNativeMcp(Path(tmp_path))
    mcp.__enter__()
    with mcp.approved_calls({"write_spec", "validate", "health_check"}) as call:
        assert call("write_spec", initiative="demo", content="# Spec") == "write_spec ok"
    assert mcp.approval_backend == PROJECT_BACKEND
    assert len(FullClient.instances) == 1
    mcp.__exit__(None, None, None)


def test_the_write_server_uses_the_explicit_script_when_one_is_configured(tmp_path, monkeypatch):
    Client.instances = []
    monkeypatch.setattr("specnative_pilot.mcp.MCPClient", Client)
    mcp = SpecNativeMcp(Path(tmp_path), python=Path("/venv/python"), script=Path("/fw/specnative_mcp.py"))
    mcp.__enter__()
    with mcp.approved_calls({"write_spec", "validate", "health_check"}):
        pass
    main, approval = Client.instances
    assert main.params.command == approval.params.command == "/venv/python"
    assert main.params.args == ["/fw/specnative_mcp.py", "--repo", str(tmp_path)]
    assert approval.params.args == [*main.params.args, WRITE_FLAG]
    mcp.__exit__(None, None, None)


def test_a_server_without_write_tools_gets_a_clear_error_and_no_write(tmp_path, monkeypatch):
    class OldClient(Client):
        instances = []

        def __enter__(self):
            # an older framework: starts with the flag, ignores it and offers no write_spec
            return [Tool(name) for name in ("read_spec", "validate", "health_check")]

    monkeypatch.setattr("specnative_pilot.mcp.MCPClient", OldClient)
    mcp = SpecNativeMcp(Path(tmp_path))
    mcp.__enter__()
    with pytest.raises(McpCapabilityError) as caught:
        with mcp.approved_calls({"write_spec", "validate", "health_check"}):
            raise AssertionError("no debe entrar al bloque aprobado")
    message = str(caught.value)
    assert "write_spec" in message and "validate" not in message
    assert "install.py --global" in message and WRITE_FLAG in message
    mcp.__exit__(None, None, None)


def test_only_declared_write_operations_can_be_approved(tmp_path, monkeypatch):
    monkeypatch.setattr("specnative_pilot.mcp.MCPClient", Client)
    mcp = SpecNativeMcp(Path(tmp_path))
    mcp.__enter__()
    with pytest.raises(RuntimeError, match="Unsupported"):
        with mcp.approved_calls({"delete_everything"}):
            pass
    mcp.__exit__(None, None, None)


def test_the_model_never_sees_the_write_tools(tmp_path, monkeypatch):
    class AllTools(Client):
        instances = []

        def __enter__(self):
            return [Tool(name) for name in ("read_spec", "write_spec", "write_tasks", "apply_spec_template", "validate")]

    monkeypatch.setattr("specnative_pilot.mcp.MCPClient", AllTools)
    mcp = SpecNativeMcp(Path(tmp_path))
    mcp.__enter__()
    assert {tool.name for tool in mcp.read_tools} == {"read_spec", "validate"}
    mcp.__exit__(None, None, None)


def test_the_agent_carries_no_mcp_server_of_its_own():
    import importlib.util

    assert importlib.util.find_spec("specnative_pilot.mcp_server") is None


def test_brief_is_a_read_tool_the_model_may_use(tmp_path, monkeypatch):
    class WithBrief(Client):
        instances = []

        def __enter__(self):
            return [Tool("brief"), Tool("write_spec")]

    monkeypatch.setattr("specnative_pilot.mcp.MCPClient", WithBrief)
    mcp = SpecNativeMcp(Path(tmp_path))
    mcp.__enter__()
    assert {tool.name for tool in mcp.read_tools} == {"brief"}
    mcp.__exit__(None, None, None)
