//! Reintento de los fallos transitorios del proveedor: límites de velocidad (HTTP 429) y llamadas de
//! herramienta que el proveedor no pudo interpretar (400 `tool_use_failed`).
//!
//! El piloto delegaba esto en smolagents: hasta 3 intentos con espera exponencial desde 60 s. Rig
//! no reintenta por su cuenta, así que el agente lo hace aquí. A diferencia del piloto, la espera
//! respeta lo que pide el proveedor (`retry-after` o «try again in Ns») y no deja al usuario
//! mirando un terminal quieto más de [`MAX_WAIT`]: si el proveedor pide más, el error se muestra
//! con ese dato para que el usuario decida.

use std::time::{Duration, SystemTime};

use rig_agent::completion::PromptError;
use rig_core::error::ErrorReport;

/// Intentos totales, el primero incluido (como `RETRY_MAX_ATTEMPTS` de smolagents).
pub const MAX_ATTEMPTS: usize = 3;
/// Espera sin indicación del proveedor, para el primer reintento; se duplica en los siguientes.
const FALLBACK_WAIT: Duration = Duration::from_secs(60);
/// Más que esto no se espera dentro de un turno interactivo.
pub const MAX_WAIT: Duration = Duration::from_secs(120);
/// Colchón sobre lo que pide el proveedor, para no volver a llegar un instante antes.
const MARGIN: Duration = Duration::from_secs(1);

/// Qué hacer tras un fallo del proveedor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// Esperar y repetir la petición.
    Retry(Duration),
    /// El modelo generó una llamada de herramienta con JSON roto: se repite sin esperar.
    RetryToolCall,
    /// No es un límite de velocidad, o ya no quedan intentos.
    GiveUp,
    /// Es un límite de velocidad, pero el proveedor pide esperar más de lo razonable.
    TooLong(Duration),
}

fn report_of(error: &PromptError) -> Option<ErrorReport> {
    match error {
        PromptError::Provider(provider) => Some(provider.report()),
        PromptError::Report(report) => Some(report.clone()),
        _ => None,
    }
}

/// El informe de un 429 que Rig considera reintentable (un cupo agotado no lo es).
pub fn rate_limit_report(error: &PromptError) -> Option<ErrorReport> {
    report_of(error).filter(|report| report.http_status == Some(429) && report.retryable)
}

/// Groq responde 400 `tool_use_failed` cuando GPT-OSS genera argumentos de herramienta que no son JSON
/// válido; pasa de forma intermitente con argumentos largos (un documento entero en `propose_change`).
pub fn is_malformed_tool_call(error: &PromptError) -> bool {
    report_of(error).is_some_and(|report| {
        report.http_status == Some(400)
            && (report.code.as_deref() == Some("tool_use_failed") || report.message.contains("tool_use_failed"))
    })
}

/// Decide a partir del error y de cuántos intentos se hicieron ya (al menos 1).
pub fn decide(error: &PromptError, attempts_done: usize, now: SystemTime) -> Decision {
    if attempts_done >= MAX_ATTEMPTS {
        return Decision::GiveUp;
    }
    if is_malformed_tool_call(error) {
        return Decision::RetryToolCall;
    }
    let Some(report) = rate_limit_report(error) else { return Decision::GiveUp };
    let wait = match report.retry_after(now) {
        Some(asked) => asked + MARGIN,
        None => {
            let exponent = u32::try_from(attempts_done.saturating_sub(1)).unwrap_or(u32::MAX).min(8);
            FALLBACK_WAIT * 2u32.pow(exponent)
        }
    };
    if wait > MAX_WAIT { Decision::TooLong(wait) } else { Decision::Retry(wait) }
}

/// «1 min 5 s», «45 s»: lo que se le dice al usuario.
pub fn human(duration: Duration) -> String {
    let secs = duration.as_secs().max(1);
    if secs >= 60 { format!("{} min {} s", secs / 60, secs % 60) } else { format!("{secs} s") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rig_core::error::ErrorKind;

    fn report(status: u16, retryable: bool, message: &str) -> PromptError {
        let mut report = ErrorReport::new(ErrorKind::ProviderResponse, message);
        report.http_status = Some(status);
        report.retryable = retryable;
        PromptError::Report(report)
    }

    fn limited(message: &str) -> PromptError {
        report(429, true, message)
    }

    #[test]
    fn human_durations_read_naturally() {
        assert_eq!(human(Duration::from_millis(10)), "1 s");
        assert_eq!(human(Duration::from_secs(45)), "45 s");
        assert_eq!(human(Duration::from_secs(65)), "1 min 5 s");
    }

    #[test]
    fn the_wait_follows_the_provider_hint_with_a_margin() {
        let error = limited("Rate limit reached for model. Please try again in 7s.");
        assert_eq!(decide(&error, 1, SystemTime::now()), Decision::Retry(Duration::from_secs(8)));
    }

    #[test]
    fn a_hint_longer_than_the_cap_is_not_waited_for() {
        let error = limited("Rate limit reached. Please try again in 6m0s.");
        assert_eq!(decide(&error, 1, SystemTime::now()), Decision::TooLong(Duration::from_secs(361)));
    }

    #[test]
    fn without_a_hint_the_first_wait_is_sixty_seconds_and_the_next_exceeds_the_cap() {
        let error = limited("Too many requests");
        let now = SystemTime::now();
        assert_eq!(decide(&error, 1, now), Decision::Retry(Duration::from_secs(60)));
        assert_eq!(decide(&error, 2, now), Decision::Retry(Duration::from_secs(120)));
    }

    #[test]
    fn the_last_attempt_gives_up() {
        let error = limited("try again in 1s");
        assert_eq!(decide(&error, MAX_ATTEMPTS, SystemTime::now()), Decision::GiveUp);
    }

    #[test]
    fn a_malformed_tool_call_is_retried_at_once_but_other_400s_are_not() {
        let now = SystemTime::now();
        let broken = report(
            400,
            false,
            r#"status 400: {"error":{"code":"tool_use_failed","message":"Failed to parse tool call arguments as JSON"}}"#,
        );
        assert_eq!(decide(&broken, 1, now), Decision::RetryToolCall);
        assert_eq!(decide(&broken, MAX_ATTEMPTS, now), Decision::GiveUp);
        assert_eq!(decide(&report(400, false, "context length exceeded"), 1, now), Decision::GiveUp);
        assert_eq!(decide(&report(500, false, "tool_use_failed"), 1, now), Decision::GiveUp, "sólo un 400");
    }

    #[test]
    fn only_retryable_429s_are_rate_limits() {
        let now = SystemTime::now();
        assert_eq!(decide(&report(429, false, "insufficient_quota"), 1, now), Decision::GiveUp, "cupo agotado");
        assert_eq!(decide(&report(500, true, "boom"), 1, now), Decision::GiveUp);
        assert_eq!(decide(&report(401, false, "bad key"), 1, now), Decision::GiveUp);
        let other = PromptError::MaxTurns {
            max_turns: 1,
            chat_history: Vec::new(),
            prompt: rig_core::message::Message::user("x"),
        };
        assert_eq!(decide(&other, 1, now), Decision::GiveUp);
    }
}
