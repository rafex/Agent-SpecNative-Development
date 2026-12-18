//! La CLI: validación de argumentos, comandos administrativos y diagnósticos contra un proveedor local.

#![allow(clippy::unwrap_used, clippy::expect_used)] // en pruebas, un fallo es el mensaje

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
        history: Some(Arc::new(NullHistory)),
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
fn the_version_carries_the_git_commit_and_needs_no_configuration() {
    // Sale en el análisis de argumentos: antes de leer configuración o credenciales.
    let error = Cli::try_parse_from(["asn", "--version"]).unwrap_err();
    assert_eq!(error.kind(), clap::error::ErrorKind::DisplayVersion);
    let shown = error.to_string();
    assert!(shown.starts_with(&format!("asn {}", env!("CARGO_PKG_VERSION"))), "{shown}");
    let hash = env!("ASN_GIT_HASH");
    if !hash.is_empty() {
        assert_eq!(shown.trim(), format!("asn {}+g{hash}", env!("CARGO_PKG_VERSION")));
    }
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
    assert!(
        out.contains("para: claude.")
            && out.contains("- .mcp.json")
            && out.contains("- .claude/skills/specnative-agent/SKILL.md"),
        "{out}"
    );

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

async fn run_cli_with_input(h: &Harness, args: &[&str], inputs: &[&str]) -> (i32, String) {
    let mut argv = vec!["asn"];
    argv.extend_from_slice(args);
    let mut term = ScriptedTerminal::new(inputs);
    let code = run(Cli::try_parse_from(argv).unwrap(), &h.ctx, &mut term, &mut NoPrompts).await;
    (code, term.text())
}

fn memory_path(h: &Harness) -> PathBuf {
    h.repo.path().join(".specnative/agent/memory.sqlite3")
}

#[tokio::test]
async fn history_commands_list_export_and_clear_the_local_memory() {
    use asn::history_store::{CallRecord, HistoryStore};
    use std::os::unix::fs::PermissionsExt;

    let h = harness(&[]);
    let repo = h.repo.path().to_str().unwrap();
    let (code, out) = run_cli(&h, &["history", "list", "--repo", repo]).await;
    assert_eq!((code, out.trim()), (0, "Llamadas al modelo: 0; turnos guardados: 0"));

    let store = HistoryStore::open(&memory_path(&h)).unwrap();
    store.record_turn("primera línea\nsegunda línea", "respuesta", "demo", None).unwrap();
    store
        .record_call(&CallRecord { elapsed_ms: 311.4, success: true, cached_tokens: Some(9), ..CallRecord::chat("m1") })
        .unwrap();
    store
        .record_call(&CallRecord {
            elapsed_ms: 5.0,
            success: false,
            error_type: Some("Timeout".into()),
            ..CallRecord::chat("m2")
        })
        .unwrap();
    let (code, out) = run_cli(&h, &["history", "list", "--repo", repo]).await;
    assert_eq!(code, 0);
    assert!(out.contains("Llamadas al modelo: 2; turnos guardados: 1"), "{out}");
    assert!(out.contains("[chat]  m1  311 ms  ok  caché=9 tokens"), "{out}");
    assert!(out.contains("[chat]  m2  5 ms  Timeout"), "{out}");
    assert!(out.contains("  demo  primera línea segunda línea"), "los saltos de línea se aplanan: {out}");

    let (code, out) = run_cli(&h, &["history", "export", "--repo", repo]).await;
    assert_eq!(code, 0);
    assert_eq!(out.lines().count(), 3, "{out}");
    assert!(out.starts_with("{\"type\": \"call\""), "{out}");

    let target = h.repo.path().join("salida/historial.jsonl");
    let (code, out) = run_cli(&h, &["history", "export", "--repo", repo, "--output", target.to_str().unwrap()]).await;
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("Historial exportado a "), "{out}");
    assert_eq!(std::fs::read_to_string(&target).unwrap().lines().count(), 3);
    assert_eq!(std::fs::metadata(&target).unwrap().permissions().mode() & 0o777, 0o600);

    // Sin --yes se pregunta, y cualquier cosa distinta de «s» cancela.
    let (code, out) = run_cli_with_input(&h, &["history", "clear", "--repo", repo], &["no"]).await;
    assert_eq!((code, out.trim()), (0, "Borrado cancelado."));
    assert_eq!(store.list_records(10).unwrap().turns.len(), 1);
    let (code, out) = run_cli_with_input(&h, &["history", "clear", "--repo", repo], &["Sí"]).await;
    assert_eq!((code, out.trim()), (0, "Historial local borrado."));
    assert!(store.list_records(10).unwrap().turns.is_empty());
    let (code, _) = run_cli(&h, &["history", "clear", "--repo", repo, "--yes"]).await;
    assert_eq!(code, 0);
}

#[tokio::test]
async fn index_search_and_status_without_an_index_exit_with_one_and_do_not_need_the_mcp() {
    let h = harness(&[]);
    let repo = h.repo.path().to_str().unwrap();
    let (code, out) = run_cli(&h, &["index", "search", "texto", "--repo", repo]).await;
    assert_eq!(code, 1);
    assert!(out.contains("No se puede buscar: el índice no existe: ejecuta `asn index build`."), "{out}");
    let (code, out) = run_cli(&h, &["index", "status", "--repo", repo]).await;
    assert_eq!(code, 1);
    assert!(out.contains(".specnative/agent/index.sqlite3: no existe: ejecuta `asn index build`"), "{out}");
}

#[tokio::test]
async fn index_eval_reads_the_query_set_and_needs_a_built_index() {
    let h = harness(&[]);
    let repo = h.repo.path().to_str().unwrap();
    let set = h.repo.path().join("consultas.json");
    std::fs::write(&set, r#"{"queries": [{"query": "algo", "expected": [{"path": "a.md"}]}]}"#).unwrap();
    let (code, out) = run_cli(&h, &["index", "eval", set.to_str().unwrap(), "--repo", repo]).await;
    assert_eq!(code, 1);
    assert!(out.contains("No se puede evaluar: el índice no existe"), "{out}");

    std::fs::write(&set, "no es json").unwrap();
    let (code, out) = run_cli(&h, &["index", "eval", set.to_str().unwrap(), "--repo", repo]).await;
    assert_eq!(code, 2);
    assert!(out.contains("No se pudo leer el conjunto de evaluación"), "{out}");
}

fn embedding_reply(vector: &[f32]) -> String {
    json!({"data": [{"embedding": vector, "index": 0}], "usage": {"prompt_tokens": 6, "total_tokens": 6}}).to_string()
}

#[tokio::test]
async fn test_embeddings_requires_a_model_and_a_credential() {
    let h = harness(&[("SPECNATIVE_AGENT_API_BASE", "http://127.0.0.1:9/v1")]);
    let (code, out) = run_cli(&h, &["--secrets-backend", "none", "--test-embeddings"]).await;
    assert_eq!(code, 2);
    assert!(
        out.contains("Falló la validación de embeddings: Falta la credencial del endpoint de embeddings;"),
        "{out}"
    );
    assert!(out.contains("--embedding-no-api-key"), "dice cómo declarar un endpoint sin clave: {out}");
    let h = harness(&[("OPENAI_API_KEY", "k-123456789"), ("SPECNATIVE_AGENT_API_BASE", "http://127.0.0.1:9/v1")]);
    let (code, out) = run_cli(&h, &["--secrets-backend", "none", "--test-embeddings"]).await;
    assert_eq!(code, 2);
    assert!(out.contains("Configura [agent].embedding_model"), "{out}");
}

#[tokio::test]
async fn test_embeddings_validates_the_endpoint_and_marks_the_profile_as_tested() {
    use asn::history_store::HistoryStore;

    let (base, log) = serve(vec![(200, embedding_reply(&[0.5, 0.25, 1.0]))]).await;
    let h = harness(&[
        ("SPECNATIVE_AGENT_EMBEDDING_MODEL", "embed-x"),
        ("SPECNATIVE_AGENT_API_BASE", &base),
        ("OPENAI_API_KEY", "tok-EMB-SECRET-123456"),
    ]);
    let (code, out) = run_cli(&h, &["--secrets-backend", "none", "--test-embeddings"]).await;
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("Embeddings validados: modelo `embed-x`, endpoint http://127.0.0.1:"), "{out}");
    assert!(out.contains("dimensión 3"), "{out}");
    assert!(!out.contains("tok-EMB-SECRET"), "el token no se muestra: {out}");

    let request = log.lock().unwrap()[0].clone();
    assert!(request.request_line.starts_with("POST /v1/embeddings"), "{}", request.request_line);
    assert!(
        request.headers.to_lowercase().contains("authorization: bearer tok-emb-secret-123456"),
        "{}",
        request.headers
    );
    let body: serde_json::Value = serde_json::from_str(&request.body).unwrap();
    assert_eq!(body["model"], "embed-x");

    // El perfil queda anotado en la memoria, con la misma URL base.
    let store = HistoryStore::open(&memory_path(&h)).unwrap();
    assert!(store.embedding_profile_was_tested("embed-x", Some(&base)));
    assert!(!store.embedding_profile_was_tested("embed-x", Some("http://otra/v1")));
}

#[tokio::test]
async fn an_endpoint_without_a_key_is_validated_without_an_authorization_header() {
    use asn::history_store::HistoryStore;

    // Por la variable: sin ninguna credencial configurada, ni la del chat.
    let (base, log) = serve(vec![(200, embedding_reply(&[1.0, 0.0])), (200, embedding_reply(&[1.0, 0.0]))]).await;
    let h = harness(&[
        ("SPECNATIVE_AGENT_EMBEDDING_MODEL", "local-embed"),
        ("SPECNATIVE_AGENT_EMBEDDING_API_BASE", &base),
        ("SPECNATIVE_AGENT_EMBEDDING_NO_API_KEY", "true"),
    ]);
    let (code, out) = run_cli(&h, &["--secrets-backend", "none", "--test-embeddings"]).await;
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("Embeddings validados: modelo `local-embed`"), "{out}");
    assert!(!log.lock().unwrap()[0].headers.to_lowercase().contains("authorization"));
    assert!(HistoryStore::open(&memory_path(&h)).unwrap().embedding_profile_was_tested("local-embed", Some(&base)));

    // Por la opción, con la misma configuración salvo la variable.
    let h =
        harness(&[("SPECNATIVE_AGENT_EMBEDDING_MODEL", "local-embed"), ("SPECNATIVE_AGENT_EMBEDDING_API_BASE", &base)]);
    let (code, out) = run_cli(&h, &["--secrets-backend", "none", "--embedding-no-api-key", "--test-embeddings"]).await;
    assert_eq!(code, 0, "{out}");
    assert!(!log.lock().unwrap()[1].headers.to_lowercase().contains("authorization"));
}

#[tokio::test]
async fn test_embeddings_reports_http_failures_without_leaking_the_token() {
    let (base, _log) = serve(vec![(401, r#"{"error":{"message":"bad key tok-EMB-SECRET-123456"}}"#.into())]).await;
    let h = harness(&[
        ("SPECNATIVE_AGENT_EMBEDDING_MODEL", "embed-x"),
        ("SPECNATIVE_AGENT_API_BASE", &base),
        ("OPENAI_API_KEY", "tok-EMB-SECRET-123456"),
    ]);
    let (code, out) = run_cli(&h, &["--secrets-backend", "none", "--test-embeddings"]).await;
    assert_eq!(code, 2);
    assert!(out.contains("Falló la validación del endpoint de embeddings: HTTP 401"), "{out}");
    assert!(!out.contains("tok-EMB-SECRET"), "{out}");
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
    assert!(
        out.contains("Petición de diagnóstico:") && out.contains("Proveedor validado: modelo `gpt-x`, HTTP 200"),
        "{out}"
    );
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
    assert!(
        out.contains("Modelo configurado: gpt-x (disponible)")
            && out.contains("Modelos disponibles (2):")
            && out.contains("- otro"),
        "{out}"
    );

    let (base, _) = serve(vec![(200, json!({"data": [{"id": "otro"}]}).to_string())]).await;
    let h = harness_for(&base);
    let (code, out) = run_cli(&h, &["--secrets-backend", "none", "models"]).await;
    assert_eq!(code, 2);
    assert!(out.contains("no aparece en el catálogo"), "{out}");
}
