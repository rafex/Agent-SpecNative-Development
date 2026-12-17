//! Registro de las llamadas al modelo de chat en el historial (lo que `asn history list` muestra).
//!
//! Equivale al envoltorio de trazas del piloto (`model_eval.py`): duración, resultado, motivo de fin
//! y tokens de cada petición. Es un `AgentHook` de sólo observación: nunca altera la petición ni
//! decide el turno, así que convive con [`super::EmptyOutputRetry`].

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use rig_agent::agent::{
    AgentHook, CompletionCallAction, CompletionCallEvent, HookContext, ModelTurnAction, ModelTurnFinished,
};

use super::retry::finish_reason_text;
use crate::embeddings::safe_endpoint;
use crate::history::History;
use crate::history_store::CallRecord;

pub struct CallRecorder {
    history: Arc<dyn History>,
    model: String,
    endpoint: Option<String>,
    started: Mutex<Option<Instant>>,
}

impl CallRecorder {
    pub fn new(history: Arc<dyn History>, model: &str, api_base: Option<&str>) -> Self {
        Self { history, model: model.to_owned(), endpoint: api_base.and_then(safe_endpoint), started: Mutex::new(None) }
    }
}

fn to_i64(value: Option<u64>) -> Option<i64> {
    value.and_then(|number| i64::try_from(number).ok())
}

impl AgentHook for CallRecorder {
    async fn on_completion_call(&self, _ctx: &HookContext, _event: CompletionCallEvent<'_>) -> CompletionCallAction {
        *self.started.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
        CompletionCallAction::Continue
    }

    async fn on_model_turn_finished(&self, _ctx: &HookContext, event: ModelTurnFinished<'_>) -> ModelTurnAction {
        let started = self.started.lock().unwrap_or_else(PoisonError::into_inner).take();
        self.history.record_call(&CallRecord {
            model: self.model.clone(),
            endpoint: self.endpoint.clone(),
            elapsed_ms: started.map_or(0.0, |instant| instant.elapsed().as_secs_f64() * 1000.0),
            success: true,
            finish_reason: event.finish_reason.map(finish_reason_text),
            request_type: "chat".into(),
            cached_tokens: to_i64(event.usage.cached_input_tokens),
            input_tokens: to_i64(event.usage.input_tokens),
            output_tokens: to_i64(event.usage.output_tokens),
            ..CallRecord::default()
        });
        ModelTurnAction::continue_run()
    }
}
