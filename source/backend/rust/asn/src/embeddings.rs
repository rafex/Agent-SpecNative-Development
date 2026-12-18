//! Embeddings: el puerto [`Embedder`], su cliente HTTP compatible con OpenAI y la validación
//! `asn --test-embeddings`. Port de `EmbeddingClient` (history.py) y de `embedding_check.py`.
//!
//! El endpoint de embeddings es independiente del de chat: puede tener otra URL, otro modelo y otra
//! credencial. El token sólo viaja en la cabecera `Authorization`.

use std::time::{Duration, Instant};

use rig_reqwest::reqwest;
use serde_json::{Value, json};

use crate::history_store::{CallRecord, HistoryStore};
use crate::provider_check::{client, embeddings_url, parse_url, redact, send};

const CHECK_TEXT: &str = "ASN embedding connectivity check";
/// Un lote de reindexación puede tardar más que una prueba de conectividad.
const EMBED_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EmbedError {
    #[error("HTTP {0}")]
    Http(u16),
    #[error("{0}")]
    Transport(String),
    #[error("{0}")]
    Invalid(String),
}

impl EmbedError {
    /// Clase del error, equivalente al `type(error).__name__` que el piloto guarda en el historial.
    pub fn kind(&self) -> &'static str {
        match self {
            EmbedError::Http(_) => "HttpError",
            EmbedError::Transport(_) => "TransportError",
            EmbedError::Invalid(_) => "InvalidResponse",
        }
    }
}

/// Un proveedor de vectores. Es síncrono porque lo usan el hilo de reindexación y `History::recall`.
pub trait Embedder: Send + Sync {
    fn model(&self) -> &str;
    fn base_url(&self) -> Option<&str>;
    fn embed(&self, text: &str) -> Result<Vec<f32>, EmbedError>;
}

/// Resultado de pedir un embedding: el vector y los tokens de entrada que informó el proveedor.
#[derive(Debug, Clone, PartialEq)]
pub struct Embedded {
    pub vector: Vec<f32>,
    pub input_tokens: Option<i64>,
}

fn parse_embedding(status: u16, body: &str) -> Result<Embedded, EmbedError> {
    if !(200..300).contains(&status) {
        return Err(EmbedError::Http(status));
    }
    let payload: Value = serde_json::from_str(body).map_err(|_| EmbedError::Invalid("el cuerpo no es JSON".into()))?;
    let numbers = payload
        .pointer("/data/0/embedding")
        .and_then(Value::as_array)
        .ok_or_else(|| EmbedError::Invalid("El endpoint respondió sin un vector de embedding.".into()))?;
    let vector: Vec<f32> = numbers.iter().filter_map(|n| n.as_f64()).map(|n| n as f32).collect();
    if vector.is_empty() || vector.len() != numbers.len() {
        return Err(EmbedError::Invalid("El endpoint respondió sin un vector de embedding.".into()));
    }
    Ok(Embedded { vector, input_tokens: payload.pointer("/usage/prompt_tokens").and_then(Value::as_i64) })
}

/// Pide un embedding. El token va sólo en la cabecera y se retira de cualquier mensaje de error.
async fn request_embedding(
    api_key: &str,
    model: &str,
    base_url: Option<&str>,
    input: &str,
    timeout: Duration,
) -> Result<Embedded, EmbedError> {
    let url = embeddings_url(base_url).map_err(|error| EmbedError::Invalid(error.to_string()))?;
    let http = client().map_err(|error| EmbedError::Transport(error.to_string()))?;
    let request = http
        .post(url)
        .timeout(timeout)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(json!({"model": model, "input": input}).to_string());
    // Una clave vacía significa un endpoint sin credencial: no se envía `Authorization`.
    let request = if api_key.is_empty() { request } else { request.bearer_auth(api_key) };
    let (status, body) = send(request, api_key, "Falló la conexión con el endpoint de embeddings")
        .await
        .map_err(|error| EmbedError::Transport(redact(&error.to_string(), api_key)))?;
    parse_embedding(status, &body)
}

/// Cliente HTTP de embeddings. Si lleva un historial, cada petición queda registrada como
/// `request_type = 'embedding'` con su duración, su resultado y los tokens de entrada.
pub struct HttpEmbedder {
    api_key: String,
    model: String,
    base_url: Option<String>,
    history: Option<HistoryStore>,
}

impl std::fmt::Debug for HttpEmbedder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpEmbedder")
            .field("model", &self.model)
            .field("base_url", &self.base_url)
            .finish_non_exhaustive()
    }
}

impl HttpEmbedder {
    pub fn new(api_key: impl Into<String>, model: impl Into<String>, base_url: Option<String>) -> Self {
        Self { api_key: api_key.into(), model: model.into(), base_url, history: None }
    }

    pub fn with_call_history(mut self, history: HistoryStore) -> Self {
        self.history = Some(history);
        self
    }

    fn safe_endpoint(&self) -> Option<String> {
        safe_endpoint(self.base_url.as_deref()?)
    }
}

/// Extremo seguro de mostrar o guardar: esquema, anfitrión, puerto y ruta, sin credenciales ni consulta.
pub fn safe_endpoint(base_url: &str) -> Option<String> {
    let url = parse_url(base_url)?;
    let host = url.host_str()?;
    let host = if host.contains(':') && !host.starts_with('[') { format!("[{host}]") } else { host.to_string() };
    let port = url.port().map(|p| format!(":{p}")).unwrap_or_default();
    Some(format!("{}://{host}{port}{}", url.scheme(), url.path()))
}

/// Ejecuta un futuro desde código síncrono sin depender de que haya (o no) un runtime en este hilo.
fn block_on_thread<T: Send>(future: impl std::future::Future<Output = T> + Send) -> Result<T, EmbedError> {
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|error| EmbedError::Transport(format!("No se pudo preparar el runtime: {error}")))?;
                Ok(runtime.block_on(future))
            })
            .join()
            .unwrap_or_else(|_| Err(EmbedError::Transport("el hilo de embeddings terminó con un pánico".into())))
    })
}

impl Embedder for HttpEmbedder {
    fn model(&self) -> &str {
        &self.model
    }

    fn base_url(&self) -> Option<&str> {
        self.base_url.as_deref()
    }

    fn embed(&self, text: &str) -> Result<Vec<f32>, EmbedError> {
        let started = Instant::now();
        let outcome = block_on_thread(request_embedding(
            &self.api_key,
            &self.model,
            self.base_url.as_deref(),
            text,
            EMBED_TIMEOUT,
        ))
        .and_then(|result| result);
        if let Some(history) = &self.history {
            let record = CallRecord {
                model: self.model.clone(),
                endpoint: self.safe_endpoint(),
                elapsed_ms: started.elapsed().as_secs_f64() * 1000.0,
                success: outcome.is_ok(),
                error_type: outcome.as_ref().err().map(|error| error.kind().to_string()),
                request_type: "embedding".into(),
                input_tokens: outcome.as_ref().ok().and_then(|embedded| embedded.input_tokens),
                ..CallRecord::default()
            };
            // Un historial que falla no debe romper la búsqueda.
            let _ = history.record_call(&record);
        }
        outcome.map(|embedded| embedded.vector)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct EmbeddingTestError(pub String);

#[derive(Debug, Clone, PartialEq)]
pub struct EmbeddingTestResult {
    pub model: String,
    pub endpoint: String,
    pub dimension: usize,
    pub elapsed_ms: f64,
}

/// Valida endpoint, modelo y credencial con un embedding de prueba (`asn --test-embeddings`).
pub async fn check_embeddings(
    api_key: Option<&str>,
    model: Option<&str>,
    base_url: Option<&str>,
) -> Result<EmbeddingTestResult, EmbeddingTestError> {
    let fail = |message: &str| Err(EmbeddingTestError(message.to_string()));
    // `Some("")` es un endpoint declarado sin credencial (`embedding_no_api_key`).
    let Some(api_key) = api_key else {
        return fail(
            "Falta la credencial del endpoint de embeddings; si no la pide, usa --embedding-no-api-key o [agent].embedding_no_api_key = true.",
        );
    };
    let Some(model) = model.filter(|model| !model.is_empty()) else {
        return fail("Configura [agent].embedding_model antes de ejecutar `asn --test-embeddings`.");
    };
    let endpoint = base_url.map(|base| base.trim_end_matches('/')).filter(|base| !base.is_empty());
    let Some(shown) = parse_url(endpoint.unwrap_or("https://api.openai.com/v1")) else {
        return fail("La URL de embeddings debe ser una dirección HTTP o HTTPS válida.");
    };
    let safe = {
        let mut url = shown.clone();
        let _ = url.set_username("");
        let _ = url.set_password(None);
        url.set_query(None);
        url.set_fragment(None);
        url.to_string().trim_end_matches('/').to_string()
    };
    let started = Instant::now();
    match request_embedding(api_key, model, endpoint, CHECK_TEXT, Duration::from_secs(30)).await {
        Ok(embedded) => Ok(EmbeddingTestResult {
            model: model.to_string(),
            endpoint: safe,
            dimension: embedded.vector.len(),
            elapsed_ms: started.elapsed().as_secs_f64() * 1000.0,
        }),
        Err(EmbedError::Invalid(message)) if message.starts_with("El endpoint respondió sin") => {
            Err(EmbeddingTestError(message))
        }
        Err(error) => {
            let status = if let EmbedError::Http(code) = &error { format!(" HTTP {code}") } else { String::new() };
            Err(EmbeddingTestError(format!(
                "Falló la validación del endpoint de embeddings:{status} {}.",
                error.kind()
            )))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_valid_response_gives_the_vector_and_the_input_tokens() {
        let body = r#"{"data":[{"embedding":[0.5,-1.0,2.0]}],"usage":{"prompt_tokens":7}}"#;
        let embedded = parse_embedding(200, body).unwrap();
        assert_eq!(embedded, Embedded { vector: vec![0.5, -1.0, 2.0], input_tokens: Some(7) });
    }

    #[test]
    fn bad_responses_are_classified_and_never_echo_the_body() {
        assert_eq!(parse_embedding(401, r#"{"error":"token sk-secret"}"#), Err(EmbedError::Http(401)));
        for body in
            ["no es json", r#"{"data":[]}"#, r#"{"data":[{"embedding":[]}]}"#, r#"{"data":[{"embedding":["a"]}]}"#]
        {
            assert!(matches!(parse_embedding(200, body), Err(EmbedError::Invalid(_))), "{body}");
        }
        assert_eq!(EmbedError::Http(500).kind(), "HttpError");
    }

    #[test]
    fn the_safe_endpoint_drops_credentials_and_query() {
        let embedder = HttpEmbedder::new("k", "m", Some("https://usuario:clave@e.example:8443/v1?api-key=zzz".into()));
        assert_eq!(embedder.safe_endpoint().as_deref(), Some("https://e.example:8443/v1"));
        assert_eq!(HttpEmbedder::new("k", "m", None).safe_endpoint(), None);
    }

    #[tokio::test]
    async fn the_check_reports_missing_pieces_before_any_request() {
        let error = |r: Result<EmbeddingTestResult, EmbeddingTestError>| r.unwrap_err().to_string();
        assert!(error(check_embeddings(None, Some("m"), None).await).contains("Falta la credencial"));
        assert!(error(check_embeddings(Some("k"), None, None).await).contains("embedding_model"));
        assert!(error(check_embeddings(Some("k"), Some("m"), Some("ftp://x")).await).contains("HTTP o HTTPS"));
    }
}
