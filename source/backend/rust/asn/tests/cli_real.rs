//! La CLI de punta a punta: MCP real del framework + proveedor HTTP falso que habla Chat Completions.
//!
//! Necesita el venv del repositorio y el checkout hermano del framework (o `ASN_TEST_MCP_PYTHON` y
//! `ASN_TEST_MCP_SCRIPT`); si faltan, las pruebas se omiten con un aviso. Opera sobre este repositorio
//! sólo en lectura: nada se aprueba, así que nada se escribe.

mod support;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use asn::cli::{Cli, Context, run};
use asn::env::Env;
use asn::failure_log::FailureLog;
use asn::history::NullHistory;
use asn::process::SystemRunner;
use asn::secret_setup::Prompter;
use clap::Parser;
use serde_json::{Value, json};
use support::*;

struct NoPrompts;

impl Prompter for NoPrompts {
    fn ask(&mut self, _: &str) -> std::io::Result<String> {
        Ok(String::new())
    }
    fn ask_secret(&mut self, _: &str) -> std::io::Result<String> {
        Ok(String::new())
    }
    fn confirm(&mut self, _: &str) -> std::io::Result<bool> {
        Ok(false)
    }
}

fn paths() -> Option<(PathBuf, PathBuf, PathBuf)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../..").canonicalize().ok()?;
    let python = std::env::var_os("ASN_TEST_MCP_PYTHON").map(PathBuf::from).unwrap_or_else(|| root.join(".specnative/.venv/bin/python"));
    let script = std::env::var_os("ASN_TEST_MCP_SCRIPT")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("../SpecNative-Development/tools/specnative_mcp.py"));
    if python.is_file() && script.is_file() {
        Some((root, python, script))
    } else {
        eprintln!("omitida: no hay Python con `mcp` o el script del framework");
        None
    }
}

fn text_reply(text: &str) -> String {
    json!({"choices": [{"index": 0, "finish_reason": "stop", "message": {"role": "assistant", "content": text}}],
           "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2}})
    .to_string()
}

fn tool_reply(name: &str) -> String {
    json!({"choices": [{"index": 0, "finish_reason": "tool_calls", "message": {"role": "assistant", "content": null,
        "tool_calls": [{"id": "call_1", "type": "function", "function": {"name": name, "arguments": "{}"}}]}}],
           "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2}})
    .to_string()
}

async fn run_asn(base: &str, inputs: &[&str], extra: &[&str]) -> Option<(i32, String, tempfile::TempDir)> {
    let (root, python, script) = paths()?;
    let home = tempfile::tempdir().unwrap();
    let logs = tempfile::tempdir().unwrap();
    let env = Env::with_home(home.path())
        .set("SPECNATIVE_AGENT_MODEL", "gpt-x")
        .set("SPECNATIVE_AGENT_API_BASE", base)
        .set("OPENAI_API_KEY", "tok-E2E-SECRET-123456");
    let ctx = Context {
        env,
        runner: Arc::new(SystemRunner),
        cwd: root.clone(),
        failures: Arc::new(FailureLog::new(vec![logs.path().to_path_buf()])),
        history: Arc::new(NullHistory),
    };
    let (root_s, python_s, script_s) = (root.to_str()?, python.to_str()?, script.to_str()?);
    let mut argv = vec!["asn", "--repo", root_s, "--mcp-python", python_s, "--mcp-script", script_s, "--secrets-backend", "none"];
    argv.extend_from_slice(extra);
    let mut term = ScriptedTerminal::new(inputs);
    let code = run(Cli::try_parse_from(argv).unwrap(), &ctx, &mut term, &mut NoPrompts).await;
    Some((code, term.text(), logs))
}

#[tokio::test]
async fn a_conversation_reaches_the_provider_with_the_real_read_only_catalog() {
    let (base, log) = serve(vec![(200, text_reply("¿Qué problema resuelve el portal?"))]).await;
    let Some((code, out, _logs)) = run_asn(&base, &["Quiero un portal Wi-Fi", "/quit"], &["--initiative", "e2e-demo"]).await else {
        return;
    };

    assert_eq!(code, 0, "{out}");
    assert!(out.contains("Validation passed"), "el preflight corre con el MCP real: {out}");
    assert!(out.contains("Modelo activo: gpt-x") && out.contains("¿Qué problema resuelve el portal?"), "{out}");

    let request = log.lock().unwrap()[0].clone();
    assert!(request.request_line.starts_with("POST /v1/chat/completions") || request.request_line.contains("chat/completions"), "{}", request.request_line);
    let body: Value = serde_json::from_str(&request.body).unwrap();
    let tools: Vec<&str> = body["tools"].as_array().unwrap().iter().filter_map(|t| t["function"]["name"].as_str()).collect();
    assert!(tools.contains(&"propose_change") && tools.contains(&"status") && tools.contains(&"read_spec"), "{tools:?}");
    assert!(!tools.iter().any(|t| t.starts_with("write_") || *t == "apply_spec_template"), "el modelo no debe ver herramientas de escritura: {tools:?}");
    assert!(body["messages"].to_string().contains("Quiero un portal Wi-Fi"));
}

#[tokio::test]
async fn test_mcp_runs_the_full_model_tool_model_cycle() {
    let (base, log) = serve(vec![(200, tool_reply("status")), (200, text_reply("ASN_MCP_OK"))]).await;
    let Some((code, out, _logs)) = run_asn(&base, &[], &["--test-mcp"]).await else { return };

    assert_eq!(code, 0, "{out}");
    assert!(out.contains("Prueba agente-MCP validada") && out.contains("Peticiones al modelo: 2"), "{out}");
    let second: Value = serde_json::from_str(&log.lock().unwrap()[1].body).unwrap();
    assert!(second["messages"].to_string().contains("call_1"), "la segunda petición lleva el resultado de status");
}
