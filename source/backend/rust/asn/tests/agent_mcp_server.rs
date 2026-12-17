//! El servidor MCP del agente con un cliente rmcp de verdad: el contrato de las seis herramientas
//! en memoria y el ejecutable `asn-agent-mcp` por stdio.

#![allow(clippy::unwrap_used, clippy::expect_used)] // en pruebas, un fallo es el mensaje

mod support;

use std::path::Path;
use std::sync::Arc;

use asn::agent_mcp_server::{AgentMcpServer, INSTRUCTIONS};
use asn::config::{Config, LoadOptions, load_config};
use asn::env::Env;
use asn::failure_log::FailureLog;
use asn::history::NullHistory;
use asn::model::{BuiltModel, ModelProfile};
use asn::process::SystemRunner;
use asn::session_manager::{ModelFactory, SessionManager};
use rig_core::test_utils::{MockCompletionModel, MockTurn};
use rig_rmcp::rmcp::ServiceExt;
use rig_rmcp::rmcp::model::{CallToolRequestParams, CallToolResult};
use rig_rmcp::rmcp::transport::{ConfigureCommandExt, TokioChildProcess};
use rig_rmcp::{McpConnection, client_config};
use serde_json::{Value, json};
use support::*;

const TOOLS: [&str; 6] = [
    "agent_session_approve",
    "agent_session_close",
    "agent_session_message",
    "agent_session_reject",
    "agent_session_start",
    "agent_session_status",
];

async fn call(client: &McpConnection, tool: &str, arguments: Value) -> CallToolResult {
    let mut params = CallToolRequestParams::new(tool.to_owned());
    params.arguments = arguments.as_object().cloned();
    client.peer().call_tool(params).await.unwrap()
}

fn structured(result: &CallToolResult) -> Value {
    assert_ne!(result.is_error, Some(true), "{result:?}");
    result.structured_content.clone().expect("contenido estructurado")
}

/// Un servidor en memoria sobre el MCP falso y un modelo simulado.
async fn in_memory(turns: Vec<MockTurn>) -> (McpConnection, FakeConnector, tempfile::TempDir) {
    let repo = repo_with_initiatives(&["demo"]);
    let env = Env::with_home(repo.path())
        .set("SPECNATIVE_AGENT_MODEL", "gpt-x")
        .set("OPENAI_API_KEY", "sk-proj-SECRETSECRET")
        .set("SPECNATIVE_AGENT_API_BASE", "https://api.example.test/v1");
    let config = load_config(repo.path(), &LoadOptions::default(), &env).unwrap();
    let connector = FakeConnector::default();
    let shared = connector.clone();
    let model = MockCompletionModel::from_turns(turns);
    let models: Arc<ModelFactory> = Arc::new(move |_: &Config, credentials| {
        let profile = ModelProfile::new(credentials.model.clone(), credentials.api_base.clone(), None, None);
        Ok(BuiltModel { model: model.clone().into(), profile, eval: None })
    });
    let logs = tempfile::tempdir().unwrap();
    let manager = SessionManager::new(
        config,
        env,
        Arc::new(SystemRunner),
        Arc::new(FailureLog::new(vec![logs.path().to_path_buf()])),
        Arc::new(move |_: &Config| shared.clone()),
    )
    .with_models(models)
    .with_history(Arc::new(NullHistory));
    let (client_end, server_end) = tokio::io::duplex(64 * 1024);
    let server = AgentMcpServer::new(Arc::new(manager));
    tokio::spawn(async move { server.serve(server_end).await.unwrap().waiting().await });
    let running = client_config("asn-test", "0").serve(client_end).await.unwrap();
    (McpConnection::new(running), connector, repo)
}

#[tokio::test]
async fn the_server_offers_the_six_tools_and_its_instructions() {
    let (client, _, _repo) = in_memory(vec![]).await;
    let mut names: Vec<String> = client
        .list_tools(std::time::Duration::from_secs(5))
        .await
        .unwrap()
        .into_iter()
        .map(|tool| tool.name.to_string())
        .collect();
    names.sort();
    assert_eq!(names, TOOLS);
    let info = client.peer().peer_info().expect("información del servidor");
    assert_eq!(info.instructions.as_deref(), Some(INSTRUCTIONS));
    assert_eq!(
        info.server_info.as_ref().map(|s| s.name.as_str()),
        Some("asn-agent"),
        "el nombre que ya conocen los clientes"
    );
}

#[tokio::test]
async fn the_tool_schemas_require_what_the_pilot_required() {
    let (client, _, _repo) = in_memory(vec![]).await;
    let tools = client.list_tools(std::time::Duration::from_secs(5)).await.unwrap();
    let required = |name: &str| -> Vec<String> {
        let tool = tools.iter().find(|t| t.name == name).unwrap();
        let mut required: Vec<String> = tool
            .input_schema
            .get("required")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect();
        required.sort();
        required
    };
    assert!(required("agent_session_start").is_empty(), "iniciativa y modo son opcionales");
    assert_eq!(required("agent_session_message"), ["message", "session_id"]);
    assert_eq!(required("agent_session_approve"), ["approval_token", "session_id"], "confirm_deletions es opcional");
    let approve = tools.iter().find(|t| t.name == "agent_session_approve").unwrap();
    assert!(approve.input_schema["properties"].get("confirm_deletions").is_some());
    assert_eq!(required("agent_session_reject"), ["approval_token", "session_id"]);
    assert_eq!(required("agent_session_status"), ["session_id"]);
    assert_eq!(required("agent_session_close"), ["session_id"]);
}

#[tokio::test]
async fn a_whole_session_goes_through_the_protocol_with_an_explicit_approval() {
    let (client, connector, _repo) =
        in_memory(vec![propose("c1", "spec", "# SPEC nuevo"), MockTurn::text("Revisa.")]).await;
    let started = structured(&call(&client, "agent_session_start", json!({"initiative": "demo"})).await);
    assert_eq!(started["status"], "ready");
    let id = started["session_id"].as_str().unwrap().to_owned();

    let proposed =
        structured(&call(&client, "agent_session_message", json!({"session_id": id, "message": "define"})).await);
    assert_eq!(proposed["status"], "approval_required");
    let token = proposed["approval_token"].as_str().unwrap().to_owned();
    assert!(connector.calls.lock().unwrap().iter().all(|(name, _)| !name.starts_with("write_")));

    let status = structured(&call(&client, "agent_session_status", json!({"session_id": id})).await);
    assert_eq!(status["pending"], true);

    let applied =
        structured(&call(&client, "agent_session_approve", json!({"session_id": id, "approval_token": token})).await);
    assert_eq!(applied["status"], "applied", "{applied}");
    assert!(connector.calls.lock().unwrap().iter().any(|(name, _)| name == "write_spec"));

    let closed = structured(&call(&client, "agent_session_close", json!({"session_id": id})).await);
    assert_eq!(closed, json!({"status": "closed", "session_id": id}));
}

#[tokio::test]
async fn a_failure_the_pilot_raised_is_a_tool_error_with_the_message() {
    let (client, _, _repo) = in_memory(vec![MockTurn::error("el proveedor falló")]).await;
    let id = structured(&call(&client, "agent_session_start", json!({"initiative": "demo"})).await)["session_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let result = call(&client, "agent_session_message", json!({"session_id": id, "message": "hola"})).await;
    assert_eq!(result.is_error, Some(true));
    assert!(format!("{result:?}").contains("el proveedor falló"));
}

#[tokio::test]
async fn approving_a_proposal_that_deletes_sections_needs_confirm_deletions() {
    let (client, connector, repo) =
        in_memory(vec![propose("c1", "spec", "# SPEC.md\n\n## Resumen\n\nTexto.\n"), MockTurn::text("Revisa.")]).await;
    std::fs::write(repo.path().join("spec-native/specs/demo/SPEC.md"), SECTIONED_SPEC).unwrap();
    let id = structured(&call(&client, "agent_session_start", json!({"initiative": "demo"})).await)["session_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let proposed =
        structured(&call(&client, "agent_session_message", json!({"session_id": id, "message": "resume"})).await);
    assert_eq!(proposed["proposals"][0]["removed_sections"], json!(["Alcance", "Riesgos", "Validación"]));
    let token = proposed["approval_token"].as_str().unwrap().to_owned();

    let refused =
        structured(&call(&client, "agent_session_approve", json!({"session_id": id, "approval_token": token})).await);
    assert_eq!(refused["status"], "error");
    assert!(refused["text"].as_str().unwrap().contains("confirm_deletions"), "{refused}");
    assert!(connector.calls.lock().unwrap().iter().all(|(name, _)| name != "write_spec"));

    let applied = structured(
        &call(
            &client,
            "agent_session_approve",
            json!({"session_id": id, "approval_token": token, "confirm_deletions": true}),
        )
        .await,
    );
    assert_eq!(applied["status"], "applied", "{applied}");
}

// ---- el ejecutable real ----

async fn spawn_binary(home: &Path, args: &[&str]) -> McpConnection {
    let process = tokio::process::Command::new(env!("CARGO_BIN_EXE_asn-agent-mcp")).configure(|cmd| {
        cmd.args(args)
            .env("HOME", home)
            .env("XDG_STATE_HOME", home.join("state"))
            .env("XDG_DATA_HOME", home.join("data"))
            .env("XDG_CONFIG_HOME", home.join("config"))
            .env("XDG_CACHE_HOME", home.join("cache"))
            .env("SPECNATIVE_MCP_UPDATE", "never")
            .env_remove("SPECNATIVE_AGENT_MODEL")
            .env_remove("SPECNATIVE_AGENT_API_BASE")
            .env_remove("OPENAI_API_KEY");
    });
    let transport = TokioChildProcess::new(process).unwrap();
    McpConnection::new(client_config("asn-test", "0").serve(transport).await.unwrap())
}

#[tokio::test]
async fn the_binary_serves_the_protocol_on_stdout_and_logs_failures_to_a_file_instead() {
    let repo = repo_with_initiatives(&["demo"]);
    let home = tempfile::tempdir().unwrap();
    let started_at = std::time::SystemTime::now() - std::time::Duration::from_secs(1);
    let client = spawn_binary(home.path(), &["--repo", repo.path().to_str().unwrap()]).await;

    assert_eq!(client.list_tools(std::time::Duration::from_secs(10)).await.unwrap().len(), 6);
    // Si algo ajeno al protocolo llegara a stdout, el cliente habría fallado al decodificarlo.
    let started = structured(&call(&client, "agent_session_start", json!({"initiative": "demo"})).await);
    assert_eq!(started["status"], "credentials_missing", "{started}");
    assert!(started["text"].as_str().unwrap().contains("SPECNATIVE_AGENT_MODEL"));
    client.close().await;

    // El registro va al primer directorio escribible: /var/log/asn (p. ej. como root en la CI), el de
    // estado del usuario o /tmp/asn. Vale el que se escribió durante esta prueba.
    let candidates = [
        std::path::PathBuf::from("/var/log/asn"),
        home.path().join("state/asn/logs"),
        std::path::PathBuf::from("/tmp/asn"),
    ];
    let written = candidates
        .iter()
        .map(|dir| dir.join("asn-failures.jsonl"))
        .find(|log| std::fs::metadata(log).and_then(|m| m.modified()).is_ok_and(|modified| modified >= started_at))
        .expect("un registro de fallos escrito durante la prueba");
    let content = std::fs::read_to_string(&written).unwrap();
    assert!(content.contains("agent_mcp_start"), "{content}");
}

#[test]
fn the_binary_rejects_sse_with_a_clear_message_and_a_silent_stdout() {
    let home = tempfile::tempdir().unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_asn-agent-mcp"))
        .args(["--transport", "sse"])
        .env("HOME", home.path())
        .env("XDG_STATE_HOME", home.path().join("state"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("sse"));
}

#[test]
fn the_mcp_python_and_mcp_script_options_come_together() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_asn-agent-mcp"))
        .args(["--mcp-python", "python3"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("--mcp-script"));
}

// ---- el ejecutable contra el MCP real del framework y un proveedor HTTP local ----

fn real_mcp() -> Option<(std::path::PathBuf, std::path::PathBuf, std::path::PathBuf)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../..").canonicalize().ok()?;
    let python = std::env::var_os("ASN_TEST_MCP_PYTHON")
        .map(Into::into)
        .unwrap_or_else(|| root.join(".specnative/.venv/bin/python"));
    let script = std::env::var_os("ASN_TEST_MCP_SCRIPT")
        .map(Into::into)
        .unwrap_or_else(|| root.join("../SpecNative-Development/tools/specnative_mcp.py"));
    if python.is_file() && script.is_file() {
        Some((root, python, script))
    } else {
        eprintln!("omitida: no hay Python con `mcp` o el script del framework");
        None
    }
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

#[tokio::test]
async fn the_binary_runs_a_session_against_the_real_framework_mcp_and_a_local_provider() {
    let Some((root, python, script)) = real_mcp() else { return };
    let repo = tempfile::tempdir().unwrap();
    copy_tree(&root.join("spec-native"), &repo.path().join("spec-native"));
    std::fs::copy(root.join("AGENTS.md"), repo.path().join("AGENTS.md")).unwrap();
    std::fs::create_dir_all(repo.path().join(".specnative")).unwrap();
    std::fs::copy(root.join(".specnative/SCHEMA.md"), repo.path().join(".specnative/SCHEMA.md")).unwrap();
    let home = tempfile::tempdir().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let reply = json!({"choices": [{"index": 0, "finish_reason": "stop", "message": {"role": "assistant", "content": "Hola desde el proveedor local."}}],
        "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2}})
    .to_string();
    let (base, _seen) = serve(vec![(200, reply)]).await;

    let process = tokio::process::Command::new(env!("CARGO_BIN_EXE_asn-agent-mcp")).configure(|cmd| {
        cmd.args([
            "--repo",
            repo.path().to_str().unwrap(),
            "--mcp-python",
            python.to_str().unwrap(),
            "--mcp-script",
            script.to_str().unwrap(),
            "--secrets-backend",
            "none",
        ])
        .env("HOME", home.path())
        .env("XDG_STATE_HOME", home.path().join("state"))
        .env("TMPDIR", tmp.path())
        .env("SPECNATIVE_AGENT_MODEL", "gpt-x")
        .env("SPECNATIVE_AGENT_API_BASE", &base)
        .env("OPENAI_API_KEY", "tok-E2E-SECRET-123456");
    });
    let client = McpConnection::new(
        client_config("asn-test", "0").serve(TokioChildProcess::new(process).unwrap()).await.unwrap(),
    );

    let needs = structured(&call(&client, "agent_session_start", json!({})).await);
    assert_eq!(needs["status"], "initiative_required", "{needs}");
    assert!(needs["initiatives"].as_str().unwrap().contains("SPEC-0001"), "{needs}");

    let started = structured(&call(&client, "agent_session_start", json!({"initiative": "demo-memoria"})).await);
    assert_eq!(started["status"], "ready", "{started}");
    assert_eq!(started["model"], "gpt-x");
    let eval_log = started["eval_log"].as_str().expect("ruta del registro de evaluación");
    assert!(eval_log.starts_with(tmp.path().to_str().unwrap()), "{eval_log}");
    assert!(!started.to_string().contains("tok-E2E"));
    let id = started["session_id"].as_str().unwrap().to_owned();

    let answer =
        structured(&call(&client, "agent_session_message", json!({"session_id": id, "message": "hola"})).await);
    assert_eq!(
        (answer["status"].as_str(), answer["text"].as_str()),
        (Some("question"), Some("Hola desde el proveedor local.")),
        "{answer}"
    );
    let events = std::fs::read_to_string(eval_log).unwrap();
    assert_eq!(events.lines().count(), 1, "una petición al modelo");
    assert!(!events.contains("tok-E2E"));

    assert_eq!(structured(&call(&client, "agent_session_close", json!({"session_id": id})).await)["status"], "closed");
    client.close().await;
}
