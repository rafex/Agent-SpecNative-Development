//! Qué endpoint y qué modelo son, y qué parámetros del proveedor les corresponden.

use serde_json::{Map, Value, json};

use crate::config::ServiceTier;

/// Tope inicial de tokens de salida para GPT-OSS en Groq: un tope bajo evita respuestas que
/// sólo contienen razonamiento. Se duplica cuando una respuesta vacía termina por `length`.
pub const INITIAL_MAX_COMPLETION_TOKENS: u64 = 1024;
pub const MAX_COMPLETION_TOKENS: u64 = 65_536;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelProfile {
    pub model: String,
    pub api_base: Option<String>,
    pub reasoning_effort: Option<String>,
    pub service_tier: Option<ServiceTier>,
    /// `Some` envía `chat_template_kwargs.enable_thinking`; los servidores locales (llama.cpp)
    /// lo necesitan para que un modelo con razonamiento responda dentro del tope de tokens.
    pub enable_thinking: Option<bool>,
}

/// Anfitrión de una URL, en minúsculas; vacío si no se puede leer.
fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let without_user = authority.rsplit('@').next().unwrap_or_default();
    let host = without_user
        .rsplit_once(':')
        .map_or(without_user, |(h, port)| if port.chars().all(|c| c.is_ascii_digit()) { h } else { without_user });
    host.to_lowercase()
}

impl ModelProfile {
    pub fn new(
        model: String,
        api_base: Option<String>,
        reasoning_effort: Option<String>,
        service_tier: Option<ServiceTier>,
    ) -> Self {
        Self { model, api_base, reasoning_effort, service_tier, enable_thinking: None }
    }

    pub fn with_enable_thinking(mut self, enable_thinking: Option<bool>) -> Self {
        self.enable_thinking = enable_thinking;
        self
    }

    pub fn is_groq(&self) -> bool {
        self.api_base.as_deref().is_some_and(|base| host_of(base) == "api.groq.com")
    }

    /// La familia GPT-OSS, en cualquier proveedor.
    pub fn is_gpt_oss(&self) -> bool {
        self.model.to_lowercase().contains("gpt-oss")
    }

    pub fn is_groq_gpt_oss(&self) -> bool {
        self.is_groq() && self.is_gpt_oss()
    }

    /// Tope inicial de tokens de salida, sólo para GPT-OSS en Groq.
    pub fn initial_max_tokens(&self) -> Option<u64> {
        self.is_groq_gpt_oss().then_some(INITIAL_MAX_COMPLETION_TOKENS)
    }

    /// Parámetros crudos que se suman al cuerpo de cada petición.
    ///
    /// Se envían como JSON porque los valores de Groq (`on_demand`, `performance`) y el esfuerzo
    /// de razonamiento configurable no caben en los tipos portables de Rig.
    pub fn additional_params(&self) -> Option<Value> {
        let mut params = Map::new();
        if let Some(effort) = &self.reasoning_effort {
            params.insert("reasoning_effort".into(), json!(effort));
        }
        if self.is_groq() {
            let tier = self.service_tier.map_or("auto", ServiceTier::as_str);
            params.insert("service_tier".into(), json!(tier));
            if self.is_gpt_oss() {
                // Groq incluye el canal de razonamiento por defecto y puede devolver finalizaciones
                // sólo con razonamiento, sin contenido ni llamada a herramienta.
                params.insert("include_reasoning".into(), json!(false));
            }
        }
        if let Some(enabled) = self.enable_thinking {
            params.insert("chat_template_kwargs".into(), json!({"enable_thinking": enabled}));
        }
        (!params.is_empty()).then_some(Value::Object(params))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(model: &str, base: Option<&str>, effort: Option<&str>, tier: Option<ServiceTier>) -> ModelProfile {
        ModelProfile::new(model.into(), base.map(Into::into), effort.map(Into::into), tier)
    }

    #[test]
    fn groq_is_detected_by_exact_host() {
        assert!(profile("m", Some("https://api.groq.com/openai/v1"), None, None).is_groq());
        assert!(profile("m", Some("HTTPS://API.GROQ.COM:443/openai/v1"), None, None).is_groq());
        assert!(!profile("m", Some("https://api.groq.com.evil.example/v1"), None, None).is_groq());
        assert!(!profile("m", Some("https://example.com/api.groq.com"), None, None).is_groq());
        assert!(!profile("m", Some("https://user@example.com/v1"), None, None).is_groq());
        assert!(!profile("m", None, None, None).is_groq());
    }

    #[test]
    fn gpt_oss_is_detected_in_any_provider() {
        assert!(profile("openai/gpt-oss-120b", None, None, None).is_gpt_oss());
        assert!(profile("GPT-OSS-20B", None, None, None).is_gpt_oss());
        assert!(!profile("llama-3.3-70b-versatile", None, None, None).is_gpt_oss());
    }

    #[test]
    fn groq_gpt_oss_gets_the_reasoning_workarounds_and_a_token_cap() {
        let p = profile("openai/gpt-oss-120b", Some("https://api.groq.com/openai/v1"), Some("low"), None);
        assert_eq!(
            p.additional_params().unwrap(),
            json!({"reasoning_effort": "low", "service_tier": "auto", "include_reasoning": false})
        );
        assert_eq!(p.initial_max_tokens(), Some(1024));
    }

    #[test]
    fn enable_thinking_is_sent_as_chat_template_kwargs_only_when_set() {
        let base = profile("qwen", Some("http://127.0.0.1:8080/v1"), None, None);
        assert_eq!(base.additional_params(), None);
        let off = base.clone().with_enable_thinking(Some(false));
        assert_eq!(off.additional_params().unwrap(), json!({"chat_template_kwargs": {"enable_thinking": false}}));
        let on = base.with_enable_thinking(Some(true));
        assert_eq!(on.additional_params().unwrap(), json!({"chat_template_kwargs": {"enable_thinking": true}}));
    }

    #[test]
    fn other_groq_models_get_the_service_tier_only() {
        let p = profile(
            "llama-3.3-70b-versatile",
            Some("https://api.groq.com/openai/v1"),
            None,
            Some(ServiceTier::OnDemand),
        );
        assert_eq!(p.additional_params().unwrap(), json!({"service_tier": "on_demand"}));
        assert_eq!(p.initial_max_tokens(), None);
    }

    #[test]
    fn a_generic_endpoint_only_gets_the_reasoning_effort_when_set() {
        assert_eq!(profile("gpt-x", Some("https://example.com/v1"), None, None).additional_params(), None);
        let p = profile("openai/gpt-oss-120b", Some("https://api.openai.com/v1"), Some("low"), None);
        assert_eq!(p.additional_params().unwrap(), json!({"reasoning_effort": "low"}));
        assert_eq!(p.initial_max_tokens(), None);
    }
}
