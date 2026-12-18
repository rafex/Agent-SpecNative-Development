//! Configuración del agente: `agent.toml` global y del proyecto, más variables de entorno.
//!
//! Precedencia: entorno > proyecto > global. Los campos `model` y `api_base` vacíos del
//! proyecto son marcadores de ejemplo y no ocultan el valor global.

use std::path::{Path, PathBuf};

use toml::{Table, Value};

use crate::env::Env;
use crate::mcp::{McpRuntime, find_local_mcp};

pub const DEFAULT_SOPS_FILE: &str = ".specnative/agent.secrets.yaml";
pub const DEFAULT_GOPASS_FILE: &str = ".specnative/agent.gopass.toml";

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("{0}")]
    Invalid(String),
    #[error("no se pudo leer {path}: {message}")]
    Read { path: PathBuf, message: String },
}

fn invalid(message: impl Into<String>) -> ConfigError {
    ConfigError::Invalid(message.into())
}

/// Dónde se guardan las credenciales.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SecretsBackend {
    #[default]
    Auto,
    None,
    Sops,
    Gopass,
}

impl SecretsBackend {
    pub fn parse(value: &str) -> Result<Self, ConfigError> {
        match value {
            "auto" => Ok(Self::Auto),
            "none" => Ok(Self::None),
            "sops" => Ok(Self::Sops),
            "gopass" => Ok(Self::Gopass),
            other => Err(invalid(format!("Backend de secretos inválido: {other}"))),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::None => "none",
            Self::Sops => "sops",
            Self::Gopass => "gopass",
        }
    }
}

/// Nivel de servicio de Groq.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceTier {
    Auto,
    OnDemand,
    Flex,
    Performance,
}

impl ServiceTier {
    fn parse(value: &str) -> Result<Self, ConfigError> {
        match value {
            "auto" => Ok(Self::Auto),
            "on_demand" => Ok(Self::OnDemand),
            "flex" => Ok(Self::Flex),
            "performance" => Ok(Self::Performance),
            _ => Err(invalid("[agent].service_tier debe ser auto, on_demand, flex o performance")),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::OnDemand => "on_demand",
            Self::Flex => "flex",
            Self::Performance => "performance",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub repo: PathBuf,
    pub model: String,
    pub api_base: Option<String>,
    pub api_key_env: String,
    pub question_mode: String,
    pub history: bool,
    pub max_steps: usize,
    /// MCP indicado explícitamente (python y script siempre juntos).
    pub mcp: Option<McpRuntime>,
    pub reasoning_effort: Option<String>,
    pub secrets_backend: SecretsBackend,
    pub secrets_file: PathBuf,
    pub gopass_file: PathBuf,
    pub embedding_model: Option<String>,
    pub embedding_api_base: Option<String>,
    /// Texto que se antepone a cada consulta antes de vectorizarla (algunos modelos, como
    /// Qwen3-Embedding, esperan una instrucción); los documentos se vectorizan sin él.
    pub embedding_query_prefix: Option<String>,
    /// El endpoint de embeddings no pide credencial (un llama.cpp local, por ejemplo): no se
    /// busca ninguna y las peticiones van sin cabecera `Authorization`.
    pub embedding_no_api_key: bool,
    pub embedding_api_key_env: Option<String>,
    pub service_tier: Option<ServiceTier>,
    /// `[agent].enable_thinking`: sin definir no se envía nada al proveedor.
    pub enable_thinking: Option<bool>,
}

/// Parámetros de la línea de comandos que prevalecen sobre los archivos.
#[derive(Debug, Clone, Default)]
pub struct LoadOptions {
    pub config_path: Option<PathBuf>,
    pub question_mode: Option<String>,
    pub mcp_python: Option<PathBuf>,
    pub mcp_script: Option<PathBuf>,
    pub secrets_backend: Option<SecretsBackend>,
    pub secrets_file: Option<PathBuf>,
    pub gopass_file: Option<PathBuf>,
    /// `--embedding-no-api-key`: fuerza `embedding_no_api_key`.
    pub embedding_no_api_key: bool,
}

/// Esfuerzo de razonamiento efectivo: el configurado o `low` para la familia GPT-OSS.
pub fn effective_reasoning_effort(config: &Config, model: Option<&str>) -> Option<String> {
    if let Some(effort) = &config.reasoning_effort {
        return Some(effort.clone());
    }
    let model = model.unwrap_or(&config.model).trim().to_lowercase();
    (model.starts_with("openai/gpt-oss-") || model.starts_with("gpt-oss-")).then(|| "low".into())
}

fn read_toml(path: &Path) -> Result<Table, ConfigError> {
    if !path.is_file() {
        return Ok(Table::new());
    }
    let text = std::fs::read_to_string(path)
        .map_err(|e| ConfigError::Read { path: path.to_path_buf(), message: e.to_string() })?;
    text.parse::<Table>().map_err(|e| ConfigError::Read { path: path.to_path_buf(), message: e.to_string() })
}

fn table<'a>(raw: &'a Table, name: &str) -> Result<Option<&'a Table>, ConfigError> {
    match raw.get(name) {
        None => Ok(None),
        Some(Value::Table(table)) => Ok(Some(table)),
        Some(_) => Err(invalid(format!("[{name}] debe ser una tabla"))),
    }
}

fn is_truthy(value: &Value) -> bool {
    match value {
        Value::String(s) => !s.is_empty(),
        Value::Integer(i) => *i != 0,
        Value::Boolean(b) => *b,
        _ => true,
    }
}

/// Texto opcional: la variable de entorno (si no está vacía) o el valor TOML.
fn text_setting(env: &Env, variable: &str, agent: &Table, key: &str) -> Result<Option<String>, ConfigError> {
    if let Some(value) = env.get(variable) {
        return Ok(Some(value.to_string()));
    }
    match agent.get(key) {
        None => Ok(None),
        Some(value) if !is_truthy(value) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(invalid(format!("[agent].{key} debe ser texto"))),
    }
}

/// Booleano opcional: la variable de entorno (si no está vacía) o el valor TOML. Un valor que no
/// se entiende es un error, para no confundir «no definido» con «desactivado».
fn optional_bool(env: &Env, variable: &str, agent: &Table, key: &str) -> Result<Option<bool>, ConfigError> {
    let parse = |text: &str| match text.trim().to_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(true),
        "0" | "false" | "no" | "off" => Ok(false),
        _ => Err(invalid(format!("{key} debe ser true o false"))),
    };
    if let Some(value) = env.get(variable) {
        return parse(value).map(Some);
    }
    match agent.get(key) {
        None => Ok(None),
        Some(Value::Boolean(flag)) => Ok(Some(*flag)),
        Some(Value::String(text)) if text.trim().is_empty() => Ok(None),
        Some(Value::String(text)) => parse(text).map(Some),
        Some(_) => Err(invalid(format!("[agent].{key} debe ser booleano"))),
    }
}

fn non_empty(value: Option<String>) -> Option<String> {
    value.map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

fn absolute(repo: &Path, path: PathBuf) -> PathBuf {
    if path.is_absolute() { path } else { repo.join(path) }
}

/// Carga la configuración efectiva de `repo`.
pub fn load_config(repo: &Path, options: &LoadOptions, env: &Env) -> Result<Config, ConfigError> {
    let path = options.config_path.clone().unwrap_or_else(|| repo.join(".specnative").join("agent.toml"));
    let global_raw = read_toml(&env.global_agent_config_file())?;
    let raw = read_toml(&path)?;

    let mut agent = table(&global_raw, "agent")?.cloned().unwrap_or_default();
    for (key, value) in table(&raw, "agent")?.cloned().unwrap_or_default() {
        if (key != "model" && key != "api_base") || is_truthy(&value) {
            agent.insert(key, value);
        }
    }
    let mcp = table(&raw, "mcp")?.cloned().unwrap_or_default();
    let secrets = table(&raw, "secrets")?.cloned().unwrap_or_default();

    let mcp_configurable = find_local_mcp(repo).is_none();
    let from_file =
        |key: &str| mcp_configurable.then(|| mcp.get(key).and_then(Value::as_str).map(PathBuf::from)).flatten();
    let python = options.mcp_python.clone().or_else(|| from_file("python"));
    let script = options.mcp_script.clone().or_else(|| from_file("script"));
    let mcp_runtime = match (python, script) {
        (None, None) => None,
        (Some(python), Some(script)) => {
            Some(McpRuntime { python: absolute(repo, python), script: absolute(repo, script) })
        }
        _ => return Err(invalid("la configuración MCP debe incluir python y script juntos")),
    };

    let backend = match options.secrets_backend {
        Some(backend) => backend,
        None => match secrets.get("backend") {
            None => SecretsBackend::Auto,
            Some(Value::String(name)) => SecretsBackend::parse(name)?,
            Some(other) => return Err(invalid(format!("Backend de secretos inválido: {other}"))),
        },
    };
    let secrets_file = absolute(
        repo,
        options
            .secrets_file
            .clone()
            .or_else(|| secrets.get("file").and_then(Value::as_str).map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from(DEFAULT_SOPS_FILE)),
    );
    let gopass_file = absolute(
        repo,
        options
            .gopass_file
            .clone()
            .or_else(|| secrets.get("gopass_file").and_then(Value::as_str).map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from(DEFAULT_GOPASS_FILE)),
    );

    let reasoning_effort =
        non_empty(text_setting(env, "SPECNATIVE_AGENT_REASONING_EFFORT", &agent, "reasoning_effort")?);
    let embedding_model = non_empty(text_setting(env, "SPECNATIVE_AGENT_EMBEDDING_MODEL", &agent, "embedding_model")?);
    let embedding_api_base =
        non_empty(text_setting(env, "SPECNATIVE_AGENT_EMBEDDING_API_BASE", &agent, "embedding_api_base")?);
    let embedding_api_key_env =
        non_empty(text_setting(env, "SPECNATIVE_AGENT_EMBEDDING_API_KEY_ENV", &agent, "embedding_api_key_env")?);
    let embedding_no_api_key = options.embedding_no_api_key
        || optional_bool(env, "SPECNATIVE_AGENT_EMBEDDING_NO_API_KEY", &agent, "embedding_no_api_key")?
            .unwrap_or(false);
    let embedding_query_prefix =
        non_empty(text_setting(env, "SPECNATIVE_AGENT_EMBEDDING_QUERY_PREFIX", &agent, "embedding_query_prefix")?);
    let service_tier = non_empty(text_setting(env, "SPECNATIVE_AGENT_SERVICE_TIER", &agent, "service_tier")?)
        .map(|tier| ServiceTier::parse(&tier.to_lowercase()))
        .transpose()?;

    let enable_thinking = optional_bool(env, "SPECNATIVE_AGENT_ENABLE_THINKING", &agent, "enable_thinking")?;

    let model = match env.get_raw("SPECNATIVE_AGENT_MODEL") {
        Some(value) => value.to_string(),
        None => match agent.get("model") {
            None => String::new(),
            Some(Value::String(text)) => text.clone(),
            Some(_) => return Err(invalid("[agent].model debe ser texto")),
        },
    };
    let api_base = non_empty(text_setting(env, "SPECNATIVE_AGENT_API_BASE", &agent, "api_base")?);

    let api_key_env = match agent.get("api_key_env") {
        None => "OPENAI_API_KEY".to_string(),
        Some(Value::String(name)) => name.clone(),
        Some(_) => return Err(invalid("[agent].api_key_env debe ser texto")),
    };
    let question_mode = match (&options.question_mode, env.get_raw("SPECNATIVE_AGENT_QUESTION_MODE")) {
        (Some(mode), _) if !mode.is_empty() => mode.clone(),
        (_, Some(mode)) if !mode.is_empty() => mode.to_string(),
        _ => agent.get("question_mode").and_then(Value::as_str).unwrap_or("single").to_string(),
    };
    let history_text = match env.get_raw("SPECNATIVE_AGENT_HISTORY") {
        Some(value) => value.to_string(),
        None => match agent.get("history") {
            None => "true".into(),
            Some(Value::Boolean(flag)) => flag.to_string(),
            Some(Value::String(text)) => text.clone(),
            Some(Value::Integer(number)) => number.to_string(),
            Some(_) => return Err(invalid("[agent].history debe ser booleano")),
        },
    };
    let history = matches!(history_text.to_lowercase().as_str(), "1" | "true" | "yes" | "on");
    let max_steps = match agent.get("max_steps") {
        None => 12,
        Some(Value::Integer(steps)) if *steps > 0 => {
            usize::try_from(*steps).map_err(|_| invalid("[agent].max_steps es demasiado grande"))?
        }
        Some(_) => return Err(invalid("[agent].max_steps debe ser un entero positivo")),
    };

    Ok(Config {
        repo: repo.to_path_buf(),
        model: model.trim().to_string(),
        api_base,
        api_key_env,
        question_mode,
        history,
        max_steps,
        mcp: mcp_runtime,
        reasoning_effort,
        secrets_backend: backend,
        secrets_file,
        gopass_file,
        embedding_model,
        embedding_api_base,
        embedding_query_prefix,
        embedding_no_api_key,
        embedding_api_key_env,
        service_tier,
        enable_thinking,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(home: &Path) -> Env {
        Env::with_home(home.join("home"))
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn load(dir: &Path, text: &str, env: &Env) -> Result<Config, ConfigError> {
        let file = dir.join("agent.toml");
        write(&file, text);
        load_config(dir, &LoadOptions { config_path: Some(file), ..LoadOptions::default() }, env)
    }

    #[test]
    fn external_mcp_paths_override_local_config() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("agent.toml");
        write(&file, "[mcp]\npython = \"local/python\"\nscript = \"local/mcp.py\"\n");
        let options = LoadOptions {
            config_path: Some(file),
            mcp_python: Some("external/python".into()),
            mcp_script: Some("external/mcp.py".into()),
            ..LoadOptions::default()
        };
        let config = load_config(tmp.path(), &options, &env(tmp.path())).unwrap();
        let mcp = config.mcp.unwrap();
        assert_eq!(mcp.python, tmp.path().join("external/python"));
        assert_eq!(mcp.script, tmp.path().join("external/mcp.py"));
    }

    #[test]
    fn default_mcp_is_discovered_and_history_is_on() {
        let tmp = tempfile::tempdir().unwrap();
        let config = load_config(tmp.path(), &LoadOptions::default(), &env(tmp.path())).unwrap();
        assert!(config.mcp.is_none());
        assert!(config.history);
        assert_eq!(config.max_steps, 12);
        assert_eq!(config.api_key_env, "OPENAI_API_KEY");
        assert_eq!(config.secrets_backend, SecretsBackend::Auto);
    }

    #[test]
    fn partial_mcp_configuration_is_rejected() {
        let tmp = tempfile::tempdir().unwrap();
        let error = load(tmp.path(), "[mcp]\npython = \"local/python\"\n", &env(tmp.path())).unwrap_err();
        assert!(error.to_string().contains("juntos"));
    }

    #[test]
    fn local_mcp_takes_precedence_over_legacy_config() {
        let tmp = tempfile::tempdir().unwrap();
        write(&tmp.path().join(".specnative/specnative_mcp.py"), "# local\n");
        let config =
            load(tmp.path(), "[mcp]\npython = \"legacy/python\"\nscript = \"legacy/mcp.py\"\n", &env(tmp.path()))
                .unwrap();
        assert!(config.mcp.is_none());
    }

    #[test]
    fn reasoning_effort_uses_toml_unless_environment_overrides() {
        let tmp = tempfile::tempdir().unwrap();
        let text = "[agent]\nreasoning_effort = \"medium\"\n";
        assert_eq!(load(tmp.path(), text, &env(tmp.path())).unwrap().reasoning_effort.as_deref(), Some("medium"));
        let overridden = env(tmp.path()).set("SPECNATIVE_AGENT_REASONING_EFFORT", "low");
        assert_eq!(load(tmp.path(), text, &overridden).unwrap().reasoning_effort.as_deref(), Some("low"));
    }

    #[test]
    fn effective_reasoning_effort_defaults_low_for_gpt_oss_only() {
        let tmp = tempfile::tempdir().unwrap();
        let config = load_config(tmp.path(), &LoadOptions::default(), &env(tmp.path())).unwrap();
        assert_eq!(effective_reasoning_effort(&config, Some("openai/gpt-oss-120b")).as_deref(), Some("low"));
        assert_eq!(effective_reasoning_effort(&config, Some("gpt-oss-20b")).as_deref(), Some("low"));
        assert_eq!(effective_reasoning_effort(&config, Some("other-model")), None);
        let high = load(tmp.path(), "[agent]\nreasoning_effort = \"high\"\n", &env(tmp.path())).unwrap();
        assert_eq!(effective_reasoning_effort(&high, Some("openai/gpt-oss-120b")).as_deref(), Some("high"));
    }

    #[test]
    fn reasoning_effort_must_be_a_string_in_toml() {
        let tmp = tempfile::tempdir().unwrap();
        let error = load(tmp.path(), "[agent]\nreasoning_effort = 2\n", &env(tmp.path())).unwrap_err();
        assert!(error.to_string().contains("reasoning_effort"));
    }

    #[test]
    fn embedding_settings_use_environment_precedence() {
        let tmp = tempfile::tempdir().unwrap();
        let text = "[agent]\nembedding_model = \"provider-embed\"\nembedding_api_base = \"https://embed.example/v1\"\nembedding_api_key_env = \"EMBED_KEY\"\nservice_tier = \"flex\"\n";
        let config = load(tmp.path(), text, &env(tmp.path())).unwrap();
        assert_eq!(config.embedding_model.as_deref(), Some("provider-embed"));
        assert_eq!(config.embedding_api_base.as_deref(), Some("https://embed.example/v1"));
        assert_eq!(config.embedding_api_key_env.as_deref(), Some("EMBED_KEY"));
        assert_eq!(config.service_tier, Some(ServiceTier::Flex));
        let overridden = env(tmp.path())
            .set("SPECNATIVE_AGENT_EMBEDDING_MODEL", "env-embed")
            .set("SPECNATIVE_AGENT_SERVICE_TIER", "performance");
        let config = load(tmp.path(), text, &overridden).unwrap();
        assert_eq!(config.embedding_model.as_deref(), Some("env-embed"));
        assert_eq!(config.service_tier, Some(ServiceTier::Performance));
    }

    #[test]
    fn embedding_no_api_key_comes_from_the_file_the_variable_or_the_option() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(!load(tmp.path(), "[agent]\n", &env(tmp.path())).unwrap().embedding_no_api_key);
        assert!(
            load(tmp.path(), "[agent]\nembedding_no_api_key = true\n", &env(tmp.path())).unwrap().embedding_no_api_key
        );
        let from_env = env(tmp.path()).set("SPECNATIVE_AGENT_EMBEDDING_NO_API_KEY", "yes");
        assert!(load(tmp.path(), "[agent]\n", &from_env).unwrap().embedding_no_api_key);
        let error = load(tmp.path(), "[agent]\nembedding_no_api_key = \"a veces\"\n", &env(tmp.path())).unwrap_err();
        assert!(error.to_string().contains("embedding_no_api_key"), "{error}");
        let options = LoadOptions { embedding_no_api_key: true, ..LoadOptions::default() };
        assert!(load_config(tmp.path(), &options, &env(tmp.path())).unwrap().embedding_no_api_key);
    }

    #[test]
    fn enable_thinking_is_unset_by_default_and_reads_toml_and_env() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(load(tmp.path(), "[agent]\n", &env(tmp.path())).unwrap().enable_thinking, None);
        let off = load(tmp.path(), "[agent]\nenable_thinking = false\n", &env(tmp.path())).unwrap();
        assert_eq!(off.enable_thinking, Some(false));
        let from_env = env(tmp.path()).set("SPECNATIVE_AGENT_ENABLE_THINKING", "true");
        assert_eq!(
            load(tmp.path(), "[agent]\nenable_thinking = false\n", &from_env).unwrap().enable_thinking,
            Some(true)
        );
        let error = load(tmp.path(), "[agent]\nenable_thinking = \"quizás\"\n", &env(tmp.path())).unwrap_err();
        assert!(error.to_string().contains("enable_thinking"));
    }

    #[test]
    fn service_tier_rejects_unknown_values() {
        let tmp = tempfile::tempdir().unwrap();
        let error = load(tmp.path(), "[agent]\nservice_tier = \"unknown\"\n", &env(tmp.path())).unwrap_err();
        assert!(error.to_string().contains("service_tier"));
    }

    #[test]
    fn project_overrides_global_but_empty_placeholders_do_not() {
        let tmp = tempfile::tempdir().unwrap();
        let env = env(tmp.path());
        write(
            &env.global_agent_config_file(),
            "[agent]\nmodel = \"global-model\"\napi_base = \"https://global\"\nmax_steps = 5\n",
        );
        let config = load(tmp.path(), "[agent]\nmodel = \"\"\napi_base = \"\"\nmax_steps = 7\n", &env).unwrap();
        assert_eq!(config.model, "global-model");
        assert_eq!(config.api_base.as_deref(), Some("https://global"));
        assert_eq!(config.max_steps, 7);
        let config = load(tmp.path(), "[agent]\nmodel = \"project-model\"\n", &env).unwrap();
        assert_eq!(config.model, "project-model");
    }

    #[test]
    fn environment_model_and_endpoint_win() {
        let tmp = tempfile::tempdir().unwrap();
        let env =
            env(tmp.path()).set("SPECNATIVE_AGENT_MODEL", "env-model").set("SPECNATIVE_AGENT_API_BASE", "https://env");
        let config = load(tmp.path(), "[agent]\nmodel = \"file-model\"\n", &env).unwrap();
        assert_eq!(config.model, "env-model");
        assert_eq!(config.api_base.as_deref(), Some("https://env"));
    }

    #[test]
    fn history_flag_follows_environment_and_toml() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(!load(tmp.path(), "[agent]\nhistory = false\n", &env(tmp.path())).unwrap().history);
        let off = env(tmp.path()).set("SPECNATIVE_AGENT_HISTORY", "off");
        assert!(!load(tmp.path(), "", &off).unwrap().history);
        let on = env(tmp.path()).set("SPECNATIVE_AGENT_HISTORY", "YES");
        assert!(load(tmp.path(), "[agent]\nhistory = false\n", &on).unwrap().history);
    }

    #[test]
    fn invalid_backend_is_rejected_and_paths_are_resolved_in_the_repo() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(load(tmp.path(), "[secrets]\nbackend = \"vault\"\n", &env(tmp.path())).is_err());
        let config =
            load(tmp.path(), "[secrets]\nbackend = \"sops\"\nfile = \"s/secrets.yaml\"\n", &env(tmp.path())).unwrap();
        assert_eq!(config.secrets_backend, SecretsBackend::Sops);
        assert_eq!(config.secrets_file, tmp.path().join("s/secrets.yaml"));
        assert_eq!(config.gopass_file, tmp.path().join(DEFAULT_GOPASS_FILE));
    }
}
