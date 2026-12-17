//! El gestor de sesiones del servidor MCP del agente: estados de arranque, mensajes, aprobación,
//! errores como estado y registro de fallos sin credenciales.

#![allow(clippy::unwrap_used, clippy::expect_used)] // en pruebas, un fallo es el mensaje

mod support;

use std::sync::Arc;

use asn::config::Config;
use asn::env::Env;
use asn::failure_log::{FailureLog, read_events};
use asn::history::NullHistory;
use asn::model::{BuiltModel, ModelProfile};
use asn::process::SystemRunner;
use asn::session_manager::{ModelFactory, SessionManager};
use rig_core::test_utils::{MockCompletionModel, MockTurn};
use serde_json::Value;
use support::*;

const KEY: &str = "sk-proj-SECRETSECRET";

struct Fixture {
    manager: SessionManager<FakeConnector>,
    connector: FakeConnector,
    logs: tempfile::TempDir,
    _repo: tempfile::TempDir,
}

fn mock_models(turns: Vec<MockTurn>) -> Arc<ModelFactory> {
    let model = MockCompletionModel::from_turns(turns);
    Arc::new(move |_config: &Config, credentials| {
        let profile = ModelProfile::new(credentials.model.clone(), credentials.api_base.clone(), None, None);
        Ok(BuiltModel { model: model.clone().into(), profile, eval: None })
    })
}

fn fixture(env: impl FnOnce(Env) -> Env, turns: Vec<MockTurn>) -> Fixture {
    let repo = repo_with_initiatives(&["demo"]);
    let logs = tempfile::tempdir().unwrap();
    let env = env(Env::with_home(repo.path()));
    let config = asn::config::load_config(repo.path(), &asn::config::LoadOptions::default(), &env).unwrap();
    let connector = FakeConnector::default();
    let shared = connector.clone();
    let manager = SessionManager::new(
        config,
        env,
        Arc::new(SystemRunner),
        Arc::new(FailureLog::new(vec![logs.path().to_path_buf()])),
        Arc::new(move |_config: &Config| shared.clone()),
    )
    .with_models(mock_models(turns))
    .with_history(Arc::new(NullHistory));
    Fixture { manager, connector, logs, _repo: repo }
}

fn configured(env: Env) -> Env {
    env.set("SPECNATIVE_AGENT_MODEL", "gpt-x")
        .set("OPENAI_API_KEY", KEY)
        .set("SPECNATIVE_AGENT_API_BASE", "https://api.example.test/v1")
}

impl Fixture {
    fn failures(&self) -> Vec<Value> {
        read_events(&self.logs.path().join("asn-failures.jsonl"))
    }

    async fn ready(&self) -> String {
        let started = self.manager.start(Some("demo"), None).await;
        assert_eq!(started["status"], "ready", "{started}");
        started["session_id"].as_str().unwrap().to_owned()
    }
}

#[tokio::test]
async fn missing_credentials_say_how_to_configure_them_and_are_logged() {
    let f = fixture(|env| env, vec![]);
    let result = f.manager.start(Some("demo"), None).await;
    assert_eq!(result["status"], "credentials_missing");
    let text = result["text"].as_str().unwrap();
    assert!(text.contains("SPECNATIVE_AGENT_MODEL") && text.contains("OPENAI_API_KEY"), "{text}");
    assert!(result.get("session_id").is_none());
    assert_eq!(f.failures()[0]["operation"], "agent_mcp_start");
    assert_eq!(f.manager.open_sessions(), 0);
}

#[tokio::test]
async fn a_failed_validation_is_a_preflight_failure_that_closes_the_connection_and_opens_no_session() {
    let f = fixture(configured, vec![]);
    *f.connector.validation.lock().unwrap() = "Validation failed:\n  - missing file: AGENTS.md".into();
    let result = f.manager.start(Some("demo"), None).await;
    assert_eq!(result["status"], "preflight_failed");
    assert!(result["text"].as_str().unwrap().contains("missing file: AGENTS.md"));
    assert_eq!(f.manager.open_sessions(), 0);
    assert_eq!(f.failures()[0]["operation"], "agent_mcp_preflight");
    let calls: Vec<String> = f.connector.calls.lock().unwrap().iter().map(|(name, _)| name.clone()).collect();
    assert_eq!(calls, ["validate"], "sin iniciativa ni modelo: nada más se consulta");
}

#[tokio::test]
async fn without_an_initiative_the_existing_ones_are_listed() {
    let f = fixture(configured, vec![]);
    let result = f.manager.start(None, None).await;
    assert_eq!(result["status"], "initiative_required");
    assert_eq!(result["initiatives"], "demo\notra");
    assert_eq!(result["text"], "Debes indicar una iniciativa antes de iniciar la sesión.");
    assert_eq!(f.manager.open_sessions(), 0);
}

#[tokio::test]
async fn a_started_session_reports_its_model_and_never_the_key() {
    let f = fixture(configured, vec![]);
    let result = f.manager.start(Some("demo"), Some("batch")).await;
    assert_eq!(result["status"], "ready");
    assert_eq!((result["initiative"].as_str(), result["text"].as_str()), (Some("demo"), Some("Sesión ASN iniciada.")));
    assert_eq!(result["model"], "gpt-x");
    assert!(result["session_id"].as_str().unwrap().len() >= 16);
    assert!(!result.to_string().contains(KEY));
    assert_eq!(f.manager.open_sessions(), 1);
}

#[tokio::test]
async fn a_proposal_needs_the_token_and_writes_only_after_approval() {
    let f = fixture(configured, vec![propose("c1", "spec", "# SPEC nuevo"), MockTurn::text("Revisa la propuesta.")]);
    let id = f.ready().await;

    let proposed = f.manager.message(&id, "define el portal").await.unwrap();
    assert_eq!(proposed["status"], "approval_required");
    assert_eq!(proposed["action"], "proposals");
    let token = proposed["approval_token"].as_str().unwrap().to_owned();
    assert!(
        f.connector.calls.lock().unwrap().iter().all(|(name, _)| !name.starts_with("write_")),
        "nada se escribe antes"
    );

    let pending = f.manager.status(&id).unwrap();
    assert_eq!((pending["status"].as_str(), pending["pending"].as_bool()), (Some("approval_required"), Some(true)));
    assert_eq!(pending["approval_token"], token.as_str());

    let wrong = f.manager.approve(&id, "token-equivocado", false).await.unwrap();
    assert_eq!(wrong["status"], "error");
    assert!(f.connector.calls.lock().unwrap().iter().all(|(name, _)| !name.starts_with("write_")));

    let applied = f.manager.approve(&id, &token, false).await.unwrap();
    assert_eq!(applied["status"], "applied", "{applied}");
    let writes: Vec<String> =
        f.connector.calls.lock().unwrap().iter().map(|(n, _)| n.clone()).filter(|n| n.starts_with("write_")).collect();
    assert_eq!(writes, ["write_spec"]);
    assert_eq!(f.manager.status(&id).unwrap()["pending"], false);
}

#[tokio::test]
async fn rejecting_discards_the_proposal_without_writing() {
    let f = fixture(configured, vec![propose("c1", "spec", "# SPEC"), MockTurn::text("ok")]);
    let id = f.ready().await;
    let token = f.manager.message(&id, "define").await.unwrap()["approval_token"].as_str().unwrap().to_owned();
    let rejected = f.manager.reject(&id, &token).unwrap();
    assert_eq!(rejected["status"], "rejected");
    assert!(f.connector.calls.lock().unwrap().iter().all(|(name, _)| !name.starts_with("write_")));
}

#[tokio::test]
async fn an_unknown_session_is_an_error_status_and_the_failure_is_logged_with_the_model() {
    let f = fixture(configured, vec![]);
    for (name, result) in [
        ("agent_mcp_message", f.manager.message("nada", "hola").await),
        ("agent_mcp_status", f.manager.status("nada")),
        ("agent_mcp_reject", f.manager.reject("nada", "t")),
        ("agent_mcp_close", f.manager.close("nada").await),
        ("agent_mcp_approve", f.manager.approve("nada", "t", false).await),
    ] {
        let value = result.unwrap();
        assert_eq!(
            (value["status"].as_str(), value["text"].as_str()),
            (Some("error"), Some("Sesión inexistente.")),
            "{name}"
        );
        assert_eq!(value["session_id"], "nada");
    }
    let operations: Vec<String> = f.failures().iter().map(|e| e["operation"].as_str().unwrap().to_owned()).collect();
    assert_eq!(
        operations,
        ["agent_mcp_message", "agent_mcp_status", "agent_mcp_reject", "agent_mcp_close", "agent_mcp_approve"]
    );
}

#[tokio::test]
async fn a_pending_proposal_blocks_new_messages() {
    let f = fixture(configured, vec![propose("c1", "spec", "# SPEC"), MockTurn::text("ok")]);
    let id = f.ready().await;
    f.manager.message(&id, "define").await.unwrap();
    let blocked = f.manager.message(&id, "otra cosa").await.unwrap();
    assert_eq!(blocked["status"], "error");
    assert!(blocked["text"].as_str().unwrap().contains("propuesta pendiente"), "{blocked}");
}

#[tokio::test]
async fn a_model_failure_is_raised_to_the_client_and_logged_without_the_key() {
    let f = fixture(configured, vec![MockTurn::error(format!("el proveedor falló con {KEY}"))]);
    let id = f.ready().await;
    let error = f.manager.message(&id, "hola").await.unwrap_err();
    assert!(error.contains("el proveedor falló"), "{error}");
    let log = std::fs::read_to_string(f.logs.path().join("asn-failures.jsonl")).unwrap();
    assert!(!log.contains(KEY), "la clave no debe llegar al registro: {log}");
    let event = &f.failures()[0];
    assert_eq!((event["operation"].as_str(), event["model"].as_str()), (Some("agent_mcp_message"), Some("gpt-x")));
}

#[tokio::test]
async fn closing_releases_the_session_and_closing_twice_is_an_error_status() {
    let f = fixture(configured, vec![]);
    let id = f.ready().await;
    assert_eq!(f.manager.close(&id).await.unwrap()["status"], "closed");
    assert_eq!(f.manager.open_sessions(), 0);
    assert_eq!(f.manager.close(&id).await.unwrap()["status"], "error");
}

#[tokio::test]
async fn close_all_ends_every_open_session() {
    let f = fixture(configured, vec![]);
    f.ready().await;
    f.ready().await;
    assert_eq!(f.manager.open_sessions(), 2);
    f.manager.close_all().await;
    assert_eq!(f.manager.open_sessions(), 0);
}
