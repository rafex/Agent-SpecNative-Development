//! Reintento acotado de respuestas exitosas pero vacías (sin texto ni llamada a herramienta).
//!
//! Sustituye al parche sobre smolagents del piloto: es un `AgentHook` de Rig que no conoce al
//! proveedor. Cada turno del usuario crea su propio hook, así el estado no se comparte.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use rig_agent::agent::{
    AgentHook, CompletionCallAction, CompletionCallEvent, HookContext, ModelTurnAction, ModelTurnFinished,
};
use rig_agent::run::patch::RequestPatch;
use rig_core::completion::{Document, FinishReason};
use rig_core::message::AssistantContent;
use serde_json::json;

use super::profile::MAX_COMPLETION_TOKENS;

pub const EMPTY_OUTPUT_MAX_ATTEMPTS: usize = 12;
const BACKOFF_INITIAL: Duration = Duration::from_millis(250);
const BACKOFF_MAX: Duration = Duration::from_secs(2);

pub const RETRY_INSTRUCTION: &str = "La respuesta anterior llegó vacía. Continúa este mismo turno y produce una \
respuesta utilizable. Si tienes herramientas disponibles, usa una apropiada; si no, responde directamente. \
No repitas el razonamiento.";

/// El proveedor devolvió respuestas exitosas sin contenido en todos los intentos.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub struct EmptyModelOutputError {
    pub attempts: usize,
    pub finish_reason: Option<String>,
}

impl std::fmt::Display for EmptyModelOutputError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "El proveedor devolvió respuestas exitosas sin contenido ni llamada a herramienta en {} intentos.",
            self.attempts
        )?;
        if let Some(reason) = &self.finish_reason {
            write!(f, " finish_reason={reason}.")?;
        }
        Ok(())
    }
}

/// Qué pasó con los reintentos de un turno, para el controlador.
#[derive(Debug, Clone, Default)]
pub struct RetryOutcome {
    shared: Arc<Shared>,
}

#[derive(Debug, Default)]
struct Shared {
    /// Llamadas al modelo terminadas en este turno.
    attempts: AtomicUsize,
    exhausted: AtomicBool,
    last_finish_reason: Mutex<Option<String>>,
}

impl RetryOutcome {
    pub fn attempts(&self) -> usize {
        self.shared.attempts.load(Ordering::Relaxed)
    }

    /// El error si se agotaron los intentos, para convertir la detención del hook en un error tipado.
    pub fn exhausted(&self) -> Option<EmptyModelOutputError> {
        self.shared.exhausted.load(Ordering::Relaxed).then(|| EmptyModelOutputError {
            attempts: self.attempts(),
            finish_reason: self
                .shared
                .last_finish_reason
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone(),
        })
    }
}

/// Reintenta con espera exponencial, el tope de tokens duplicado si la respuesta se cortó por
/// `length`, `reasoning_effort=low` y una instrucción de corrección.
#[derive(Debug)]
pub struct EmptyOutputRetry {
    outcome: RetryOutcome,
    initial_cap: Option<u64>,
    cap: AtomicU64,
    retrying: AtomicBool,
    backoff_scale: u32,
}

impl EmptyOutputRetry {
    /// `initial_cap`: tope de tokens de salida desde la primera llamada (GPT-OSS en Groq).
    pub fn new(initial_cap: Option<u64>) -> (Self, RetryOutcome) {
        let outcome = RetryOutcome::default();
        let hook = Self {
            outcome: outcome.clone(),
            initial_cap,
            cap: AtomicU64::new(initial_cap.unwrap_or(0)),
            retrying: AtomicBool::new(false),
            backoff_scale: 1,
        };
        (hook, outcome)
    }

    /// Divide las esperas; las pruebas no deben dormir segundos.
    #[must_use]
    pub fn with_backoff_scale(mut self, scale: u32) -> Self {
        self.backoff_scale = scale.max(1);
        self
    }

    fn backoff(&self, attempts_done: usize) -> Duration {
        let exponent = u32::try_from(attempts_done.saturating_sub(1)).unwrap_or(u32::MAX).min(16);
        (BACKOFF_INITIAL * 2u32.pow(exponent)).min(BACKOFF_MAX) / self.backoff_scale
    }
}

fn is_empty(content: &[AssistantContent]) -> bool {
    !content.iter().any(|part| match part {
        AssistantContent::ToolCall(_) => true,
        // El razonamiento nunca cuenta como respuesta.
        AssistantContent::Text(text) => !text.text.trim().is_empty(),
        _ => false,
    })
}

impl AgentHook for EmptyOutputRetry {
    async fn on_completion_call(&self, _ctx: &HookContext, _event: CompletionCallEvent<'_>) -> CompletionCallAction {
        let cap = self.cap.load(Ordering::Relaxed);
        let mut patch = RequestPatch::new();
        if self.initial_cap.is_some() || cap > 0 {
            patch = patch.max_tokens(cap);
        }
        if self.retrying.load(Ordering::Relaxed) {
            tokio::time::sleep(self.backoff(self.outcome.attempts())).await;
            patch = patch.additional_params(json!({"reasoning_effort": "low"})).context(Document {
                id: "asn-retry".into(),
                text: RETRY_INSTRUCTION.into(),
                additional_props: Default::default(),
            });
        }
        if patch.is_empty() { CompletionCallAction::Continue } else { CompletionCallAction::Patch(patch) }
    }

    async fn on_model_turn_finished(&self, _ctx: &HookContext, event: ModelTurnFinished<'_>) -> ModelTurnAction {
        let shared = &self.outcome.shared;
        let attempts = shared.attempts.fetch_add(1, Ordering::Relaxed) + 1;
        if !is_empty(event.content) {
            self.retrying.store(false, Ordering::Relaxed);
            return ModelTurnAction::continue_run();
        }
        let reason = event.finish_reason.cloned();
        *shared.last_finish_reason.lock().unwrap_or_else(PoisonError::into_inner) =
            reason.as_ref().map(finish_reason_text);
        if attempts >= EMPTY_OUTPUT_MAX_ATTEMPTS {
            shared.exhausted.store(true, Ordering::Relaxed);
            return ModelTurnAction::stop("respuesta vacía del proveedor tras todos los reintentos");
        }
        if matches!(reason, Some(FinishReason::Length)) {
            let base = event.max_tokens.unwrap_or_else(|| self.cap.load(Ordering::Relaxed)).max(1);
            self.cap.store((base * 2).min(MAX_COMPLETION_TOKENS), Ordering::Relaxed);
        }
        self.retrying.store(true, Ordering::Relaxed);
        ModelTurnAction::repeat()
    }
}

pub(crate) fn finish_reason_text(reason: &FinishReason) -> String {
    match reason {
        FinishReason::Stop => "stop".into(),
        FinishReason::Length => "length".into(),
        FinishReason::ToolCalls => "tool_calls".into(),
        FinishReason::ContentFilter => "content_filter".into(),
        FinishReason::Other(other) => other.clone(),
        other => format!("{other:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_doubles_from_250ms_and_caps_at_two_seconds() {
        let (hook, _) = EmptyOutputRetry::new(None);
        let ms = |attempts| hook.backoff(attempts).as_millis();
        assert_eq!([ms(1), ms(2), ms(3), ms(4), ms(5), ms(11)], [250, 500, 1000, 2000, 2000, 2000]);
    }

    #[test]
    fn only_text_or_tool_calls_count_as_output() {
        assert!(is_empty(&[]));
        assert!(is_empty(&[AssistantContent::text("   \n")]));
        assert!(!is_empty(&[AssistantContent::text("hola")]));
    }
}
