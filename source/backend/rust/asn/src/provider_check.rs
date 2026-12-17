//! Diagnóstico del proveedor (`asn --test`, `asn models`): una petición mínima compatible con OpenAI.
//!
//! A diferencia del piloto, no se ejecuta `curl`: se usa el mismo cliente HTTP de Rig, así que el
//! token nunca pasa por argv ni por listados de procesos y no hay dependencia externa.

use std::time::Duration;

use rig_reqwest::reqwest::{self, Url};
use serde_json::{Value, json};

use crate::model::ModelProfile;
use crate::secrets::ResolvedCredentials;

const DEFAULT_BASE: &str = "https://api.openai.com/v1";
const PROBE_TOOL_NAME: &str = "asn_tool_call_probe";
const PROBE_VALUE: &str = "ASN tool calling funciona";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const TOTAL_TIMEOUT: Duration = Duration::from_secs(30);
const PROBE_MAX_TOKENS: u64 = 1024;

/// Error seguro de mostrar: nunca contiene el token.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct ProviderCheckError(String);

fn fail<T>(message: impl Into<String>) -> Result<T, ProviderCheckError> {
    Err(ProviderCheckError(message.into()))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderTestResult {
    pub model: String,
    pub response: String,
    pub status_code: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderModelList {
    pub model: String,
    pub model_ids: Vec<String>,
    pub status_code: u16,
    pub endpoint: String,
}

impl ProviderModelList {
    pub fn configured_model_available(&self) -> bool {
        self.model_ids.contains(&self.model)
    }
}

/// La petición de diagnóstico ya preparada, con un resumen que oculta el token.
#[derive(Debug, Clone)]
pub struct ProviderRequest {
    pub url: Url,
    pub body: String,
    pub summary: String,
}

/// Una URL HTTP o HTTPS con anfitrión, o `None`.
pub fn parse_url(value: &str) -> Option<Url> {
    Url::parse(value.trim()).ok().filter(|url| matches!(url.scheme(), "http" | "https") && url.host_str().is_some())
}

pub(crate) fn parse_base(api_base: Option<&str>) -> Result<Url, ProviderCheckError> {
    let base = api_base.map(str::trim).filter(|b| !b.is_empty()).unwrap_or(DEFAULT_BASE);
    parse_url(base).ok_or_else(|| ProviderCheckError("La URL base debe ser una dirección HTTP o HTTPS válida.".into()))
}

pub(crate) fn with_path(mut url: Url, path: String) -> Url {
    url.set_path(&path);
    url
}

pub fn chat_completions_url(api_base: Option<&str>) -> Result<Url, ProviderCheckError> {
    let url = parse_base(api_base)?;
    let mut path = url.path().trim_end_matches('/').to_owned();
    if !path.ends_with("/chat/completions") {
        path.push_str("/chat/completions");
    }
    Ok(with_path(url, path))
}

/// `<base>/embeddings`; `DEFAULT_BASE` si no se indica ninguna.
pub fn embeddings_url(api_base: Option<&str>) -> Result<Url, ProviderCheckError> {
    let url = parse_base(api_base)?;
    let mut path = url.path().trim_end_matches('/').to_owned();
    if !path.ends_with("/embeddings") {
        path.push_str("/embeddings");
    }
    Ok(with_path(url, path))
}

pub fn models_url(api_base: Option<&str>) -> Result<Url, ProviderCheckError> {
    let url = parse_base(api_base)?;
    let mut path = url.path().trim_end_matches('/').to_owned();
    if let Some(stripped) = path.strip_suffix("/chat/completions") {
        path = stripped.to_owned();
    }
    if !path.ends_with("/models") {
        path.push_str("/models");
    }
    Ok(with_path(url, path))
}

/// Oculta credenciales de la URL, los valores de la consulta y el fragmento.
pub fn display_url(url: &Url) -> String {
    let mut shown = url.clone();
    let _ = shown.set_username("");
    let _ = shown.set_password(None);
    shown.set_fragment(None);
    let keys: Vec<String> = url.query_pairs().map(|(key, _)| key.into_owned()).collect();
    if keys.is_empty() {
        shown.set_query(None);
    } else {
        shown.query_pairs_mut().clear().extend_pairs(keys.iter().map(|key| (key.as_str(), "[OCULTO]")));
    }
    shown.to_string()
}

pub fn mask_token(token: &str) -> String {
    let chars: Vec<char> = token.chars().collect();
    if chars.len() <= 8 {
        return "[OCULTO]".into();
    }
    let head: String = chars[..4].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{head}…{tail}")
}

pub(crate) fn redact(value: &str, token: &str) -> String {
    if token.is_empty() { value.to_owned() } else { value.replace(token, "[REDACTADO]") }
}

fn require_token(credentials: &ResolvedCredentials, command: &str) -> Result<String, ProviderCheckError> {
    let Some(token) = credentials.api_key.as_deref().filter(|t| !t.trim().is_empty()) else {
        return fail(format!("Falta el token de API; configura credenciales antes de ejecutar `{command}`."));
    };
    if token.contains(['\r', '\n']) {
        return fail("El token contiene caracteres de salto de línea y no se puede validar.");
    }
    Ok(token.to_owned())
}

pub fn prepare_request(
    credentials: &ResolvedCredentials,
    reasoning_effort: Option<&str>,
    enable_thinking: Option<bool>,
) -> Result<ProviderRequest, ProviderCheckError> {
    let url = chat_completions_url(credentials.api_base.as_deref())?;
    let mut payload = json!({
        "model": credentials.model,
        "messages": [{
            "role": "user",
            "content": format!(
                "Llama a {PROBE_TOOL_NAME} con ok igual a `{PROBE_VALUE}`. Devuelve exclusivamente la llamada a la herramienta."
            ),
        }],
        "tools": [{
            "type": "function",
            "function": {
                "name": PROBE_TOOL_NAME,
                "description": "Valida que el proveedor puede emitir llamadas a herramientas.",
                "parameters": {
                    "type": "object",
                    "properties": {"ok": {"type": "string"}},
                    "required": ["ok"],
                    "additionalProperties": false,
                },
            },
        }],
        "tool_choice": "required",
        "max_completion_tokens": PROBE_MAX_TOKENS,
    });
    // Los mismos parámetros del proveedor que usa el agente, para que el diagnóstico los valide.
    let profile = ModelProfile::new(
        credentials.model.clone(),
        credentials.api_base.clone(),
        reasoning_effort.map(str::to_owned),
        None,
    )
    .with_enable_thinking(enable_thinking);
    if let (Some(Value::Object(extra)), Some(object)) = (profile.additional_params(), payload.as_object_mut()) {
        object.extend(extra);
    }
    let body = serde_json::to_string_pretty(&payload).map_err(|e| ProviderCheckError(e.to_string()))?;
    let summary = [
        "Petición de diagnóstico:".to_owned(),
        format!("POST {}", display_url(&url)),
        format!("Modelo: {}", credentials.model),
        format!("Authorization: Bearer {}", mask_token(credentials.api_key.as_deref().unwrap_or_default())),
        "Content-Type: application/json".to_owned(),
        "Cuerpo:".to_owned(),
        body.clone(),
    ]
    .join("\n");
    Ok(ProviderRequest { url, body, summary })
}

pub(crate) fn client() -> Result<reqwest::Client, ProviderCheckError> {
    reqwest::Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(TOTAL_TIMEOUT)
        // Como curl sin `-L`: una redirección nunca debe llevar el token a otro anfitrión.
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| ProviderCheckError(format!("No se pudo preparar el cliente HTTP: {e}")))
}

/// Estado y cuerpo; los errores de transporte se limpian de cualquier rastro del token.
pub(crate) async fn send(
    request: reqwest::RequestBuilder,
    token: &str,
    context: &str,
) -> Result<(u16, String), ProviderCheckError> {
    let response = request
        .send()
        .await
        .map_err(|e| ProviderCheckError(format!("{context}: {}", redact(&e.without_url().to_string(), token))))?;
    let status = response.status().as_u16();
    let text = response
        .text()
        .await
        .map_err(|e| ProviderCheckError(format!("{context}: {}", redact(&e.without_url().to_string(), token))))?;
    Ok((status, text))
}

pub(crate) fn http_error(status: u16, body: &str, token: &str) -> ProviderCheckError {
    let payload: Option<Value> = serde_json::from_str(body).ok();
    let message = match payload.as_ref().and_then(|p| p.get("error")) {
        Some(Value::Object(error)) => error.get("message").and_then(Value::as_str).unwrap_or_default().to_owned(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.as_str().map_or_else(|| other.to_string(), str::to_owned),
    };
    let message = redact(&message, token);
    let message: String = message.trim().chars().take(400).collect();
    let suffix = if message.is_empty() { String::new() } else { format!(": {message}") };
    ProviderCheckError(format!("El proveedor respondió HTTP {status}{suffix}"))
}

/// Envía una petición de herramienta mínima y valida la llamada devuelta.
pub async fn check_provider(
    credentials: &ResolvedCredentials,
    reasoning_effort: Option<&str>,
    enable_thinking: Option<bool>,
    on_request: Option<&dyn Fn(&str)>,
) -> Result<ProviderTestResult, ProviderCheckError> {
    let token = require_token(credentials, "asn --test")?;
    if credentials.model.trim().is_empty() {
        return fail("Falta el nombre del modelo; configura credenciales antes de ejecutar `asn --test`.");
    }
    let request = prepare_request(credentials, reasoning_effort, enable_thinking)?;
    if let Some(show) = on_request {
        show(&request.summary);
    }
    let builder = client()?
        .post(request.url.clone())
        .bearer_auth(&token)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(request.body.clone());
    let (status, text) = send(builder, &token, "Falló la conexión con el proveedor").await?;
    if !(200..300).contains(&status) {
        return Err(http_error(status, &text, &token));
    }
    let payload: Option<Value> = serde_json::from_str(&text).ok();
    let Some(choice) = payload.as_ref().and_then(|p| p.pointer("/choices/0")) else {
        return fail(format!(
            "El proveedor respondió HTTP {status}, pero el cuerpo no tiene el formato Chat Completions esperado."
        ));
    };
    let message = choice.get("message");
    let calls = message.and_then(|m| m.get("tool_calls")).and_then(Value::as_array);
    let Some([call]) = calls.map(Vec::as_slice) else {
        let mut details = Vec::new();
        if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
            details.push(format!("finish_reason={}", redact(reason, &token)));
        }
        if let Some(fields) = message.and_then(Value::as_object) {
            let mut names: Vec<_> = fields.keys().cloned().collect();
            names.sort();
            details.push(format!("campos del mensaje={}", names.join(", ")));
        }
        let suffix = if details.is_empty() { String::new() } else { format!(" ({})", details.join("; ")) };
        return fail(format!(
            "El proveedor respondió HTTP {status}, pero no emitió exactamente una llamada a herramienta{suffix}."
        ));
    };
    let function = call.get("function");
    let arguments = function.and_then(|f| f.get("arguments")).and_then(|a| match a {
        Value::String(raw) => serde_json::from_str::<Value>(raw).ok(),
        other => Some(other.clone()),
    });
    let Some(arguments) = arguments.filter(Value::is_object) else {
        return fail(format!(
            "El proveedor respondió HTTP {status}, pero la llamada de diagnóstico tiene argumentos inválidos."
        ));
    };
    let name = function.and_then(|f| f.get("name")).and_then(Value::as_str);
    if name != Some(PROBE_TOOL_NAME) || arguments.get("ok").and_then(Value::as_str) != Some(PROBE_VALUE) {
        return fail(format!(
            "El proveedor respondió HTTP {status}, pero la llamada de diagnóstico no coincide con la herramienta esperada."
        ));
    }
    Ok(ProviderTestResult {
        model: credentials.model.clone(),
        response: format!("tool call `{PROBE_TOOL_NAME}` validada"),
        status_code: status,
    })
}

/// Consulta `GET /models` del proveedor.
pub async fn list_provider_models(credentials: &ResolvedCredentials) -> Result<ProviderModelList, ProviderCheckError> {
    let token = require_token(credentials, "asn models")?;
    if credentials.model.trim().is_empty() {
        return fail("Falta el nombre del modelo configurado; revisa `asn --auth`.");
    }
    let url = models_url(credentials.api_base.as_deref())?;
    let builder =
        client()?.get(url.clone()).bearer_auth(&token).header(reqwest::header::CONTENT_TYPE, "application/json");
    let (status, text) = send(builder, &token, "Falló la consulta del catálogo").await?;
    if !(200..300).contains(&status) {
        return Err(http_error(status, &text, &token));
    }
    let payload: Option<Value> = serde_json::from_str(&text).ok();
    let Some(data) = payload.as_ref().and_then(|p| p.get("data")).and_then(Value::as_array) else {
        return fail(format!(
            "El proveedor respondió HTTP {status}, pero el catálogo no contiene una lista `data` válida."
        ));
    };
    let model_ids: Vec<String> = data
        .iter()
        .filter_map(|item| item.get("id").and_then(Value::as_str))
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(|id| redact(id, &token))
        .collect();
    if model_ids.len() != data.len() {
        return fail("El catálogo contiene elementos sin un identificador de modelo válido.");
    }
    Ok(ProviderModelList {
        model: credentials.model.clone(),
        model_ids,
        status_code: status,
        endpoint: display_url(&url),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(value: Option<&str>) -> String {
        chat_completions_url(value).unwrap().to_string()
    }

    #[test]
    fn urls_are_completed_without_duplicating_suffixes() {
        assert_eq!(url(None), "https://api.openai.com/v1/chat/completions");
        assert_eq!(url(Some("https://x.example/v1/")), "https://x.example/v1/chat/completions");
        assert_eq!(url(Some("https://x.example/v1/chat/completions")), "https://x.example/v1/chat/completions");
        assert_eq!(
            models_url(Some("https://x.example/v1/chat/completions")).unwrap().as_str(),
            "https://x.example/v1/models"
        );
        assert_eq!(models_url(Some("https://x.example/v1/models")).unwrap().as_str(), "https://x.example/v1/models");
        assert!(chat_completions_url(Some("ftp://x.example")).is_err());
        assert!(chat_completions_url(Some("no es url")).is_err());
    }

    #[test]
    fn display_url_hides_credentials_query_values_and_fragment() {
        let url = Url::parse("https://user:pw@x.example:8443/v1/models?api-key=SECRET&a=b#frag").unwrap();
        let shown = display_url(&url);
        assert!(!shown.contains("SECRET") && !shown.contains("pw") && !shown.contains("frag"), "{shown}");
        assert!(shown.contains("api-key=%5BOCULTO%5D"), "{shown}");
        assert!(shown.starts_with("https://x.example:8443/v1/models"), "{shown}");
    }

    #[test]
    fn tokens_are_masked_and_redacted() {
        assert_eq!(mask_token("short"), "[OCULTO]");
        assert_eq!(mask_token("gsk_1234567890abcd"), "gsk_…abcd");
        assert_eq!(redact("bad gsk_secret here", "gsk_secret"), "bad [REDACTADO] here");
    }

    #[test]
    fn the_request_summary_never_contains_the_token() {
        let credentials = ResolvedCredentials {
            model: "openai/gpt-oss-120b".into(),
            api_base: Some("https://api.groq.com/openai/v1".into()),
            api_key: Some("gsk_super-secret-token".into()),
        };
        let request = prepare_request(&credentials, Some("low"), None).unwrap();
        assert!(!request.summary.contains("gsk_super-secret-token"));
        assert!(request.summary.contains("gsk_…oken"));
        let body: Value = serde_json::from_str(&request.body).unwrap();
        assert_eq!(body["service_tier"], "auto");
        assert_eq!(body["include_reasoning"], false);
        assert_eq!(body["reasoning_effort"], "low");
        assert_eq!(body["tool_choice"], "required");
        assert_eq!(body["max_completion_tokens"], 1024);
        assert!(body.get("chat_template_kwargs").is_none(), "sin configurar no se envía nada");
    }

    #[test]
    fn enable_thinking_travels_in_the_diagnostic_body() {
        let credentials = ResolvedCredentials {
            model: "qwen".into(),
            api_base: Some("http://127.0.0.1:8080/v1".into()),
            api_key: Some("local".into()),
        };
        let request = prepare_request(&credentials, None, Some(false)).unwrap();
        let body: Value = serde_json::from_str(&request.body).unwrap();
        assert_eq!(body["chat_template_kwargs"], serde_json::json!({"enable_thinking": false}));
    }
}
