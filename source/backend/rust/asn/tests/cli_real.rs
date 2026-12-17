//! La CLI de punta a punta: MCP real del framework + proveedor HTTP falso que habla Chat Completions.
//!
//! Necesita el venv del repositorio y el checkout hermano del framework (o `ASN_TEST_MCP_PYTHON` y
//! `ASN_TEST_MCP_SCRIPT`); si faltan, las pruebas se omiten con un aviso. Opera sobre este repositorio
//! sólo en lectura: nada se aprueba, así que nada se escribe.

#![allow(clippy::unwrap_used, clippy::expect_used)] // en pruebas, un fallo es el mensaje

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
    let python = std::env::var_os("ASN_TEST_MCP_PYTHON")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join(".specnative/.venv/bin/python"));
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
        .set("OPENAI_API_KEY", "tok-E2E-SECRET-123456")
        // Los registros de evaluación viven y mueren con este directorio temporal.
        .set("TMPDIR", logs.path().to_str()?);
    let ctx = Context {
        env,
        runner: Arc::new(SystemRunner),
        cwd: root.clone(),
        failures: Arc::new(FailureLog::new(vec![logs.path().to_path_buf()])),
        history: Some(Arc::new(NullHistory)),
    };
    let (root_s, python_s, script_s) = (root.to_str()?, python.to_str()?, script.to_str()?);
    let mut argv =
        vec!["asn", "--repo", root_s, "--mcp-python", python_s, "--mcp-script", script_s, "--secrets-backend", "none"];
    argv.extend_from_slice(extra);
    let mut term = ScriptedTerminal::new(inputs);
    let code = run(Cli::try_parse_from(argv).unwrap(), &ctx, &mut term, &mut NoPrompts).await;
    Some((code, term.text(), logs))
}

#[tokio::test]
async fn a_conversation_reaches_the_provider_with_the_real_read_only_catalog() {
    let (base, log) = serve(vec![(200, text_reply("¿Qué problema resuelve el portal?"))]).await;
    let Some((code, out, _logs)) =
        run_asn(&base, &["Quiero un portal Wi-Fi", "/quit"], &["--initiative", "e2e-demo"]).await
    else {
        return;
    };

    assert_eq!(code, 0, "{out}");
    assert!(out.contains("Validation passed"), "el preflight corre con el MCP real: {out}");
    assert!(out.contains("Modelo activo: gpt-x") && out.contains("¿Qué problema resuelve el portal?"), "{out}");

    let request = log.lock().unwrap()[0].clone();
    assert!(
        request.request_line.starts_with("POST /v1/chat/completions")
            || request.request_line.contains("chat/completions"),
        "{}",
        request.request_line
    );
    let body: Value = serde_json::from_str(&request.body).unwrap();
    let tools: Vec<&str> =
        body["tools"].as_array().unwrap().iter().filter_map(|t| t["function"]["name"].as_str()).collect();
    assert!(
        tools.contains(&"propose_change") && tools.contains(&"status") && tools.contains(&"read_spec"),
        "{tools:?}"
    );
    assert!(
        !tools.iter().any(|t| t.starts_with("write_") || *t == "apply_spec_template"),
        "el modelo no debe ver herramientas de escritura: {tools:?}"
    );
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

    // La ruta del registro de evaluación se muestra y el archivo tiene las dos peticiones.
    let shown = out.lines().find_map(|line| line.strip_prefix("Eval temporal: ")).unwrap_or_else(|| panic!("{out}"));
    let file = std::path::PathBuf::from(shown.trim());
    let lines = std::fs::read_to_string(&file).unwrap();
    assert_eq!(lines.lines().count(), 2, "{lines}");
    assert!(!lines.contains("tok-E2E"), "la clave no debe quedar en el registro");
    let first: Value = serde_json::from_str(lines.lines().next().unwrap()).unwrap();
    assert_eq!((first["request_id"].as_i64(), first["model"].as_str()), (Some(1), Some("gpt-x")));
    assert!(first["request"]["tools"].is_array() && first["response"]["choices"].is_array(), "{first}");
    // El directorio es temporal y de este test: se retira.
    let directory = file.parent().unwrap();
    assert!(directory.file_name().unwrap().to_string_lossy().starts_with("asn-eval-"));
    std::fs::remove_dir_all(directory).unwrap();
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// `asn index …` con el MCP real sobre una copia de `spec-native/` en un directorio temporal.
#[tokio::test]
async fn the_project_index_is_built_checked_and_searched_through_the_real_mcp() {
    let Some((root, python, script)) = paths() else { return };
    let repo = tempfile::tempdir().unwrap();
    copy_dir(&root.join("spec-native"), &repo.path().join("spec-native"));
    let home = tempfile::tempdir().unwrap();
    let logs = tempfile::tempdir().unwrap();
    let ctx = Context {
        env: Env::with_home(home.path()),
        runner: Arc::new(SystemRunner),
        cwd: repo.path().to_path_buf(),
        failures: Arc::new(FailureLog::new(vec![logs.path().to_path_buf()])),
        history: Some(Arc::new(NullHistory)),
    };
    let (repo_s, python_s, script_s) =
        (repo.path().to_str().unwrap(), python.to_str().unwrap(), script.to_str().unwrap());
    let run_index = |args: Vec<&'static str>| {
        let (ctx, repo_s, python_s, script_s) = (&ctx, repo_s, python_s, script_s);
        async move {
            let mut argv = vec!["asn", "index"];
            argv.extend(args);
            argv.extend(["--repo", repo_s, "--mcp-python", python_s, "--mcp-script", script_s]);
            let mut term = ScriptedTerminal::new(&[]);
            let code = run(Cli::try_parse_from(argv).unwrap(), ctx, &mut term, &mut NoPrompts).await;
            (code, term.text())
        }
    };

    let (code, out) = run_index(vec!["build"]).await;
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("Índice del proyecto reconstruido en .specnative/agent/index.sqlite3"), "{out}");
    assert!(out.contains("specs: ") && out.contains("tasks: ") && out.contains("chunks: "), "{out}");
    assert!(!out.contains("Aviso:"), "un MCP actual exporta tareas y decisiones: {out}");

    let (code, out) = run_index(vec!["status"]).await;
    assert_eq!((code, out.contains("al día")), (0, true), "{out}");

    let (code, out) = run_index(vec!["search", "sqlite-vec"]).await;
    assert_eq!(code, 0, "{out}");
    assert!(out.starts_with("1. spec-native/"), "{out}");

    // Editar un documento declarado deja el índice desactualizado.
    let decision = std::fs::read_dir(repo.path().join("spec-native/decisions"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| {
            p.extension().is_some_and(|x| x == "md") && p.file_name().unwrap().to_string_lossy().starts_with("DEC-")
        })
        .unwrap();
    let mut text = std::fs::read_to_string(&decision).unwrap();
    text.push_str("\nuna nota nueva\n");
    std::fs::write(&decision, text).unwrap();
    let (code, out) = run_index(vec!["status"]).await;
    assert_eq!((code, out.contains("desactualizado")), (1, true), "{out}");
    let (code, _) = run_index(vec!["build"]).await;
    assert_eq!(code, 0);
    let (code, out) = run_index(vec!["status"]).await;
    assert_eq!((code, out.contains("al día")), (0, true), "{out}");
}

/// Una conversación completa con el MCP real y el historial SQLite real, en un repositorio temporal.
#[tokio::test]
async fn a_conversation_is_saved_in_the_sqlite_history_with_its_model_calls() {
    use asn::history_store::HistoryStore;

    let Some((root, python, script)) = paths() else { return };
    let repo = tempfile::tempdir().unwrap();
    copy_dir(&root.join("spec-native"), &repo.path().join("spec-native"));
    // El preflight del framework exige estos dos archivos además de spec-native/.
    std::fs::copy(root.join("AGENTS.md"), repo.path().join("AGENTS.md")).unwrap();
    std::fs::create_dir_all(repo.path().join(".specnative")).unwrap();
    std::fs::copy(root.join(".specnative/SCHEMA.md"), repo.path().join(".specnative/SCHEMA.md")).unwrap();
    let home = tempfile::tempdir().unwrap();
    let logs = tempfile::tempdir().unwrap();
    let (base, _log) = serve(vec![(200, text_reply("SpecNative guarda el contexto en el repositorio."))]).await;
    let ctx = Context {
        env: Env::with_home(home.path())
            .set("SPECNATIVE_AGENT_MODEL", "gpt-x")
            .set("SPECNATIVE_AGENT_API_BASE", &base)
            .set("OPENAI_API_KEY", "tok-E2E-SECRET-123456")
            .set("TMPDIR", logs.path().to_str().unwrap()),
        runner: Arc::new(SystemRunner),
        cwd: repo.path().to_path_buf(),
        failures: Arc::new(FailureLog::new(vec![logs.path().to_path_buf()])),
        history: None,
    };
    let argv = [
        "asn",
        "--repo",
        repo.path().to_str().unwrap(),
        "--mcp-python",
        python.to_str().unwrap(),
        "--mcp-script",
        script.to_str().unwrap(),
        "--secrets-backend",
        "none",
        "--initiative",
        "demo-memoria",
    ];
    let mut term = ScriptedTerminal::new(&["¿Qué es SpecNative?", "/quit"]);
    let code = run(Cli::try_parse_from(argv).unwrap(), &ctx, &mut term, &mut NoPrompts).await;
    assert_eq!(code, 0, "{}", term.text());

    let store = HistoryStore::open(&repo.path().join(".specnative/agent/memory.sqlite3")).unwrap();
    let records = store.list_records(10).unwrap();
    assert_eq!(records.turns.len(), 1);
    assert_eq!(records.turns[0]["user_message"], "¿Qué es SpecNative?");
    assert_eq!(records.turns[0]["assistant_message"], "SpecNative guarda el contexto en el repositorio.");
    assert_eq!(records.turns[0]["initiative"], "demo-memoria");
    assert_eq!(records.calls.len(), 1, "una petición al modelo");
    let call = &records.calls[0];
    assert_eq!(
        (call["model"].as_str(), call["request_type"].as_str(), call["success"].as_i64()),
        (Some("gpt-x"), Some("chat"), Some(1))
    );
    assert_eq!((call["input_tokens"].as_i64(), call["output_tokens"].as_i64()), (Some(1), Some(1)));
    let endpoint = call["endpoint"].as_str().unwrap();
    assert!(endpoint.starts_with("http://127.0.0.1:") && !endpoint.contains("tok-E2E"), "{endpoint}");
}

/// `asn` valida siempre el repositorio; `specnative-agent` (el nombre anterior) sólo con `--preflight`.
#[tokio::test]
async fn the_preflight_is_optional_only_for_the_legacy_entry_point() {
    let Some((root, python, script)) = paths() else { return };
    let (base, _log) = serve(vec![]).await;
    let run_in_bare_repo = |optional: bool, flag: Option<&'static str>| {
        let (python, script, base, root) = (python.clone(), script.clone(), base.clone(), root.clone());
        async move {
            let repo = tempfile::tempdir().unwrap(); // sin AGENTS.md ni spec-native/: el preflight falla
            let home = tempfile::tempdir().unwrap();
            let logs = tempfile::tempdir().unwrap();
            let ctx = Context {
                env: Env::with_home(home.path())
                    .set("SPECNATIVE_AGENT_MODEL", "gpt-x")
                    .set("SPECNATIVE_AGENT_API_BASE", &base)
                    .set("OPENAI_API_KEY", "tok-E2E-SECRET-123456")
                    .set("TMPDIR", logs.path().to_str().unwrap()),
                runner: Arc::new(SystemRunner),
                cwd: root,
                failures: Arc::new(FailureLog::new(vec![logs.path().to_path_buf()])),
                history: Some(Arc::new(NullHistory)),
            };
            let mut argv = vec![
                "asn",
                "--repo",
                repo.path().to_str().unwrap(),
                "--mcp-python",
                python.to_str().unwrap(),
                "--mcp-script",
                script.to_str().unwrap(),
                "--secrets-backend",
                "none",
                "--initiative",
                "demo",
            ];
            argv.extend(flag);
            let mut cli = Cli::try_parse_from(argv).unwrap();
            cli.optional_preflight = optional;
            let mut term = ScriptedTerminal::new(&["/quit"]);
            run(cli, &ctx, &mut term, &mut NoPrompts).await;
            term.text()
        }
    };
    let asn = run_in_bare_repo(false, None).await;
    assert!(asn.contains("Preflight SpecNative falló"), "asn valida siempre: {asn}");
    let legacy = run_in_bare_repo(true, None).await;
    assert!(!legacy.contains("Preflight SpecNative falló"), "specnative-agent no valida por defecto: {legacy}");
    let legacy_with_flag = run_in_bare_repo(true, Some("--preflight")).await;
    assert!(legacy_with_flag.contains("Preflight SpecNative falló"), "{legacy_with_flag}");
    let asn_with_flag = run_in_bare_repo(false, Some("--preflight")).await;
    assert!(asn_with_flag.contains("Preflight SpecNative falló"), "--preflight se acepta en asn: {asn_with_flag}");
}
