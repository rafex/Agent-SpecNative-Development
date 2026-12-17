//! Las sesiones abiertas del servidor MCP del agente (`SessionManager` de `session.py`).
//!
//! `start` valida credenciales, repositorio e iniciativa y abre una sesión con su propia conexión al
//! MCP del framework. Los resultados se devuelven como JSON con el contrato del piloto: un estado
//! (`ready`, `credentials_missing`, `credentials_error`, `initiative_required`, `preflight_failed`,
//! `error`…) y un texto. Los fallos que el piloto "levantaba" se devuelven como `Err`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Value, json};

use crate::agent::AgentError;
use crate::config::{Config, effective_reasoning_effort};
use crate::env::Env;
use crate::failure_log::{Failure, FailureLog};
use crate::history::History;
use crate::history_setup;
use crate::mcp::{Connector, SpecNativeMcp};
use crate::model::{BuiltModel, ModelError, build_traced};
use crate::ports::McpPort;
use crate::process::CommandRunner;
use crate::secrets::{ResolvedCredentials, credential_setup_message, missing_credential_names, resolve_credentials};
use crate::session::{AgentSession, SessionError, SessionResponse, validation_passed, value_text};

/// Construye el modelo de una sesión; las pruebas inyectan uno simulado.
pub type ModelFactory = dyn Fn(&Config, &ResolvedCredentials) -> Result<BuiltModel, ModelError> + Send + Sync;
/// Crea el conector del MCP del framework para una configuración.
pub type ConnectorFactory<C> = dyn Fn(&Config) -> C + Send + Sync;

/// Lo que hace falta para anotar un fallo de una sesión sin acceder al modelo.
#[derive(Clone)]
struct Meta {
    model: String,
    endpoint: Option<String>,
    api_key: Option<String>,
    effort: Option<String>,
}

struct Entry<C: Connector> {
    session: Arc<AgentSession<C>>,
    meta: Meta,
}

pub struct SessionManager<C: Connector> {
    config: Config,
    env: Env,
    runner: Arc<dyn CommandRunner>,
    failures: Arc<FailureLog>,
    connector: Arc<ConnectorFactory<C>>,
    models: Arc<ModelFactory>,
    history: Option<Arc<dyn History>>,
    sessions: Mutex<HashMap<String, Entry<C>>>,
}

fn failure_text(error: &SessionError) -> String {
    error.to_string()
}

fn attempts_of(error: &SessionError) -> usize {
    match error {
        SessionError::Agent(AgentError::EmptyOutput(empty)) => empty.attempts,
        _ => 1,
    }
}

fn error_status(session_id: &str, text: String) -> Value {
    json!({"status": "error", "session_id": session_id, "text": text})
}

impl<C: Connector> SessionManager<C> {
    pub fn new(
        config: Config,
        env: Env,
        runner: Arc<dyn CommandRunner>,
        failures: Arc<FailureLog>,
        connector: Arc<ConnectorFactory<C>>,
    ) -> Self {
        let eval_dir: PathBuf =
            env.get("TMPDIR").filter(|v| !v.is_empty()).map_or_else(std::env::temp_dir, PathBuf::from);
        let models: Arc<ModelFactory> =
            Arc::new(move |config, credentials| build_traced(config, credentials, Some(&eval_dir)));
        Self { config, env, runner, failures, connector, models, history: None, sessions: Mutex::new(HashMap::new()) }
    }

    /// Un modelo distinto del real (sólo para pruebas).
    #[must_use]
    pub fn with_models(mut self, models: Arc<ModelFactory>) -> Self {
        self.models = models;
        self
    }

    /// Un historial fijo en lugar del SQLite del proyecto (sólo para pruebas).
    #[must_use]
    pub fn with_history(mut self, history: Arc<dyn History>) -> Self {
        self.history = Some(history);
        self
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    fn sessions(&self) -> std::sync::MutexGuard<'_, HashMap<String, Entry<C>>> {
        self.sessions.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn record(
        &self,
        operation: &str,
        error: &(dyn std::error::Error + 'static),
        meta: &Meta,
        attempts: usize,
        detail: bool,
    ) {
        let mut failure = Failure::new(operation, error)
            .model(&meta.model)
            .endpoint(meta.endpoint.as_deref())
            .api_key(meta.api_key.as_deref())
            .reasoning_effort(meta.effort.as_deref())
            .attempts(attempts);
        if detail {
            failure.detail = Some(format!("{error:?}"));
        }
        self.failures.record(&failure);
    }

    fn meta_for(&self, config: &Config, credentials: Option<&ResolvedCredentials>) -> Meta {
        let model =
            credentials.map(|c| c.model.clone()).filter(|m| !m.is_empty()).unwrap_or_else(|| config.model.clone());
        Meta {
            effort: effective_reasoning_effort(config, Some(&model)),
            endpoint: credentials.and_then(|c| c.api_base.clone()).or_else(|| config.api_base.clone()),
            api_key: credentials.and_then(|c| c.api_key.clone()),
            model,
        }
    }

    /// Abre una sesión. Nunca devuelve `Err`: cada fallo es un estado del contrato.
    pub async fn start(&self, initiative: Option<&str>, question_mode: Option<&str>) -> Value {
        let mut config = self.config.clone();
        if let Some(mode) = question_mode.filter(|mode| !mode.is_empty()) {
            config.question_mode = mode.to_owned();
        }
        let credentials = match resolve_credentials(&config, &self.env, self.runner.as_ref()) {
            Ok(credentials) => credentials,
            Err(error) => {
                self.record("agent_mcp_credentials", &error, &self.meta_for(&config, None), 1, false);
                return json!({
                    "status": "credentials_error",
                    "text": format!(
                        "No se pudieron resolver las credenciales ASN: {error}. Revisa el backend o ejecuta `asn --auth`."
                    ),
                });
            }
        };
        let missing = missing_credential_names(&config, &credentials);
        if !missing.is_empty() {
            let text = credential_setup_message(&missing, &config.api_key_env);
            let error = std::io::Error::other(text.clone());
            self.record("agent_mcp_start", &error, &self.meta_for(&config, Some(&credentials)), 1, false);
            return json!({"status": "credentials_missing", "text": text});
        }
        let meta = self.meta_for(&config, Some(&credentials));
        match self.create(&config, &credentials, initiative).await {
            Ok(session) => {
                let mut response = match session.status() {
                    Ok(response) => response,
                    Err(error) => return json!({"status": "error", "text": failure_text(&error)}),
                };
                response.status = crate::session::Status::Ready;
                response.text = "Sesión ASN iniciada.".to_owned();
                response.pending = None;
                response.model = Some(session.model_id().to_owned());
                response.eval_log = session.eval_log_path().map(|path| path.display().to_string());
                let value = to_value(&response);
                self.sessions().insert(session.session_id().to_owned(), Entry { session, meta });
                value
            }
            Err(StartFailure::Initiative(specs)) => {
                let error = std::io::Error::other("Debes indicar una iniciativa antes de iniciar la sesión.");
                self.record("agent_mcp_start", &error, &meta, 1, false);
                json!({"status": "initiative_required", "initiatives": specs, "text": error.to_string()})
            }
            Err(StartFailure::Preflight(text)) => {
                self.record("agent_mcp_preflight", &std::io::Error::other(text.clone()), &meta, 1, false);
                json!({"status": "preflight_failed", "text": text})
            }
            Err(StartFailure::Other(error)) => {
                self.record("agent_mcp_start", &*error, &meta, 1, true);
                json!({"status": "error", "text": error.to_string()})
            }
        }
    }

    async fn create(
        &self,
        config: &Config,
        credentials: &ResolvedCredentials,
        initiative: Option<&str>,
    ) -> Result<Arc<AgentSession<C>>, StartFailure> {
        let mcp = Arc::new(
            SpecNativeMcp::connect((self.connector)(config)).await.map_err(|e| StartFailure::Other(e.into()))?,
        );
        let built = self.open(config, credentials, initiative, &mcp).await;
        if built.is_err() {
            mcp.close().await;
        }
        built
    }

    async fn open(
        &self,
        config: &Config,
        credentials: &ResolvedCredentials,
        initiative: Option<&str>,
        mcp: &Arc<SpecNativeMcp<C>>,
    ) -> Result<Arc<AgentSession<C>>, StartFailure> {
        let call = |name: &'static str| async move { mcp.call(name, crate::mcp::no_arguments()).await };
        let validation = value_text(&call("validate").await.map_err(|e| StartFailure::Other(e.into()))?);
        if !validation_passed(&validation) {
            return Err(StartFailure::Preflight(validation));
        }
        let Some(initiative) = initiative.map(str::trim).filter(|name| !name.is_empty()) else {
            let specs = value_text(&call("list_specs").await.map_err(|e| StartFailure::Other(e.into()))?);
            return Err(StartFailure::Initiative(specs));
        };
        let model = (self.models)(config, credentials).map_err(|e| StartFailure::Other(e.into()))?;
        let (history, _notice) = history_setup::history_for(&self.env, config, credentials, self.history.as_ref());
        AgentSession::from_mcp(config.clone(), initiative, mcp.clone(), model, history, None, true)
            .await
            .map(Arc::new)
            .map_err(|e| StartFailure::Other(e.into()))
    }

    fn entry(&self, session_id: &str) -> Result<(Arc<AgentSession<C>>, Meta), SessionError> {
        self.sessions()
            .get(session_id)
            .map(|entry| (entry.session.clone(), entry.meta.clone()))
            .ok_or_else(|| SessionError::Session("Sesión inexistente.".to_owned()))
    }

    /// Qué hacer con un fallo de una operación de sesión: un `status: error` del contrato o, si el
    /// piloto lo habría levantado, un `Err` que el servidor devuelve como error de herramienta.
    fn outcome(
        &self,
        operation: &str,
        session_id: &str,
        meta: Option<&Meta>,
        error: SessionError,
        recoverable: bool,
    ) -> Result<Value, String> {
        let fallback;
        let meta = match meta {
            Some(meta) => meta,
            None => {
                fallback = self.meta_for(&self.config, None);
                &fallback
            }
        };
        let plain = matches!(error, SessionError::Session(_));
        self.record(operation, &error, meta, attempts_of(&error), !plain);
        if plain || recoverable {
            Ok(error_status(session_id, failure_text(&error)))
        } else {
            Err(failure_text(&error))
        }
    }

    pub async fn message(&self, session_id: &str, message: &str) -> Result<Value, String> {
        let (session, meta) = match self.entry(session_id) {
            Ok(found) => found,
            Err(error) => return self.outcome("agent_mcp_message", session_id, None, error, false),
        };
        match session.message(message).await {
            Ok(response) => Ok(to_value(&response)),
            Err(error) => self.outcome("agent_mcp_message", session_id, Some(&meta), error, false),
        }
    }

    pub fn status(&self, session_id: &str) -> Result<Value, String> {
        let (session, meta) = match self.entry(session_id) {
            Ok(found) => found,
            Err(error) => return self.outcome("agent_mcp_status", session_id, None, error, false),
        };
        match session.status() {
            Ok(response) => Ok(to_value(&response)),
            Err(error) => self.outcome("agent_mcp_status", session_id, Some(&meta), error, false),
        }
    }

    pub async fn approve(&self, session_id: &str, token: &str, confirm_deletions: bool) -> Result<Value, String> {
        let (session, meta) = match self.entry(session_id) {
            Ok(found) => found,
            Err(error) => return self.outcome("agent_mcp_approve", session_id, None, error, true),
        };
        match session.approve_with(token, confirm_deletions).await {
            Ok(response) => Ok(to_value(&response)),
            // Una escritura fallida (MCP, disco) deja la propuesta pendiente y se informa como estado.
            Err(error) => self.outcome("agent_mcp_approve", session_id, Some(&meta), error, true),
        }
    }

    pub fn reject(&self, session_id: &str, token: &str) -> Result<Value, String> {
        let (session, meta) = match self.entry(session_id) {
            Ok(found) => found,
            Err(error) => return self.outcome("agent_mcp_reject", session_id, None, error, false),
        };
        match session.reject(token) {
            Ok(response) => Ok(to_value(&response)),
            Err(error) => self.outcome("agent_mcp_reject", session_id, Some(&meta), error, false),
        }
    }

    pub async fn close(&self, session_id: &str) -> Result<Value, String> {
        let (session, _meta) = match self.entry(session_id) {
            Ok(found) => found,
            Err(error) => return self.outcome("agent_mcp_close", session_id, None, error, false),
        };
        session.close().await;
        self.sessions().remove(session_id);
        Ok(json!({"status": "closed", "session_id": session_id}))
    }

    /// Cierra todas las sesiones abiertas (al terminar el servidor).
    pub async fn close_all(&self) {
        let sessions: Vec<_> = self.sessions().drain().map(|(_, entry)| entry.session).collect();
        for session in sessions {
            session.close().await;
        }
    }

    /// Sesiones abiertas ahora mismo.
    pub fn open_sessions(&self) -> usize {
        self.sessions().len()
    }
}

enum StartFailure {
    Initiative(String),
    Preflight(String),
    Other(Box<dyn std::error::Error + Send + Sync>),
}

fn to_value(response: &SessionResponse) -> Value {
    serde_json::to_value(response).unwrap_or_else(|error| json!({"status": "error", "text": error.to_string()}))
}
