//! La CLI: validación de argumentos, comandos administrativos y diagnósticos contra un proveedor local.

mod support;

use std::path::PathBuf;
use std::sync::Arc;

use asn::cli::{Cli, Context, run};
use asn::env::Env;
use asn::failure_log::{FailureLog, read_events};
use asn::history::NullHistory;
use asn::process::{Cmd, CommandRunner, Outcome};
use asn::secret_setup::Prompter;
use clap::Parser;
use serde_json::json;
use support::*;

/// Sin programas externos: lo que no sea `none` en secretos falla de forma explícita.
struct NoPrograms;

impl CommandRunner for NoPrograms {
    fn which(&self, _name: &str) -> Option<PathBuf> {
        None
    }
    fn run(&self, _cmd: &Cmd) -> std::io::Result<Outcome> {
        Err(std::io::Error::other("no se esperaba ejecutar programas"))
    }
}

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

struct Harness {
    ctx: Context,
    repo: tempfile::TempDir,
    logs: tempfile::TempDir,
}

fn harness(env_vars: &[(&str, &str)]) -> Harness {
    let repo = tempfile::tempdir().unwrap();
    let logs = tempfile::tempdir().unwrap();
    let mut env = Env::with_home(repo.path());
    for (name, value) in env_vars {
        env = env.set(name, value);
    }
    let ctx = Context {
        env,
        runner: Arc::new(NoPrograms),
        cwd: repo.path().to_path_buf(),
        failures: Arc::new(FailureLog::new(vec![logs.path().to_path_buf()])),
        history: Arc::new(NullHistory),
    };
    Harness { ctx, repo, logs }
}

async fn run_cli(h: &Harness, args: &[&str]) -> (i32, String) {
    let mut argv = vec!["asn"];
    argv.extend_from_slice(args);
    let cli = Cli::try_parse_from(argv).unwrap();
    let mut term = ScriptedTerminal::new(&[]);
    let code = run(cli, &h.ctx, &mut term, &mut NoPrompts).await;
    (code, term.text())
}

fn failures(h: &Harness) -> Vec<serde_json::Value> {
    read_events(&h.logs.path().join("asn-failures.jsonl"))
}

fn rejected(args: &[&str]) -> bool {
    let mut argv = vec!["asn"];
    argv.extend_from_slice(args);
    Cli::try_parse_from(argv).is_err()
}

#[test]
fn incompatible_flags_are_rejected_by_the_parser() {
    assert!(rejected(&["--test", "--test-mcp"]));
    assert!(rejected(&["--test-mcp", "--test-embeddings"]));
    assert!(rejected(&["--auth", "--test"]));
    assert!(rejected(&["--mcp-python", "/usr/bin/python3"]));
    assert!(rejected(&["--mcp-script", "/x/mcp.py"]));
    assert!(rejected(&["--question-mode", "otro"]));
    assert!(rejected(&["--secrets-backend", "vault"]));
    assert!(rejected(&["secrets", "init"]));
    assert!(rejected(&["setup", "--clients", "vim"]));
    assert!(!rejected(&["--mcp-python", "/usr/bin/python3", "--mcp-script", "/x/mcp.py"]));
    assert!(!rejected(&["secrets", "init", "--backend", "sops"]));
}

#[tokio::test]
async fn setup_installs_the_integrations_and_is_idempotent() {
    let h = harness(&[]);
    let repo = h.repo.path().to_str().unwrap();
    let (code, out) = run_cli(&h, &["setup", "--repo", repo, "--clients", "claude"]).await;
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("para: claude.") && out.contains("- .mcp.json") && out.contains("- .claude/skills/specnative-agent/SKILL.md"), "{out}");

    let (code, out) = run_cli(&h, &["setup", "--repo", repo, "--clients", "claude"]).await;
    assert_eq!(code, 0);
    assert!(out.contains("La configuración ya estaba actualizada."), "{out}");
}

#[tokio::test]
async fn setup_failures_exit_with_two() {
    let h = harness(&[]);
    let (code, out) = run_cli(&h, &["setup", "--repo", "/no/existe/nunca"]).await;
    assert_eq!(code, 2);
    assert!(out.starts_with("Error configurando ASN:"), "{out}");
}

#[tokio::test]
async fn memory_commands_explain_they_are_not_ported_yet() {
    let h = harness(&[]);
    for args in [&["history", "list"][..], &["index", "build"], &["index", "search", "texto"]] {
        let (code, out) = run_cli(&h, args).await;
        assert_eq!(code, 2, "{args:?}");
        assert!(out.contains("TASK-AGENTE-SPECNATIV-0034"), "{out}");
    }
    let (code, _) = run_cli(&h, &["--test-embeddings"]).await;
    assert_eq!(code, 2);
}

#[tokio::test]
async fn missing_credentials_stop_with_instructions_and_a_log_entry() {
    let h = harness(&[]);
    let (code, out) = run_cli(&h, &["--secrets-backend", "none", "--test"]).await;
    assert_eq!(code, 2);
    assert!(out.contains("Faltan credenciales ASN") && out.contains("SPECNATIVE_AGENT_MODEL"), "{out}");
    assert_eq!(failures(&h)[0]["operation"], "credentials");
}

fn provider_env(base: &str) -> Vec<(String, String)> {
    vec![
        ("SPECNATIVE_AGENT_MODEL".into(), "gpt-x".into()),
        ("SPECNATIVE_AGENT_API_BASE".into(), base.into()),
        ("OPENAI_API_KEY".into(), "tok-CLI-SECRET-123456".into()),
    ]
}

fn harness_for(base: &str) -> Harness {
    let vars = provider_env(base);
    let refs: Vec<(&str, &str)> = vars.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    harness(&refs)
}

#[tokio::test]
async fn test_flag_shows_the_masked_request_and_validates_the_provider() {
    let reply = json!({"choices": [{"finish_reason": "tool_calls", "message": {"role": "assistant", "content": null,
        "tool_calls": [{"id": "c", "type": "function", "function": {
            "name": "asn_tool_call_probe", "arguments": "{\"ok\":\"ASN tool calling funciona\"}"}}]}}]})
    .to_string();
    let (base, log) = serve(vec![(200, reply)]).await;
    let h = harness_for(&base);
    let (code, out) = run_cli(&h, &["--secrets-backend", "none", "--test"]).await;

    assert_eq!(code, 0, "{out}");
    assert!(out.contains("Petición de diagnóstico:") && out.contains("Proveedor validado: modelo `gpt-x`, HTTP 200"), "{out}");
    assert!(!out.contains("CLI-SECRET"), "el token no debe salir por pantalla: {out}");
    assert!(log.lock().unwrap()[0].headers.contains("authorization: bearer tok-cli-secret-123456"));
}

#[tokio::test]
async fn test_flag_failure_is_logged_without_the_token() {
    let body = json!({"error": {"message": "invalid key tok-CLI-SECRET-123456"}}).to_string();
    let (base, _) = serve(vec![(401, body)]).await;
    let h = harness_for(&base);
    let (code, out) = run_cli(&h, &["--secrets-backend", "none", "--test"]).await;

    assert_eq!(code, 2);
    assert!(out.contains("Falló la validación del proveedor: El proveedor respondió HTTP 401"), "{out}");
    let logged = failures(&h)[0].to_string();
    assert!(logged.contains("provider_test") && !logged.contains("CLI-SECRET"), "{logged}");
}

#[tokio::test]
async fn models_lists_the_catalog_and_fails_when_the_model_is_missing() {
    let (base, _) = serve(vec![(200, json!({"data": [{"id": "gpt-x"}, {"id": "otro"}]}).to_string())]).await;
    let h = harness_for(&base);
    let (code, out) = run_cli(&h, &["--secrets-backend", "none", "models"]).await;
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("Modelo configurado: gpt-x (disponible)") && out.contains("Modelos disponibles (2):") && out.contains("- otro"), "{out}");

    let (base, _) = serve(vec![(200, json!({"data": [{"id": "otro"}]}).to_string())]).await;
    let h = harness_for(&base);
    let (code, out) = run_cli(&h, &["--secrets-backend", "none", "models"]).await;
    assert_eq!(code, 2);
    assert!(out.contains("no aparece en el catálogo"), "{out}");
}

