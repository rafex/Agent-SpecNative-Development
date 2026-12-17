//! El diagnóstico del proveedor y el cliente de Rig contra un servidor HTTP falso local.
//! Comprueba lo que viaja por el cable: ruta, cabeceras, cuerpo y que el token no se filtre.

#![allow(clippy::unwrap_used, clippy::expect_used)] // en pruebas, un fallo es el mensaje

use std::sync::{Arc, Mutex};

mod support;

use asn::agent::SpecNativeAgent;
use asn::config::{LoadOptions, load_config};
use asn::env::Env;
use asn::model::{build_from_credentials, build_traced};
use asn::provider_check::{check_provider, list_provider_models};
use asn::secrets::ResolvedCredentials;
use serde_json::{Value, json};
use support::serve;

const TOKEN: &str = "tok-SECRET-1234567890";

fn credentials(base: &str) -> ResolvedCredentials {
    ResolvedCredentials { model: "gpt-x".into(), api_base: Some(base.into()), api_key: Some(TOKEN.into()) }
}

fn tool_reply(name: &str, arguments: &str) -> String {
    json!({"choices": [{"finish_reason": "tool_calls", "message": {"role": "assistant", "content": null,
        "tool_calls": [{"id": "c1", "type": "function", "function": {"name": name, "arguments": arguments}}]}}]})
    .to_string()
}

#[tokio::test]
async fn the_probe_sends_the_token_in_a_header_and_validates_the_tool_call() {
    let ok = tool_reply("asn_tool_call_probe", r#"{"ok":"ASN tool calling funciona"}"#);
    let (base, log) = serve(vec![(200, ok)]).await;
    let shown = Mutex::new(String::new());
    let on_request = |summary: &str| *shown.lock().unwrap() = summary.to_owned();

    let result = check_provider(&credentials(&base), Some("low"), None, Some(&on_request)).await.unwrap();

    assert_eq!(result.status_code, 200);
    assert_eq!(result.response, "tool call `asn_tool_call_probe` validada");
    let sent = log.lock().unwrap()[0].clone();
    assert_eq!(sent.request_line, "POST /v1/chat/completions HTTP/1.1");
    assert!(sent.headers.contains(&format!("authorization: bearer {}", TOKEN.to_lowercase())));
    let body: Value = serde_json::from_str(&sent.body).unwrap();
    assert_eq!(body["model"], "gpt-x");
    assert_eq!(body["tool_choice"], "required");
    assert_eq!(body["reasoning_effort"], "low");
    assert!(!shown.lock().unwrap().contains(TOKEN), "el resumen no debe incluir el token");
}

#[tokio::test]
async fn http_errors_are_reported_without_leaking_the_token() {
    let body = json!({"error": {"message": format!("bad key {TOKEN}")}}).to_string();
    let (base, _) = serve(vec![(401, body)]).await;
    let error = check_provider(&credentials(&base), None, None, None).await.unwrap_err().to_string();
    assert!(error.starts_with("El proveedor respondió HTTP 401: bad key "), "{error}");
    assert!(!error.contains(TOKEN) && error.contains("[REDACTADO]"), "{error}");
}

#[tokio::test]
async fn a_reply_without_the_expected_tool_call_explains_what_it_carried() {
    let reply =
        json!({"choices": [{"finish_reason": "length", "message": {"role": "assistant", "content": ""}}]}).to_string();
    let (base, _) = serve(vec![(200, reply)]).await;
    let error = check_provider(&credentials(&base), None, None, None).await.unwrap_err().to_string();
    assert!(error.contains("no emitió exactamente una llamada a herramienta"), "{error}");
    assert!(error.contains("finish_reason=length") && error.contains("campos del mensaje=content, role"), "{error}");
}

#[tokio::test]
async fn a_probe_with_the_wrong_arguments_is_rejected() {
    let (base, _) = serve(vec![(200, tool_reply("asn_tool_call_probe", r#"{"ok":"otra cosa"}"#))]).await;
    let error = check_provider(&credentials(&base), None, None, None).await.unwrap_err().to_string();
    assert!(error.contains("no coincide con la herramienta esperada"), "{error}");
}

#[tokio::test]
async fn redirects_are_not_followed_so_the_token_stays_with_the_configured_host() {
    let (base, log) = serve(vec![(302, "{}".into())]).await;
    let error = check_provider(&credentials(&base), None, None, None).await.unwrap_err().to_string();
    assert!(error.contains("HTTP 302"), "{error}");
    assert_eq!(log.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn missing_credentials_fail_before_any_request() {
    let mut empty = credentials("http://127.0.0.1:9/v1");
    empty.api_key = Some("  ".into());
    assert!(check_provider(&empty, None, None, None).await.unwrap_err().to_string().contains("Falta el token"));
    let mut newline = credentials("http://127.0.0.1:9/v1");
    newline.api_key = Some("a\nb".into());
    assert!(list_provider_models(&newline).await.unwrap_err().to_string().contains("salto de línea"));
}

#[tokio::test]
async fn the_model_catalog_reports_whether_the_configured_model_is_available() {
    let catalog = json!({"data": [{"id": "gpt-x"}, {"id": "otro"}]}).to_string();
    let (base, log) = serve(vec![(200, catalog)]).await;
    let list = list_provider_models(&credentials(&format!("{base}/chat/completions"))).await.unwrap();

    assert_eq!(list.model_ids, ["gpt-x", "otro"]);
    assert!(list.configured_model_available());
    assert!(list.endpoint.ends_with("/v1/models"));
    assert_eq!(log.lock().unwrap()[0].request_line, "GET /v1/models HTTP/1.1");

    let (base, _) = serve(vec![(200, json!({"data": [{"name": "sin id"}]}).to_string())]).await;
    assert!(list_provider_models(&credentials(&base)).await.unwrap_err().to_string().contains("sin un identificador"));
}

/// El cliente OpenAI de Rig, construido por `build_from_credentials`, habla con el servidor falso.
#[tokio::test]
async fn the_rig_client_sends_the_agent_request_over_http() {
    let reply = json!({
        "id": "x", "object": "chat.completion", "created": 0, "model": "gpt-x",
        "choices": [{"index": 0, "finish_reason": "stop", "message": {"role": "assistant", "content": "¿Qué problema resuelve?"}}],
        "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2}
    })
    .to_string();
    let (base, log) = serve(vec![(200, reply)]).await;
    let home = tempfile::tempdir().unwrap();
    let env = Env::with_home(home.path()).set("SPECNATIVE_AGENT_REASONING_EFFORT", "low");
    let config = load_config(home.path(), &LoadOptions::default(), &env).unwrap();

    let built = build_from_credentials(&config, &credentials(&base)).unwrap();
    let agent = SpecNativeAgent::new(built.model, built.profile, Vec::new(), "demo", "una pregunta", 4);
    let turn = agent.run_turn("Quiero un portal", "ctx", &[]).await.unwrap();

    assert_eq!(turn.answer, "¿Qué problema resuelve?");
    let sent = log.lock().unwrap()[0].clone();
    assert!(sent.request_line.starts_with("POST /v1/chat/completions"), "{}", sent.request_line);
    assert!(sent.headers.contains(&format!("authorization: bearer {}", TOKEN.to_lowercase())));
    let body: Value = serde_json::from_str(&sent.body).unwrap();
    assert_eq!(body["model"], "gpt-x");
    assert_eq!(body["reasoning_effort"], "low");
    assert!(body["messages"].to_string().contains("Quiero un portal"), "{body}");
}

fn limited(wait: &str) -> (u16, String) {
    (429, json!({"error": {"message": format!("Rate limit reached for model `gpt-x`. Please try again in {wait}."), "type": "rate_limit_exceeded", "code": "rate_limit_exceeded"}}).to_string())
}

fn ok_reply(text: &str) -> (u16, String) {
    (
        200,
        json!({
            "id": "x", "object": "chat.completion", "created": 0, "model": "gpt-x",
            "choices": [{"index": 0, "finish_reason": "stop", "message": {"role": "assistant", "content": text}}],
            "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2}
        })
        .to_string(),
    )
}

fn rate_limit_agent(base: &str, notices: &Arc<Mutex<Vec<String>>>) -> SpecNativeAgent {
    let home = tempfile::tempdir().unwrap();
    let config = load_config(home.path(), &LoadOptions::default(), &Env::with_home(home.path())).unwrap();
    let built = build_from_credentials(&config, &credentials(base)).unwrap();
    let sink = notices.clone();
    SpecNativeAgent::new(built.model, built.profile, Vec::new(), "demo", "una pregunta", 4)
        .with_notices(Arc::new(move |text: &str| sink.lock().unwrap().push(text.to_owned())))
        .with_backoff_scale(1000)
}

#[tokio::test]
async fn a_rate_limit_is_retried_after_the_wait_the_provider_asks_for() {
    let (base, log) = serve(vec![limited("1s"), ok_reply("listo")]).await;
    let notices = Arc::new(Mutex::new(Vec::new()));
    let turn = rate_limit_agent(&base, &notices).run_turn("hola", "ctx", &[]).await.unwrap();
    assert_eq!(turn.answer, "listo");
    assert_eq!(log.lock().unwrap().len(), 2, "una petición rechazada y una atendida");
    let told = notices.lock().unwrap().clone();
    assert_eq!(told, vec!["El proveedor limitó la velocidad; reintento en 2 s (intento 2 de 3).".to_string()]);
}

#[tokio::test]
async fn three_rate_limits_in_a_row_reach_the_user_without_leaking_the_token() {
    let (base, log) = serve(vec![limited("1s"), limited("1s"), limited("1s")]).await;
    let notices = Arc::new(Mutex::new(Vec::new()));
    let error = rate_limit_agent(&base, &notices).run_turn("hola", "ctx", &[]).await.unwrap_err().to_string();
    assert_eq!(log.lock().unwrap().len(), 3);
    assert_eq!(notices.lock().unwrap().len(), 2, "se avisa antes de cada reintento, no del último fallo");
    assert!(error.contains("429") && error.contains("Rate limit reached"), "{error}");
    assert!(!error.contains(TOKEN), "{error}");
}

#[tokio::test]
async fn a_wait_longer_than_the_cap_is_reported_instead_of_slept() {
    let (base, log) = serve(vec![limited("6m0s")]).await;
    let notices = Arc::new(Mutex::new(Vec::new()));
    let error = rate_limit_agent(&base, &notices).run_turn("hola", "ctx", &[]).await.unwrap_err().to_string();
    assert_eq!(log.lock().unwrap().len(), 1, "no se reintenta");
    assert!(notices.lock().unwrap().is_empty());
    assert!(error.contains("6 min 1 s") && error.contains("/retry"), "{error}");
}

#[tokio::test]
async fn an_unauthorized_reply_is_never_retried() {
    let (base, log) = serve(vec![(401, json!({"error": {"message": "bad key"}}).to_string())]).await;
    let notices = Arc::new(Mutex::new(Vec::new()));
    assert!(rate_limit_agent(&base, &notices).run_turn("hola", "ctx", &[]).await.is_err());
    assert_eq!(log.lock().unwrap().len(), 1);
}

fn traced_agent(base: &str, dir: &std::path::Path) -> (SpecNativeAgent, std::path::PathBuf) {
    let home = tempfile::tempdir().unwrap();
    let config = load_config(home.path(), &LoadOptions::default(), &Env::with_home(home.path())).unwrap();
    let built = build_traced(&config, &credentials(base), Some(dir)).unwrap();
    let path = built.eval.as_ref().expect("el registro se crea").path().to_path_buf();
    let agent = SpecNativeAgent::new(built.model, built.profile, Vec::new(), "demo", "una pregunta", 4)
        .with_notices(Arc::new(|_: &str| {}))
        .with_backoff_scale(1000);
    (agent, path)
}

fn events(path: &std::path::Path) -> Vec<Value> {
    std::fs::read_to_string(path).unwrap().lines().map(|line| serde_json::from_str(line).unwrap()).collect()
}

#[tokio::test]
async fn every_request_is_logged_privately_without_credentials() {
    use std::os::unix::fs::PermissionsExt;
    let (base, _) = serve(vec![ok_reply("hola")]).await;
    let dir = tempfile::tempdir().unwrap();
    let (agent, path) = traced_agent(&base, dir.path());
    agent.run_turn("Quiero un portal", "ctx", &[]).await.unwrap();

    let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!((mode(&path), mode(path.parent().unwrap())), (0o600, 0o700));
    let raw = std::fs::read_to_string(&path).unwrap();
    assert!(!raw.contains(TOKEN) && !raw.to_lowercase().contains("authorization"), "{raw}");
    let logged = events(&path);
    assert_eq!(logged.len(), 1);
    let event = &logged[0];
    assert_eq!((event["request_id"].as_i64(), event["model"].as_str()), (Some(1), Some("gpt-x")));
    assert!(event["endpoint"].as_str().unwrap().starts_with("http://127.0.0.1:"), "{event}");
    assert!(event["request"]["messages"].to_string().contains("Quiero un portal"), "{event}");
    assert_eq!(event["response"]["choices"][0]["message"]["content"], "hola");
    assert!(event["elapsed_ms"].as_f64().unwrap() >= 0.0 && event.get("error").is_none());
}

#[tokio::test]
async fn a_failed_request_logs_status_and_body_and_hides_an_echoed_key() {
    let echoed = json!({"error": {"message": format!("bad key {TOKEN}"), "type": "invalid_request_error"}}).to_string();
    let (base, _) = serve(vec![(401, echoed)]).await;
    let dir = tempfile::tempdir().unwrap();
    let (agent, path) = traced_agent(&base, dir.path());
    assert!(agent.run_turn("hola", "ctx", &[]).await.is_err());

    let raw = std::fs::read_to_string(&path).unwrap();
    assert!(!raw.contains(TOKEN), "la clave que el servidor repite se oculta: {raw}");
    let event = &events(&path)[0];
    assert_eq!(event["error"]["status_code"], 401);
    assert_eq!(event["error"]["type"], "ProviderResponseError");
    assert!(event["error"]["body"].to_string().contains("[REDACTADO]"), "{event}");
}

#[tokio::test]
async fn each_retried_request_gets_its_own_entry() {
    let (base, _) = serve(vec![limited("1s"), ok_reply("listo")]).await;
    let dir = tempfile::tempdir().unwrap();
    let (agent, path) = traced_agent(&base, dir.path());
    agent.run_turn("hola", "ctx", &[]).await.unwrap();
    let logged = events(&path);
    assert_eq!(logged.len(), 2);
    assert_eq!((logged[0]["request_id"].as_i64(), logged[1]["request_id"].as_i64()), (Some(1), Some(2)));
    assert_eq!(logged[0]["error"]["status_code"], 429);
    assert!(logged[1].get("error").is_none());
}

#[test]
fn without_a_directory_the_model_is_built_without_a_log() {
    let home = tempfile::tempdir().unwrap();
    let config = load_config(home.path(), &LoadOptions::default(), &Env::with_home(home.path())).unwrap();
    assert!(build_from_credentials(&config, &credentials("http://127.0.0.1:1/v1")).unwrap().eval.is_none());
    let missing = home.path().join("no-existe");
    let built = build_traced(&config, &credentials("http://127.0.0.1:1/v1"), Some(&missing)).unwrap();
    assert!(built.eval.is_none(), "si no se puede crear el registro, el modelo funciona igual");
}

fn broken_tool_call() -> (u16, String) {
    (400, json!({"error": {"message": "Failed to parse tool call arguments as JSON", "type": "invalid_request_error",
        "code": "tool_use_failed", "failed_generation": "{\"name\": \"propose_change\", \"arguments\": {\"content\": \"# SPEC"}}).to_string())
}

#[tokio::test]
async fn a_tool_call_groq_could_not_parse_is_retried_without_waiting() {
    let (base, log) = serve(vec![broken_tool_call(), ok_reply("listo")]).await;
    let notices = Arc::new(Mutex::new(Vec::new()));
    let turn = rate_limit_agent(&base, &notices).run_turn("hola", "ctx", &[]).await.unwrap();
    assert_eq!(turn.answer, "listo");
    assert_eq!(log.lock().unwrap().len(), 2);
    let told = notices.lock().unwrap().clone();
    assert_eq!(
        told,
        vec![
            "El proveedor no pudo interpretar la llamada de herramienta del modelo; reintento (intento 2 de 3)."
                .to_string()
        ]
    );
}

#[tokio::test]
async fn a_tool_call_that_keeps_failing_reaches_the_user_after_three_attempts() {
    let (base, log) = serve(vec![broken_tool_call(), broken_tool_call(), broken_tool_call()]).await;
    let notices = Arc::new(Mutex::new(Vec::new()));
    let error = rate_limit_agent(&base, &notices).run_turn("hola", "ctx", &[]).await.unwrap_err().to_string();
    assert_eq!(log.lock().unwrap().len(), 3);
    assert!(error.contains("tool_use_failed"), "{error}");
}
