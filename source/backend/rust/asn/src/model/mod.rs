//! Proveedor de modelo: perfil del endpoint, cliente OpenAI-compatible de Rig y política de reintentos.

pub mod calls;
pub mod eval_log;
pub mod profile;
pub mod rate_limit;
pub mod retry;

pub use calls::CallRecorder;
pub use eval_log::EvalLog;
pub use profile::ModelProfile;
pub use retry::{EmptyModelOutputError, EmptyOutputRetry, RetryOutcome};

use std::path::Path;
use std::sync::Arc;

use rig_core::DynModel;
use rig_core::operation::Completion;
use rig_core::providers::openai::{OpenAIConfig, wire::GROQ};

use self::eval_log::EvalHttp;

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
    /// Registro de evaluación de las peticiones, si se pudo crear.
    pub eval: Option<Arc<EvalLog>>,
}

/// Construye el cliente a partir de credenciales ya resueltas, sin registro de evaluación.
pub fn build_from_credentials(config: &Config, credentials: &ResolvedCredentials) -> Result<BuiltModel, ModelError> {
    build_traced(config, credentials, None)
}

/// Como [`build_from_credentials`]; con `eval_dir`, cada petición queda en un JSONL privado dentro de él.
/// Si el registro no se puede crear, el modelo funciona igual, sin registro.
pub fn build_traced(
    config: &Config,
    credentials: &ResolvedCredentials,
    eval_dir: Option<&Path>,
) -> Result<BuiltModel, ModelError> {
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
    let mut provider = OpenAIConfig::new(api_key.clone());
    if profile.is_groq() {
        provider = provider.with_dialect(&GROQ);
    }
    if let Some(base) = &profile.api_base {
        provider = provider.with_base_url(base.clone());
    }
    let eval = eval_dir
        .and_then(|dir| EvalLog::create_in(dir, &profile.model, profile.api_base.as_deref(), Some(&api_key)).ok());
    let model = match &eval {
        Some(log) => provider.connect(EvalHttp::new(rig_reqwest::shared(), log.clone())),
        None => provider.client(),
    }
    .chat(profile.model.clone())
    .erase();
    Ok(BuiltModel { model, profile, eval })
}

/// Resuelve las credenciales (SOPS, gopass o entorno) y construye el modelo.
pub fn build_model(config: &Config, env: &Env, runner: &dyn CommandRunner) -> Result<BuiltModel, ModelError> {
    let credentials =
        resolve_credentials(config, env, runner).map_err(|error| ModelError::Credentials(error.to_string()))?;
    build_traced(config, &credentials, Some(&std::env::temp_dir()))
}
