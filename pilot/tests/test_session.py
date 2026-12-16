from __future__ import annotations

from pathlib import Path
from types import SimpleNamespace
from contextlib import contextmanager

import pytest

from specnative_pilot.config import Config
from specnative_pilot.models import Proposal
from specnative_pilot.session import AgentSession, SessionError, SessionManager


class FakeMcp:
    def __init__(self, validation="Validation passed"):
        self.validation = validation
        self.calls = []
        self.read_tools = []

    def call(self, name, **arguments):
        self.calls.append((name, arguments))
        if name == "validate":
            return self.validation
        if name == "health_check":
            return "Health check passed"
        if name == "context_snapshot":
            return "context"
        if name == "list_templates":
            return "     feature-rest-endpoint          Nueva ruta\n"
        if name == "write_spec":
            return "SPEC written"
        if name == "write_tasks":
            return "TASKS written"
        if name == "apply_spec_template":
            return "template applied"
        if name == "list_specs":
            return "initiative-a"
        return "ok"

    @contextmanager
    def approved_calls(self, required):
        yield self.call

    def approval_backend_for(self, required):
        return "MCP del proyecto"

    def __enter__(self):
        return self

    def __exit__(self, *_):
        return None


class FakeAgent:
    def __init__(self, *_):
        self.proposals = []

    def run_turn(self, message, context, memories=None):
        self.memories = memories
        self.proposals = [Proposal("demo", "spec", "Resumen", "content", "rationale", ["SPEC.md"])]
        return f"response: {message}"


def config(tmp_path: Path, history: bool = False) -> Config:
    return Config(tmp_path, "model", None, "OPENAI_API_KEY", "single", history, 2, None, None)


def session(tmp_path, monkeypatch):
    monkeypatch.setattr("specnative_pilot.session.SpecNativeAgent", FakeAgent)
    return AgentSession.from_mcp(config(tmp_path), "demo", FakeMcp(), model_builder=lambda _: object())


def test_message_returns_proposal_without_writing(tmp_path, monkeypatch):
    current = session(tmp_path, monkeypatch)
    result = current.message("idea")
    assert result["status"] == "approval_required"
    assert not [call for call in current.mcp.calls if call[0].startswith("write_")]

    applied = current.approve(result["approval_token"])
    assert applied["status"] == "applied"
    assert [call[0] for call in current.mcp.calls] == [
        "context_snapshot", "write_spec", "validate", "health_check"
    ]


def test_enabled_history_persists_visible_turn_and_reports_embedding_unavailable(tmp_path, monkeypatch):
    monkeypatch.setattr("specnative_pilot.session.SpecNativeAgent", FakeAgent)
    current = AgentSession.from_mcp(
        config(tmp_path, history=True), "demo", FakeMcp(), model_builder=lambda _: object()
    )
    result = current.message("idea")

    from specnative_pilot.history import HistoryStore

    records = HistoryStore(tmp_path / ".specnative/agent/memory.sqlite3").list_records()
    assert records["turns"][0]["user_message"] == "idea"
    assert records["turns"][0]["assistant_message"] == "response: idea"
    assert "embedding_model" in result["memory_warning"]


def test_reject_does_not_write_and_stale_token_fails(tmp_path, monkeypatch):
    current = session(tmp_path, monkeypatch)
    result = current.message("idea")
    rejected = current.reject(result["approval_token"])
    assert rejected["status"] == "rejected"
    assert not [call for call in current.mcp.calls if call[0] == "write_spec"]
    with pytest.raises(SessionError, match="Token"):
        current.approve(result["approval_token"])


def test_failed_approval_keeps_proposal_pending_for_retry(tmp_path, monkeypatch):
    current = session(tmp_path, monkeypatch)
    result = current.message("idea")
    original = current.mcp.approved_calls
    attempts = {"writes": 0}

    @contextmanager
    def fails_once(required):
        def call(name, **arguments):
            if name == "write_spec" and attempts["writes"] == 0:
                attempts["writes"] += 1
                raise RuntimeError("temporary MCP error")
            return original_call(name, **arguments)

        original_call = current.mcp.call
        yield call

    current.mcp.approved_calls = fails_once
    with pytest.raises(RuntimeError, match="temporary MCP error"):
        current.approve(result["approval_token"])
    assert current.pending is not None
    applied = current.approve(result["approval_token"])
    assert applied["status"] == "applied"
    assert current.pending is None


def test_template_requires_explicit_command_and_approval(tmp_path, monkeypatch):
    current = session(tmp_path, monkeypatch)
    normal = current.message("usa una plantilla feature-rest-endpoint")
    assert normal["status"] == "approval_required"
    assert normal["action"] == "proposals"
    current.reject(normal["approval_token"])

    invalid = current.message("/template missing")
    assert invalid["status"] == "template_invalid"
    assert not [call for call in current.mcp.calls if call[0] == "apply_spec_template"]

    valid = current.message("/template feature-rest-endpoint")
    assert valid["action"] == "template"
    current.approve(valid["approval_token"])
    assert [call[0] for call in current.mcp.calls if call[0] == "apply_spec_template"] == [
        "apply_spec_template"
    ]


def test_manager_reports_preflight_without_building_model(tmp_path, monkeypatch):
    class InvalidMcp(FakeMcp):
        def __init__(self, *args, **kwargs):
            super().__init__("Validation failed: missing context")

    monkeypatch.setattr("specnative_pilot.session.SpecNativeMcp", InvalidMcp)
    monkeypatch.setattr("specnative_pilot.session.build_model", lambda _: pytest.fail("model built"))
    monkeypatch.setattr("specnative_pilot.session.record_failure", lambda *args, **kwargs: None)
    monkeypatch.setenv("OPENAI_API_KEY", "test-key")
    result = SessionManager(config(tmp_path)).start("demo")
    assert result["status"] == "preflight_failed"


def test_manager_reports_missing_credentials_with_auth_command(tmp_path, monkeypatch):
    monkeypatch.delenv("OPENAI_API_KEY", raising=False)
    monkeypatch.setattr(
        "specnative_pilot.session.resolve_credentials",
        lambda config: SimpleNamespace(model=config.model, api_base=config.api_base, api_key=None),
    )
    monkeypatch.setattr("specnative_pilot.session.record_failure", lambda *args, **kwargs: None)
    monkeypatch.setattr("specnative_pilot.session.SpecNativeMcp", lambda *_: pytest.fail("MCP must not start"))
    result = SessionManager(config(tmp_path)).start("demo")
    assert result["status"] == "credentials_missing"
    assert "OPENAI_API_KEY" in result["text"]
    assert "asn --auth" in result["text"]


def test_manager_returns_model_eval_path_in_session_start(tmp_path, monkeypatch):
    path = tmp_path / "asn-eval-demo" / "model-calls.jsonl"

    class StartedSession:
        session_id = "session-id"
        eval_log_path = path
        model_id = "test/model"

        @staticmethod
        def _result(status, text, **extra):
            return {"status": status, "text": text, **extra}

    monkeypatch.setattr(
        "specnative_pilot.session.resolve_credentials",
        lambda _: SimpleNamespace(model="model", api_base=None, api_key="test-key"),
    )
    monkeypatch.setattr("specnative_pilot.session.missing_credential_names", lambda *_: [])
    monkeypatch.setattr("specnative_pilot.session.AgentSession.create", lambda *_args: StartedSession())

    result = SessionManager(config(tmp_path)).start("demo")

    assert result["status"] == "ready"
    assert result["eval_log"] == str(path)


def test_manager_logs_preflight_failure_without_returning_log_to_client(tmp_path, monkeypatch):
    calls = []

    class InvalidMcp(FakeMcp):
        def __init__(self, *args, **kwargs):
            super().__init__("Validation failed: missing context")

    monkeypatch.setattr("specnative_pilot.session.SpecNativeMcp", InvalidMcp)
    monkeypatch.setattr("specnative_pilot.session.build_model", lambda _: pytest.fail("model built"))
    monkeypatch.setattr("specnative_pilot.session.record_failure", lambda *args, **kwargs: calls.append((args, kwargs)))
    monkeypatch.setenv("OPENAI_API_KEY", "test-key")

    result = SessionManager(config(tmp_path)).start("demo")

    assert result["status"] == "preflight_failed"
    assert len(calls) == 1
    assert calls[0][0][0] == "agent_mcp_preflight"


def test_manager_logs_preflight_failure_without_returning_log_to_client(tmp_path, monkeypatch):
    calls = []

    class InvalidMcp(FakeMcp):
        def __init__(self, *args, **kwargs):
            super().__init__("Validation failed: missing context")

    monkeypatch.setattr("specnative_pilot.session.SpecNativeMcp", InvalidMcp)
    monkeypatch.setattr("specnative_pilot.session.build_model", lambda _: pytest.fail("model built"))
    monkeypatch.setattr("specnative_pilot.session.record_failure", lambda *args, **kwargs: calls.append((args, kwargs)))
    monkeypatch.setenv("OPENAI_API_KEY", "test-key")

    result = SessionManager(config(tmp_path)).start("demo")

    assert result["status"] == "preflight_failed"
    assert len(calls) == 1
    assert calls[0][0][0] == "agent_mcp_preflight"


def test_an_existing_spec_is_requested_whole_because_an_approved_write_replaces_it(tmp_path, monkeypatch):
    spec = tmp_path / "spec-native" / "specs" / "demo" / "SPEC.md"
    spec.parent.mkdir(parents=True)
    spec.write_text("# SPEC.md\n", encoding="utf-8")
    current = session(tmp_path, monkeypatch)
    assert ("context_snapshot", {"initiative": "demo", "full": True}) in current.mcp.calls


def test_a_new_initiative_gets_the_compact_project_snapshot(tmp_path, monkeypatch):
    current = session(tmp_path, monkeypatch)
    assert ("context_snapshot", {"initiative": ""}) in current.mcp.calls
