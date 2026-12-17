//! El agente ASN sobre Rig: herramientas MCP de lectura + `propose_change`.

use std::sync::Arc;
use std::time::{Instant, SystemTime};

use rig_agent::AgentBuilder;
use rig_agent::completion::PromptError;
use rig_core::DynModel;
use rig_core::message::{Message, UserContent};
use rig_core::operation::Completion;
use rig_core::tool::DynamicTool;
use rig_memory::MemoryStore;

use super::prompts::{Memory, build_task, system_prompt};
use super::propose::{ProposalCollector, ProposeChangeTool};
use crate::domain::Proposal;
use crate::embeddings::safe_endpoint;
use crate::history::History;
use crate::history_store::CallRecord;
use crate::model::rate_limit::{self, Decision};
use crate::model::{CallRecorder, EmptyModelOutputError, EmptyOutputRetry, ModelProfile};

#[derive(Debug, thiserror::Error)]
pub enum AgentError {
    #[error(transparent)]
    EmptyOutput(#[from] EmptyModelOutputError),
    #[error("{0}")]
    Prompt(String),
}

/// Resultado de un turno: la respuesta y las propuestas que el usuario debe revisar.
#[derive(Debug, Clone)]
pub struct TurnResult {
    pub answer: String,
    pub proposals: Vec<Proposal>,
    /// Llamadas al modelo hechas en el turno, reintentos incluidos.
    pub model_calls: usize,
    /// Herramientas que el modelo llamó en el turno, en orden, y si su resultado fue un error.
    pub tool_calls: Vec<ToolActivity>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolActivity {
    pub name: String,
    pub failed: bool,
}

/// Las herramientas ejecutadas según el transcript del turno.
fn tool_activity(messages: &[Message]) -> Vec<ToolActivity> {
    messages
        .iter()
        .filter_map(|message| match message {
            Message::User { content } => Some(content),
            _ => None,
        })
        .flatten()
        .filter_map(|part| match part {
            UserContent::ToolResult(result) => {
                Some(ToolActivity { name: result.name.to_string(), failed: result.is_error })
            }
            _ => None,
        })
        .collect()
}

pub struct SpecNativeAgent {
    agent: rig_agent::Agent,
    collector: ProposalCollector,
    profile: ModelProfile,
    initiative: String,
    question_mode: String,
    max_steps: usize,
    backoff_scale: u32,
    calls: Option<Arc<dyn History>>,
    notices: Option<Notices>,
}

/// Dónde se avisa al usuario de un reintento (por defecto, stderr).
pub type Notices = Arc<dyn Fn(&str) + Send + Sync>;

impl SpecNativeAgent {
    pub fn new(
        model: impl Into<DynModel<Completion>>,
        profile: ModelProfile,
        read_tools: Vec<DynamicTool>,
        initiative: &str,
        question_mode: &str,
        max_steps: usize,
    ) -> Self {
        let preamble = system_prompt(profile.is_gpt_oss());
        Self::with_preamble(model, profile, read_tools, initiative, question_mode, max_steps, &preamble)
    }

    /// Como [`Self::new`], con otras instrucciones del sistema (el diagnóstico `--test-mcp`).
    pub fn with_preamble(
        model: impl Into<DynModel<Completion>>,
        profile: ModelProfile,
        read_tools: Vec<DynamicTool>,
        initiative: &str,
        question_mode: &str,
        max_steps: usize,
        preamble: &str,
    ) -> Self {
        let collector = ProposalCollector::default();
        let mut builder = AgentBuilder::new(model)
            .preamble(preamble)
            .dynamic_tools(read_tools)
            .tool(ProposeChangeTool::new(initiative, collector.clone()))
            // La conversación vive en memoria; una ejecución fallida no guarda nada, lo que
            // descarta los pasos parciales como hacía el piloto.
            .memory(MemoryStore::default())
            .conversation(initiative);
        if let Some(params) = profile.additional_params() {
            builder = builder.additional_params(params);
        }
        Self {
            agent: builder.build(),
            collector,
            profile,
            initiative: initiative.to_owned(),
            question_mode: question_mode.to_owned(),
            max_steps,
            backoff_scale: 1,
            calls: None,
            notices: None,
        }
    }

    /// Registra cada llamada al modelo (y las ejecuciones fallidas) en el historial.
    #[must_use]
    pub fn with_call_history(mut self, history: Arc<dyn History>) -> Self {
        self.calls = Some(history);
        self
    }

    /// De dónde lee `propose_change` los documentos actuales para componer propuestas de una sección.
    #[must_use]
    pub fn with_documents(self, reader: crate::agent::propose::DocumentReader) -> Self {
        self.collector.set_reader(reader);
        self
    }

    /// Dónde se avisa al usuario de una espera; por defecto, la salida de error.
    #[must_use]
    pub fn with_notices(mut self, notices: Notices) -> Self {
        self.notices = Some(notices);
        self
    }

    /// Divide las esperas de reintento; sólo para pruebas.
    #[must_use]
    pub fn with_backoff_scale(mut self, scale: u32) -> Self {
        self.backoff_scale = scale;
        self
    }

    pub async fn run_turn(&self, message: &str, context: &str, memories: &[Memory]) -> Result<TurnResult, AgentError> {
        let task = build_task(&self.initiative, &self.question_mode, context, memories, message);
        self.run_task(task).await
    }

    /// Un turno con el mensaje de usuario ya armado.
    ///
    /// Un límite de velocidad del proveedor (429) se reintenta como hacía el piloto; un turno
    /// fallido no deja nada en la conversación, así que repetirlo entero es seguro.
    pub async fn run_task(&self, task: String) -> Result<TurnResult, AgentError> {
        let started = Instant::now();
        let mut attempt = 1;
        loop {
            self.collector.clear();
            let (retry, outcome) = EmptyOutputRetry::new(self.profile.initial_max_tokens());
            let mut request = self.agent.prompt(task.clone());
            if let Some(history) = &self.calls {
                request = request.add_hook(CallRecorder::new(
                    history.clone(),
                    &self.profile.model,
                    self.profile.api_base.as_deref(),
                ));
            }
            let result = request.add_hook(retry.with_backoff_scale(self.backoff_scale)).max_turns(self.max_steps).await;
            let error = match result {
                Ok(response) => {
                    return Ok(TurnResult {
                        answer: response.to_string(),
                        proposals: self.collector.take(),
                        model_calls: outcome.attempts(),
                        tool_calls: tool_activity(response.messages()),
                    });
                }
                Err(error) => error,
            };
            self.collector.clear();
            match rate_limit::decide(&error, attempt, SystemTime::now()) {
                Decision::Retry(wait) => {
                    self.record_failure("RateLimitError", started);
                    self.notice(&format!(
                        "El proveedor limitó la velocidad; reintento en {} (intento {} de {}).",
                        rate_limit::human(wait),
                        attempt + 1,
                        rate_limit::MAX_ATTEMPTS
                    ));
                    tokio::time::sleep(wait / self.backoff_scale.max(1)).await;
                    attempt += 1;
                }
                Decision::RetryToolCall => {
                    self.record_failure("ToolCallFormatError", started);
                    self.notice(&format!(
                        "El proveedor no pudo interpretar la llamada de herramienta del modelo; reintento (intento {} de {}).",
                        attempt + 1,
                        rate_limit::MAX_ATTEMPTS
                    ));
                    attempt += 1;
                }
                Decision::TooLong(wait) => {
                    self.record_failure("RateLimitError", started);
                    return Err(AgentError::Prompt(format!(
                        "{error}\nEl proveedor pide esperar {} antes de volver a intentarlo; usa /retry más tarde.",
                        rate_limit::human(wait)
                    )));
                }
                Decision::GiveUp => {
                    let failure = outcome.exhausted().map_or_else(|| prompt_error(&error), AgentError::from);
                    // Las respuestas vacías ya quedaron anotadas, una a una, como llamadas exitosas.
                    if matches!(failure, AgentError::Prompt(_)) {
                        self.record_failure("PromptError", started);
                    }
                    return Err(failure);
                }
            }
        }
    }

    /// Anota una llamada fallida en el historial, si lo hay.
    fn record_failure(&self, error_type: &str, started: Instant) {
        if let Some(history) = &self.calls {
            history.record_call(&CallRecord {
                model: self.profile.model.clone(),
                endpoint: self.profile.api_base.as_deref().and_then(safe_endpoint),
                elapsed_ms: started.elapsed().as_secs_f64() * 1000.0,
                success: false,
                error_type: Some(error_type.into()),
                request_type: "chat".into(),
                ..CallRecord::default()
            });
        }
    }

    fn notice(&self, text: &str) {
        match &self.notices {
            Some(notices) => notices(text),
            None => eprintln!("{text}"),
        }
    }
}

fn prompt_error(error: &PromptError) -> AgentError {
    AgentError::Prompt(error.to_string())
}
