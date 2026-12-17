//! Sesión de conversación: contexto, turnos, aprobación por token y escritura mediante el MCP.
//!
//! Es la frontera con estado que usan la CLI y el servidor MCP del agente. Nada se escribe sin
//! `approve` con el token del turno que lo propuso.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::agent::{AgentError, SpecNativeAgent};
use crate::config::Config;
use crate::domain::{Document, Proposal, parse_template_command, spec_template_names};
use crate::history::History;
use crate::mcp::{Connector, SpecNativeMcp, no_arguments};
use crate::model::BuiltModel;
use crate::ports::{McpError, McpPort};

#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    /// Error recuperable, seguro de devolver por MCP.
    #[error("{0}")]
    Session(String),
    #[error("{0}")]
    Preflight(String),
    #[error(transparent)]
    Agent(#[from] AgentError),
    #[error(transparent)]
    Mcp(#[from] McpError),
}

fn refuse<T>(message: &str) -> Result<T, SessionError> {
    Err(SessionError::Session(message.to_owned()))
}

/// Estado de un resultado de sesión.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Ready,
    Question,
    ApprovalRequired,
    TemplateList,
    TemplateInvalid,
    Applied,
    Rejected,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Template,
    Proposals,
}

/// Resultado de una operación de sesión; los campos opcionales se omiten al serializar.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct SessionResponse {
    pub status: Status,
    pub session_id: String,
    pub initiative: String,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval_token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<Action>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proposals: Option<Vec<Proposal>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_warning: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub validation: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub health_check: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval_backend: Option<String>,
    /// Sólo en `status`: si hay una propuesta o plantilla pendiente.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending: Option<bool>,
    /// Sólo al iniciar la sesión: el modelo activo.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Sólo al iniciar la sesión: el registro de evaluación de las peticiones al modelo.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eval_log: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Pending {
    Template { token: String, name: String },
    Proposals { token: String, proposals: Vec<Proposal> },
}

impl Pending {
    fn token(&self) -> &str {
        match self {
            Pending::Template { token, .. } | Pending::Proposals { token, .. } => token,
        }
    }

    /// Herramientas MCP que la aprobación necesita.
    fn required(&self) -> BTreeSet<&'static str> {
        let mut tools: BTreeSet<&'static str> = ["validate", "health_check"].into();
        match self {
            Pending::Template { .. } => {
                tools.insert("apply_spec_template");
            }
            Pending::Proposals { proposals, .. } => {
                for proposal in proposals {
                    tools.insert(match proposal.document {
                        Document::Spec => "write_spec",
                        Document::Tasks => "write_tasks",
                    });
                }
            }
        }
        tools
    }
}

/// Herramientas que habría que aprobar para estas propuestas (para anunciar el backend).
pub fn required_tools_for(action: Action, proposals: &[Proposal]) -> BTreeSet<&'static str> {
    let pending = match action {
        Action::Template => Pending::Template { token: String::new(), name: String::new() },
        Action::Proposals => Pending::Proposals { token: String::new(), proposals: proposals.to_vec() },
    };
    pending.required()
}

fn new_token() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

/// Texto de un resultado MCP: las cadenas tal cual, lo demás como JSON.
pub fn value_text(value: &Value) -> String {
    value.as_str().map_or_else(|| value.to_string(), str::to_owned)
}

/// El slug de una iniciativa: un solo componente de ruta, sin separadores ni `..`.
fn valid_initiative(initiative: &str) -> bool {
    !initiative.is_empty() && initiative != "." && initiative != ".." && !initiative.contains(['/', '\\', '\0'])
}

pub struct AgentSession<C: Connector> {
    session_id: String,
    config: Config,
    initiative: String,
    mcp: Arc<SpecNativeMcp<C>>,
    agent: SpecNativeAgent,
    history: Arc<dyn History>,
    context: String,
    model_id: String,
    eval_log: Option<PathBuf>,
    owns_mcp: bool,
    pending: Mutex<Option<Pending>>,
    closed: AtomicBool,
}

impl<C: Connector> AgentSession<C> {
    /// Prepara una sesión sobre un MCP ya conectado y un modelo ya construido.
    pub async fn from_mcp(
        config: Config,
        initiative: &str,
        mcp: Arc<SpecNativeMcp<C>>,
        model: BuiltModel,
        history: Arc<dyn History>,
        session_id: Option<String>,
        owns_mcp: bool,
    ) -> Result<Self, SessionError> {
        let initiative = initiative.trim();
        if initiative.is_empty() {
            return refuse("Debes indicar una iniciativa.");
        }
        if !valid_initiative(initiative) {
            return refuse("La iniciativa debe ser un slug sin separadores de ruta.");
        }
        let spec_path: PathBuf = config.repo.join("spec-native/specs").join(initiative).join("SPEC.md");
        let has_spec = spec_path.exists();
        let context = if model.profile.is_gpt_oss() {
            let status = value_text(&mcp.call("status", no_arguments()).await?);
            if has_spec {
                let spec = value_text(&mcp.call("read_spec", json!({"initiative": initiative})).await?);
                format!(
                    "Repositorio SpecNative validado. Estado: {status}\nSpec vigente de {initiative}:\n{spec}\n\
Consulta los documentos canónicos y decisiones con herramientas MCP de lectura cuando sean pertinentes."
                )
            } else {
                format!(
                    "Repositorio SpecNative validado. Estado: {status}\nNo existe todavía SPEC.md para {initiative}. \
No inventes decisiones del producto; consulta PRODUCT, ROADMAP o decisiones con herramientas MCP de lectura \
si son necesarias."
                )
            }
        } else if has_spec {
            // El modelo ve los documentos completos: propone por sección usando sus títulos exactos y,
            // si reescribe uno entero, no debe hacerlo desde un resumen.
            value_text(&mcp.call("context_snapshot", json!({"initiative": initiative, "full": true})).await?)
        } else {
            value_text(&mcp.call("context_snapshot", json!({"initiative": ""})).await?)
        };
        let eval_log = model.eval.as_ref().map(|log| log.path().to_path_buf());
        let model_id = if model.profile.model.is_empty() { config.model.clone() } else { model.profile.model.clone() };
        let agent = SpecNativeAgent::new(
            model.model,
            model.profile,
            mcp.read_tools(),
            initiative,
            &config.question_mode,
            config.max_steps,
        )
        .with_call_history(history.clone())
        .with_documents(document_reader(&config.repo, initiative));
        Ok(Self {
            session_id: session_id.unwrap_or_else(|| Uuid::new_v4().simple().to_string()),
            config,
            initiative: initiative.to_owned(),
            mcp,
            agent,
            history,
            context,
            model_id,
            eval_log,
            owns_mcp,
            pending: Mutex::new(None),
            closed: AtomicBool::new(false),
        })
    }

    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    pub fn initiative(&self) -> &str {
        &self.initiative
    }

    pub fn model_id(&self) -> &str {
        &self.model_id
    }

    /// El JSONL privado con las peticiones al modelo de esta sesión, si se pudo crear.
    pub fn eval_log_path(&self) -> Option<&Path> {
        self.eval_log.as_deref()
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub fn mcp(&self) -> &Arc<SpecNativeMcp<C>> {
        &self.mcp
    }

    fn pending(&self) -> std::sync::MutexGuard<'_, Option<Pending>> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn ensure_open(&self) -> Result<(), SessionError> {
        if self.closed.load(Ordering::Relaxed) {
            return refuse("La sesión ya fue cerrada.");
        }
        Ok(())
    }

    fn response(&self, status: Status, text: impl Into<String>) -> SessionResponse {
        SessionResponse {
            status,
            session_id: self.session_id.clone(),
            initiative: self.initiative.clone(),
            text: text.into(),
            approval_token: None,
            action: None,
            template: None,
            proposals: None,
            memory_warning: None,
            validation: None,
            health_check: None,
            approval_backend: None,
            pending: None,
            model: None,
            eval_log: None,
        }
    }

    /// Registra el turno y adjunta el aviso de memoria degradada, si lo hay.
    fn complete_turn(&self, user_message: &str, mut response: SessionResponse) -> SessionResponse {
        self.history.record_turn(user_message, &response.text, &self.initiative, &self.session_id);
        response.memory_warning = self.history.vector_error().filter(|_| claim_memory_warning());
        response
    }

    /// Un mensaje del usuario: una orden `/template` o un turno del agente.
    pub async fn message(&self, message: &str) -> Result<SessionResponse, SessionError> {
        self.ensure_open()?;
        if self.pending().is_some() {
            return refuse("Existe una propuesta pendiente; debes aprobarla o rechazarla primero.");
        }
        let message = message.trim();
        if message.is_empty() {
            return refuse("El mensaje no puede estar vacío.");
        }
        if let Some(command) = parse_template_command(message) {
            return self.template_command(message, command.name).await;
        }
        let memories = self.history.recall(message, &self.initiative);
        let turn = self.agent.run_turn(message, &self.context, &memories).await?;
        if turn.proposals.is_empty() {
            let mut response = self.response(Status::Question, turn.answer);
            response.proposals = Some(Vec::new());
            return Ok(self.complete_turn(message, response));
        }
        let token = new_token();
        *self.pending() = Some(Pending::Proposals { token: token.clone(), proposals: turn.proposals.clone() });
        let mut response = self.response(Status::ApprovalRequired, turn.answer);
        response.approval_token = Some(token);
        response.action = Some(Action::Proposals);
        response.proposals = Some(turn.proposals);
        Ok(self.complete_turn(message, response))
    }

    async fn template_command(&self, message: &str, name: Option<String>) -> Result<SessionResponse, SessionError> {
        let listing = value_text(&self.mcp.call("list_templates", json!({"template_type": "spec"})).await?);
        let Some(name) = name else {
            return Ok(self.complete_turn(message, self.response(Status::TemplateList, listing)));
        };
        if !spec_template_names(&listing).contains(&name) {
            let text = format!("Plantilla inexistente: {name}\n\n{listing}");
            return Ok(self.complete_turn(message, self.response(Status::TemplateInvalid, text)));
        }
        let token = new_token();
        *self.pending() = Some(Pending::Template { token: token.clone(), name: name.clone() });
        let text =
            format!("Plantilla: {name}\nIniciativa: {}\nSe creará SPEC.md desde esta plantilla.", self.initiative);
        let mut response = self.response(Status::ApprovalRequired, text);
        response.approval_token = Some(token);
        response.action = Some(Action::Template);
        response.template = Some(name);
        Ok(self.complete_turn(message, response))
    }

    fn take_matching(&self, token: &str, consume: bool) -> Result<Pending, SessionError> {
        let mut slot = self.pending();
        match slot.as_ref() {
            Some(pending) if pending.token() == token => {
                if consume {
                    slot.take().map_or_else(|| refuse("Token de aprobación inválido o expirado."), Ok)
                } else {
                    Ok(pending.clone())
                }
            }
            _ => refuse("Token de aprobación inválido o expirado."),
        }
    }

    /// Aplica la propuesta pendiente. Si algo falla, la propuesta sigue pendiente para reintentar.
    ///
    /// Una propuesta que elimina secciones del documento actual no se aplica sin `confirm_deletions`:
    /// el usuario debe haberlo pedido o confirmado expresamente.
    pub async fn approve(&self, token: &str) -> Result<SessionResponse, SessionError> {
        self.approve_with(token, false).await
    }

    /// Como [`Self::approve`], indicando si el usuario confirmó la eliminación de secciones.
    pub async fn approve_with(&self, token: &str, confirm_deletions: bool) -> Result<SessionResponse, SessionError> {
        self.ensure_open()?;
        let pending = self.take_matching(token, false)?;
        if let Pending::Proposals { proposals, .. } = &pending
            && !confirm_deletions
            && let Some(text) = deletion_notice(proposals)
        {
            return refuse(&format!(
                "{text} No se aplicó nada. Si el usuario lo pidió, vuelve a aprobar confirmando la eliminación \
(confirm_deletions=true); si no, rechaza la propuesta."
            ));
        }
        let required: Vec<&str> = pending.required().into_iter().collect();
        let calls = self.mcp.approved(&required).await?;
        let text = match &pending {
            Pending::Template { name, .. } => value_text(
                &calls
                    .call("apply_spec_template", json!({"template_name": name, "initiative": self.initiative}))
                    .await?,
            ),
            Pending::Proposals { proposals, .. } => {
                let mut outputs = Vec::new();
                for proposal in proposals {
                    let tool = match proposal.document {
                        Document::Spec => "write_spec",
                        Document::Tasks => "write_tasks",
                    };
                    let args = json!({"initiative": proposal.initiative, "content": proposal.content});
                    outputs.push(value_text(&calls.call(tool, args).await?));
                }
                outputs.join("\n")
            }
        };
        let validation = value_text(&calls.call("validate", no_arguments()).await?);
        let health = value_text(&calls.call("health_check", no_arguments()).await?);
        let backend = calls.backend().label().to_owned();
        *self.pending() = None;
        let mut response = self.response(Status::Applied, text);
        response.validation = Some(validation);
        response.health_check = Some(health);
        response.approval_backend = Some(backend);
        Ok(response)
    }

    pub fn reject(&self, token: &str) -> Result<SessionResponse, SessionError> {
        self.ensure_open()?;
        self.take_matching(token, true)?;
        Ok(self.response(Status::Rejected, "Propuesta rechazada; no se modificó ningún archivo."))
    }

    /// Estado de la sesión: `ready`, o `approval_required` con el token pendiente.
    pub fn status(&self) -> Result<SessionResponse, SessionError> {
        self.ensure_open()?;
        let pending = self.pending().clone();
        let mut response =
            self.response(if pending.is_some() { Status::ApprovalRequired } else { Status::Ready }, "Sesión activa.");
        response.pending = Some(pending.is_some());
        response.approval_token = pending.map(|p| p.token().to_owned());
        Ok(response)
    }

    /// Qué backend de escritura usaría la aprobación pendiente.
    pub fn approval_backend_for(&self, required: &BTreeSet<&'static str>) -> &'static str {
        let names: Vec<&str> = required.iter().copied().collect();
        self.mcp.backend_for(&names).label()
    }

    pub async fn close(&self) {
        if !self.closed.swap(true, Ordering::Relaxed) && self.owns_mcp {
            self.mcp.close().await;
        }
    }
}

/// Qué secciones eliminaría un conjunto de propuestas, en una frase; `None` si ninguna.
pub fn deletion_notice(proposals: &[Proposal]) -> Option<String> {
    let parts: Vec<String> = proposals
        .iter()
        .filter(|p| !p.removed_sections.is_empty())
        .map(|p| {
            let file = match p.document {
                Document::Spec => "SPEC.md",
                Document::Tasks => "TASKS.md",
            };
            let titles = p.removed_sections.iter().map(|t| format!("«{t}»")).collect::<Vec<_>>().join(", ");
            format!("{file}: {titles}")
        })
        .collect();
    (!parts.is_empty())
        .then(|| format!("La propuesta eliminaría secciones del documento actual ({}).", parts.join("; ")))
}

/// Lee del disco el SPEC.md o TASKS.md actual de la iniciativa.
fn document_reader(repo: &Path, initiative: &str) -> crate::agent::DocumentReader {
    let (repo, initiative) = (repo.to_path_buf(), initiative.to_owned());
    Arc::new(move |document: Document| std::fs::read_to_string(document.path(&repo, &initiative)).ok())
}

/// Un solo aviso de memoria degradada por proceso.
fn claim_memory_warning() -> bool {
    static REPORTED: AtomicBool = AtomicBool::new(false);
    !REPORTED.swap(true, Ordering::Relaxed)
}

/// `validate` pasó si el texto empieza como lo hace el MCP del framework.
pub fn validation_passed(text: &str) -> bool {
    text.starts_with("Validation passed")
}
