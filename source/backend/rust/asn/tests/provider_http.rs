//! El diagnóstico del proveedor y el cliente de Rig contra un servidor HTTP falso local.
//! Comprueba lo que viaja por el cable: ruta, cabeceras, cuerpo y que el token no se filtre.

use std::sync::{Arc, Mutex};

use asn::agent::SpecNativeAgent;
use asn::config::{LoadOptions, load_config};
use asn::env::Env;
use asn::model::build_from_credentials;
use asn::provider_check::{check_provider, list_provider_models};
use asn::secrets::ResolvedCredentials;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const TOKEN: &str = "tok-SECRET-1234567890";

#[derive(Debug, Clone)]
struct Captured {
    request_line: String,
    headers: String,
    body: String,
}

/// Servidor que atiende una respuesta fija por petición y registra lo recibido.
async fn serve(responses: Vec<(u16, String)>) -> (String, Arc<Mutex<Vec<Captured>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    let log = Arc::new(Mutex::new(Vec::new()));
    let seen = log.clone();
    tokio::spawn(async move {
        for (status, body) in responses {
            let Ok((mut socket, _)) = listener.accept().await else { return };
            let mut buffer = Vec::new();
            let mut chunk = [0u8; 4096];
            let (head, body_start) = loop {
                let n = socket.read(&mut chunk).await.unwrap_or(0);
                if n == 0 {
                    break (String::new(), 0);
                }
                buffer.extend_from_slice(&chunk[..n]);
                if let Some(end) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
                    break (String::from_utf8_lossy(&buffer[..end]).into_owned(), end + 4);
                }
            };
            let length = head
                .lines()
                .find_map(|line| line.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse().unwrap_or(0)))
                .unwrap_or(0usize);
            while buffer.len() < body_start + length {
                let n = socket.read(&mut chunk).await.unwrap_or(0);
                if n == 0 {
                    break;
                }
                buffer.extend_from_slice(&chunk[..n]);
            }
            let request_line = head.lines().next().unwrap_or_default().to_owned();
            let headers = head.lines().skip(1).collect::<Vec<_>>().join("\n").to_lowercase();
            let body_text = String::from_utf8_lossy(&buffer[body_start.min(buffer.len())..]).into_owned();
            seen.lock().unwrap().push(Captured { request_line, headers, body: body_text });
            let reply = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = socket.write_all(reply.as_bytes()).await;
            let _ = socket.shutdown().await;
        }
    });
    (base, log)
}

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

    let result = check_provider(&credentials(&base), Some("low"), Some(&on_request)).await.unwrap();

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
    let error = check_provider(&credentials(&base), None, None).await.unwrap_err().to_string();
    assert!(error.starts_with("El proveedor respondió HTTP 401: bad key "), "{error}");
    assert!(!error.contains(TOKEN) && error.contains("[REDACTADO]"), "{error}");
}

#[tokio::test]
async fn a_reply_without_the_expected_tool_call_explains_what_it_carried() {
    let reply = json!({"choices": [{"finish_reason": "length", "message": {"role": "assistant", "content": ""}}]}).to_string();
    let (base, _) = serve(vec![(200, reply)]).await;
    let error = check_provider(&credentials(&base), None, None).await.unwrap_err().to_string();
    assert!(error.contains("no emitió exactamente una llamada a herramienta"), "{error}");
    assert!(error.contains("finish_reason=length") && error.contains("campos del mensaje=content, role"), "{error}");
}

#[tokio::test]
async fn a_probe_with_the_wrong_arguments_is_rejected() {
    let (base, _) = serve(vec![(200, tool_reply("asn_tool_call_probe", r#"{"ok":"otra cosa"}"#))]).await;
    let error = check_provider(&credentials(&base), None, None).await.unwrap_err().to_string();
    assert!(error.contains("no coincide con la herramienta esperada"), "{error}");
}

#[tokio::test]
async fn redirects_are_not_followed_so_the_token_stays_with_the_configured_host() {
    let (base, log) = serve(vec![(302, "{}".into())]).await;
    let error = check_provider(&credentials(&base), None, None).await.unwrap_err().to_string();
    assert!(error.contains("HTTP 302"), "{error}");
    assert_eq!(log.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn missing_credentials_fail_before_any_request() {
    let mut empty = credentials("http://127.0.0.1:9/v1");
    empty.api_key = Some("  ".into());
    assert!(check_provider(&empty, None, None).await.unwrap_err().to_string().contains("Falta el token"));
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
