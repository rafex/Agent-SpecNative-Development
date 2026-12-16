//! El agente ASN sobre Rig: herramientas MCP de lectura + `propose_change`.

use rig_agent::AgentBuilder;
use rig_agent::completion::PromptError;
use rig_core::DynModel;
use rig_core::operation::Completion;
use rig_core::tool::DynamicTool;
use rig_memory::MemoryStore;

use super::prompts::{Memory, build_task, system_prompt};
use super::propose::{ProposalCollector, ProposeChangeTool};
use crate::domain::Proposal;
use crate::model::{EmptyModelOutputError, EmptyOutputRetry, ModelProfile};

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
}

pub struct SpecNativeAgent {
    agent: rig_agent::Agent,
    collector: ProposalCollector,
    profile: ModelProfile,
    initiative: String,
    question_mode: String,
    max_steps: usize,
    backoff_scale: u32,
}

impl SpecNativeAgent {
    pub fn new(
        model: impl Into<DynModel<Completion>>,
        profile: ModelProfile,
        read_tools: Vec<DynamicTool>,
        initiative: &str,
        question_mode: &str,
        max_steps: usize,
    ) -> Self {
        let collector = ProposalCollector::default();
        let mut builder = AgentBuilder::new(model)
            .preamble(&system_prompt(profile.is_gpt_oss()))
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
        }
    }

    /// Divide las esperas de reintento; sólo para pruebas.
    #[must_use]
    pub fn with_backoff_scale(mut self, scale: u32) -> Self {
        self.backoff_scale = scale;
        self
    }

    pub async fn run_turn(
        &self,
        message: &str,
        context: &str,
        memories: &[Memory],
    ) -> Result<TurnResult, AgentError> {
        self.collector.clear();
        let task = build_task(&self.initiative, &self.question_mode, context, memories, message);
        let (retry, outcome) = EmptyOutputRetry::new(self.profile.initial_max_tokens());
        let result = self
            .agent
            .prompt(task)
            .add_hook(retry.with_backoff_scale(self.backoff_scale))
            .max_turns(self.max_steps)
            .await;
        match result {
            Ok(response) => Ok(TurnResult {
                answer: response.to_string(),
                proposals: self.collector.take(),
                model_calls: outcome.attempts(),
            }),
            Err(error) => {
                self.collector.clear();
                Err(outcome.exhausted().map_or_else(|| prompt_error(&error), AgentError::from))
            }
        }
    }
}

fn prompt_error(error: &PromptError) -> AgentError {
    AgentError::Prompt(error.to_string())
}
