//! Registro de evaluación de las peticiones al modelo (`model_eval.py` del piloto).
//!
//! Un JSONL privado y temporal (directorio 0700, archivo 0600) con la petición exacta que viaja al
//! proveedor, su respuesta o error y el tiempo, para entender después qué pasó con un modelo. Se
//! engancha en el transporte HTTP de Rig, no en el agente: así queda lo que de verdad se envió.
//!
//! Las cabeceras (la API key viaja en `Authorization`) nunca se escriben, y como última defensa
//! cualquier aparición literal de la clave en una línea se oculta antes de guardarla.

use std::fs::{DirBuilder, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use rig_core::http_client::{
    self, Bytes, DynHttpClient, HttpClientExt, LazyBody, MultipartForm, Request, Response, StreamingResponse,
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::embeddings::safe_endpoint;

const REDACTED: &str = "[REDACTADO]";
pub const FILE_NAME: &str = "model-calls.jsonl";

pub struct EvalLog {
    path: PathBuf,
    requests: AtomicU64,
    write: Mutex<()>,
    secret: Option<String>,
    model: String,
    endpoint: Option<String>,
}

/// Cómo terminó una petición.
enum Reply<'a> {
    Body(&'a [u8]),
    Failed(&'a http_client::Error),
}

impl EvalLog {
    /// Crea `<parent>/asn-eval-XXXXXXXX/model-calls.jsonl`; falla si el directorio ya existe.
    pub fn create_in(
        parent: &Path,
        model: &str,
        api_base: Option<&str>,
        secret: Option<&str>,
    ) -> std::io::Result<Arc<Self>> {
        let directory = parent.join(format!("asn-eval-{}", &Uuid::new_v4().simple().to_string()[..8]));
        DirBuilder::new().mode(0o700).create(&directory)?;
        let path = directory.join(FILE_NAME);
        OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path)?;
        Ok(Arc::new(Self {
            path,
            requests: AtomicU64::new(0),
            write: Mutex::new(()),
            secret: secret.filter(|value| !value.is_empty()).map(str::to_owned),
            model: model.to_owned(),
            endpoint: api_base.and_then(safe_endpoint),
        }))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Peticiones iniciadas hasta ahora.
    pub fn request_count(&self) -> u64 {
        self.requests.load(Ordering::Relaxed)
    }

    fn started(&self) -> u64 {
        self.requests.fetch_add(1, Ordering::Relaxed) + 1
    }

    fn record(&self, request_id: u64, request: &[u8], reply: &Reply<'_>, elapsed_ms: f64) {
        let request_json = parse(request);
        let mut event = json!({
            "timestamp": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Micros, false),
            "request_id": request_id,
            "model": self.model,
            "endpoint": self.endpoint,
            "reasoning_effort": request_json.get("reasoning_effort").cloned().unwrap_or(Value::Null),
            "elapsed_ms": (elapsed_ms.max(0.0) * 1000.0).round() / 1000.0,
            "request": request_json,
        });
        match reply {
            Reply::Body(body) => event["response"] = parse(body),
            Reply::Failed(error) => {
                event["response"] = error.non_success_body().map_or(Value::Null, |body| parse(body.as_bytes()));
                event["error"] = json!({
                    "type": error_type(error),
                    "message": error.to_string(),
                    "status_code": error.non_success_status().map(|status| status.as_u16()),
                    "body": error.non_success_body().map_or(Value::Null, |body| parse(body.as_bytes())),
                });
            }
        }
        let mut line = event.to_string();
        if let Some(secret) = &self.secret {
            line = line.replace(secret.as_str(), REDACTED);
        }
        line.push('\n');
        let _guard = self.write.lock().unwrap_or_else(PoisonError::into_inner);
        // El registro es una ayuda: si no se puede escribir, la conversación sigue.
        if let Ok(mut file) = OpenOptions::new().append(true).open(&self.path) {
            let _ = file.write_all(line.as_bytes());
        }
    }
}

fn parse(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).unwrap_or_else(|_| Value::String(String::from_utf8_lossy(bytes).into_owned()))
}

fn error_type(error: &http_client::Error) -> &'static str {
    match error {
        http_client::Error::InvalidStatusCodeWithDetails { .. } => "ProviderResponseError",
        http_client::Error::Protocol(_) => "ProtocolError",
        http_client::Error::StreamEnded => "StreamEnded",
        http_client::Error::InvalidContentType(_) => "InvalidContentType",
        http_client::Error::Transient(_) | http_client::Error::Permanent(_) => "TransportError",
        _ => "HttpError",
    }
}

/// Cliente HTTP que anota cada petición unaria en un [`EvalLog`] y la reenvía al transporte real.
#[derive(Clone)]
pub struct EvalHttp {
    inner: DynHttpClient,
    log: Arc<EvalLog>,
}

impl EvalHttp {
    pub fn new(inner: DynHttpClient, log: Arc<EvalLog>) -> Self {
        Self { inner, log }
    }
}

impl HttpClientExt for EvalHttp {
    fn send(
        &self,
        req: Request<Bytes>,
    ) -> impl Future<Output = http_client::Result<Response<LazyBody>>> + Send + 'static {
        let log = self.log.clone();
        let sent = req.body().clone();
        let id = log.started();
        let started = Instant::now();
        let call = self.inner.send(req);
        async move {
            let elapsed = || started.elapsed().as_secs_f64() * 1000.0;
            match call.await {
                Ok(response) => {
                    let (parts, lazy) = response.into_parts();
                    match lazy.await {
                        Ok(bytes) => {
                            log.record(id, &sent, &Reply::Body(&bytes), elapsed());
                            let ready: LazyBody = Box::pin(async move { Ok(bytes) });
                            Ok(Response::from_parts(parts, ready))
                        }
                        Err(error) => {
                            log.record(id, &sent, &Reply::Failed(&error), elapsed());
                            Err(error)
                        }
                    }
                }
                Err(error) => {
                    log.record(id, &sent, &Reply::Failed(&error), elapsed());
                    Err(error)
                }
            }
        }
    }

    fn send_multipart(
        &self,
        req: Request<MultipartForm>,
    ) -> impl Future<Output = http_client::Result<Response<LazyBody>>> + Send + 'static {
        self.inner.send_multipart(req)
    }

    fn send_streaming(
        &self,
        req: Request<Bytes>,
    ) -> impl Future<Output = http_client::Result<StreamingResponse>> + Send {
        self.inner.send_streaming(req)
    }
}
