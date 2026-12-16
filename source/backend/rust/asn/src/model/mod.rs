//! Proveedor de modelo: perfil del endpoint, cliente OpenAI-compatible de Rig y política de reintentos.

pub mod calls;
pub mod profile;
pub mod retry;

pub use calls::CallRecorder;
pub use profile::ModelProfile;
pub use retry::{EmptyModelOutputError, EmptyOutputRetry, RetryOutcome};

use rig_core::DynModel;
use rig_core::operation::Completion;
use rig_core::providers::openai::{OpenAIConfig, wire::GROQ};

use crate::config::{Config, effective_reasoning_effort};
use crate::env::Env;
use crate::process::CommandRunner;
use crate::secrets::{ResolvedCredentials, resolve_credentials};

#[derive(Debug, thiserror::Error)]
pub enum ModelError {
    #[error("{0}")]
    Credentials(String),
    #[error("Falta el modelo ASN. Configura SPECNATIVE_AGENT_MODEL, [agent].model o ejecuta `asn --auth`.")]
    MissingModel,
    #[error(
        "No existe una API key en el backend configurado ni en la variable {0}; configúrala en el entorno o ejecuta `asn --auth`."
    )]
    MissingApiKey(String),
}

/// Modelo listo para un agente de Rig, con su perfil.
pub struct BuiltModel {
    pub model: DynModel<Completion>,
    pub profile: ModelProfile,
}

/// Construye el cliente a partir de credenciales ya resueltas.
pub fn build_from_credentials(config: &Config, credentials: &ResolvedCredentials) -> Result<BuiltModel, ModelError> {
    if credentials.model.is_empty() {
        return Err(ModelError::MissingModel);
    }
    let Some(api_key) = credentials.api_key.clone().filter(|key| !key.is_empty()) else {
        return Err(ModelError::MissingApiKey(config.api_key_env.clone()));
    };
    let effort = effective_reasoning_effort(config, Some(&credentials.model));
    let profile = ModelProfile::new(
        credentials.model.clone(),
        credentials.api_base.clone(),
        effort,
        config.service_tier,
    )
    .with_enable_thinking(config.enable_thinking);
    let mut provider = OpenAIConfig::new(api_key);
    if profile.is_groq() {
        provider = provider.with_dialect(&GROQ);
    }
    if let Some(base) = &profile.api_base {
        provider = provider.with_base_url(base.clone());
    }
    let model = provider.client().chat(profile.model.clone()).erase();
    Ok(BuiltModel { model, profile })
}

/// Resuelve las credenciales (SOPS, gopass o entorno) y construye el modelo.
pub fn build_model(config: &Config, env: &Env, runner: &dyn CommandRunner) -> Result<BuiltModel, ModelError> {
    let credentials =
        resolve_credentials(config, env, runner).map_err(|error| ModelError::Credentials(error.to_string()))?;
    build_from_credentials(config, &credentials)
}
