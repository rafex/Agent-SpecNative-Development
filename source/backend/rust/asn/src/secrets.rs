//! Resolución de credenciales del modelo: SOPS/age, gopass o entorno.
//!
//! Los diagnósticos nunca incluyen valores secretos. SOPS descifra sólo en memoria.

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::config::{Config, DEFAULT_GOPASS_FILE, DEFAULT_SOPS_FILE, SecretsBackend};
use crate::env::Env;
use crate::process::{Cmd, CommandRunner};

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct SecretResolutionError(pub String);

fn fail<T>(message: impl Into<String>) -> Result<T, SecretResolutionError> {
    Err(SecretResolutionError(message.into()))
}

/// Credenciales resueltas. `Debug` oculta la API key.
#[derive(Clone, PartialEq, Eq)]
pub struct ResolvedCredentials {
    pub model: String,
    pub api_base: Option<String>,
    pub api_key: Option<String>,
}

impl std::fmt::Debug for ResolvedCredentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResolvedCredentials")
            .field("model", &self.model)
            .field("api_base", &self.api_base)
            .field("api_key", &self.api_key.as_ref().map(|_| "***"))
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Provider {
    Sops,
    Gopass,
    GlobalSops,
    None,
}

fn string_field(
    value: Option<&Value>,
    name: &str,
    source: &str,
    required: bool,
) -> Result<Option<String>, SecretResolutionError> {
    match value {
        None | Some(Value::Null) if required => fail(format!("{source} no contiene {name}.")),
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if required && text.is_empty() => fail(format!("{source} contiene {name} vacío.")),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => fail(format!("{source}: {name} debe ser texto.")),
    }
}

fn run_secret_command(
    runner: &dyn CommandRunner,
    program: &str,
    args: Vec<String>,
    repo: &Path,
    missing: &str,
    failure: &str,
    env: Vec<(String, String)>,
) -> Result<String, SecretResolutionError> {
    let Some(executable) = runner.which(program) else {
        return fail(missing);
    };
    let cmd = Cmd { program: executable, args, cwd: Some(repo.to_path_buf()), input: None, env };
    match runner.run(&cmd) {
        Ok(outcome) if outcome.success => Ok(outcome.stdout),
        _ => fail(failure),
    }
}

fn sops_environment(env: &Env) -> Vec<(String, String)> {
    let identity = env.age_identity_file();
    if identity.is_file() {
        vec![("SOPS_AGE_KEY_FILE".into(), identity.to_string_lossy().into_owned())]
    } else {
        Vec::new()
    }
}

fn read_sops(
    path: &Path,
    repo: &Path,
    env: &Env,
    runner: &dyn CommandRunner,
) -> Result<serde_json::Map<String, Value>, SecretResolutionError> {
    if !path.is_file() {
        return fail(format!("No existe el archivo SOPS configurado: {}", path.display()));
    }
    let output = run_secret_command(
        runner,
        "sops",
        ["decrypt", "--input-type", "yaml", "--output-type", "json"]
            .into_iter()
            .map(String::from)
            .chain([path.to_string_lossy().into_owned()])
            .collect(),
        repo,
        "No se encontró `sops`; instala SOPS para usar el backend cifrado.",
        "SOPS no pudo descifrar el archivo de credenciales.",
        sops_environment(env),
    )?;
    match serde_json::from_str::<Value>(&output) {
        Ok(Value::Object(map)) => Ok(map),
        Ok(_) => fail("El archivo SOPS debe contener un objeto."),
        Err(_) => fail("SOPS devolvió una configuración inválida."),
    }
}

fn read_gopass(
    path: &Path,
    repo: &Path,
    runner: &dyn CommandRunner,
) -> Result<serde_json::Map<String, Value>, SecretResolutionError> {
    if !path.is_file() {
        return fail(format!("No existe el archivo de referencias gopass: {}", path.display()));
    }
    let parsed = std::fs::read_to_string(path).ok().and_then(|text| text.parse::<toml::Table>().ok());
    let Some(parsed) = parsed else {
        return fail("El archivo de referencias gopass es inválido.");
    };
    let Some(references) = parsed.get("references").and_then(toml::Value::as_table) else {
        return fail(format!("{}: falta la tabla [references].", path.display()));
    };
    let mut resolved = serde_json::Map::new();
    for name in ["model", "api_base", "api_key"] {
        let Some(reference) = references.get(name) else { continue };
        let Some(reference) = reference.as_str().map(str::trim).filter(|r| !r.is_empty()) else {
            return fail(format!("{}: la referencia {name} es inválida.", path.display()));
        };
        let output = run_secret_command(
            runner,
            "gopass",
            ["show", "--password-only", reference].map(String::from).to_vec(),
            repo,
            "No se encontró `gopass`; instala gopass para usar este backend.",
            &format!("gopass no pudo leer la referencia {reference}."),
            Vec::new(),
        )?;
        let value = output.trim_end_matches(['\r', '\n']).to_string();
        if value.is_empty() {
            return fail(format!("La referencia gopass {reference} está vacía."));
        }
        resolved.insert(name.into(), Value::String(value));
    }
    Ok(resolved)
}

fn project_files(config: &Config) -> (PathBuf, PathBuf) {
    let sops = if config.secrets_file.as_os_str().is_empty() {
        config.repo.join(DEFAULT_SOPS_FILE)
    } else {
        config.secrets_file.clone()
    };
    let gopass = if config.gopass_file.as_os_str().is_empty() {
        config.repo.join(DEFAULT_GOPASS_FILE)
    } else {
        config.gopass_file.clone()
    };
    (sops, gopass)
}

fn provider_for(config: &Config, env: &Env) -> Provider {
    match config.secrets_backend {
        SecretsBackend::Sops => Provider::Sops,
        SecretsBackend::Gopass => Provider::Gopass,
        SecretsBackend::None => Provider::None,
        SecretsBackend::Auto => {
            let (sops, gopass) = project_files(config);
            if sops.is_file() {
                Provider::Sops
            } else if gopass.is_file() {
                Provider::Gopass
            } else if env.global_sops_file().is_file() {
                Provider::GlobalSops
            } else {
                Provider::None
            }
        }
    }
}

fn provider_name(provider: Provider) -> &'static str {
    match provider {
        Provider::Sops => "sops",
        Provider::Gopass => "gopass",
        Provider::GlobalSops => "global_sops",
        Provider::None => "none",
    }
}

/// Resuelve modelo, endpoint y API key sin exponer secretos en los diagnósticos.
pub fn resolve_credentials(
    config: &Config,
    env: &Env,
    runner: &dyn CommandRunner,
) -> Result<ResolvedCredentials, SecretResolutionError> {
    let provider = provider_for(config, env);
    let (sops_file, gopass_file) = project_files(config);
    let values = match provider {
        Provider::Sops => read_sops(&sops_file, &config.repo, env, runner)?,
        Provider::Gopass => read_gopass(&gopass_file, &config.repo, runner)?,
        Provider::GlobalSops => read_sops(&env.global_sops_file(), &config.repo, env, runner)?,
        Provider::None => serde_json::Map::new(),
    };
    let source = provider_name(provider);

    // Modelo y endpoint son configuración ordinaria: ganan el entorno y los TOML. Los valores
    // heredados del archivo cifrado sólo completan lo que falte.
    let model = if config.model.is_empty() {
        string_field(values.get("model"), "model", source, false)?.unwrap_or_default()
    } else {
        config.model.clone()
    };
    let api_base = match &config.api_base {
        Some(base) => Some(base.clone()),
        None => string_field(values.get("api_base"), "api_base", source, false)?,
    }
    .filter(|base| !base.is_empty());
    let api_key = if provider == Provider::None {
        env.get(&config.api_key_env).map(String::from)
    } else {
        string_field(values.get("api_key"), "api_key", source, true)?
    };
    Ok(ResolvedCredentials { model, api_base, api_key })
}

/// Nombres de lo que falta para poder llamar al modelo.
pub fn missing_credential_names(config: &Config, credentials: &ResolvedCredentials) -> Vec<String> {
    let mut missing = Vec::new();
    if credentials.model.trim().is_empty() {
        missing.push("SPECNATIVE_AGENT_MODEL".to_string());
    }
    if credentials.api_key.as_deref().is_none_or(|key| key.trim().is_empty()) {
        missing.push(config.api_key_env.clone());
    }
    missing
}

pub fn credential_setup_message(missing: &[String], api_key_env: &str) -> String {
    format!(
        "Faltan credenciales ASN: {}. Puedes exportarlas en el entorno del usuario/sistema \
         (SPECNATIVE_AGENT_MODEL y {api_key_env}; SPECNATIVE_AGENT_API_BASE es opcional), \
         o ejecutar `asn --auth` para guardar modelo y endpoint en TOML y cifrar la API key con SOPS/age. \
         Para credenciales de un proyecto usa `asn --auth --repo <ruta>`.",
        missing.join(", ")
    )
}

#[cfg(test)]
pub(crate) mod testing {
    use std::path::PathBuf;
    use std::sync::Mutex;

    use crate::process::{Cmd, CommandRunner, Outcome};

    type Handler = Box<dyn Fn(&Cmd) -> Outcome + Send + Sync>;

    /// Ejecutor falso: registra las órdenes y responde con un manejador.
    pub struct FakeRunner {
        pub missing: Vec<&'static str>,
        pub calls: Mutex<Vec<Cmd>>,
        handler: Handler,
    }

    impl FakeRunner {
        pub fn new(handler: impl Fn(&Cmd) -> Outcome + Send + Sync + 'static) -> Self {
            Self { missing: Vec::new(), calls: Mutex::default(), handler: Box::new(handler) }
        }

        pub fn ok(stdout: &str) -> Self {
            let stdout = stdout.to_string();
            Self::new(move |_| Outcome { success: true, stdout: stdout.clone() })
        }

        pub fn failing() -> Self {
            Self::new(|_| Outcome { success: false, stdout: String::new() })
        }

        pub fn without(mut self, name: &'static str) -> Self {
            self.missing.push(name);
            self
        }

        pub fn calls(&self) -> Vec<Cmd> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl CommandRunner for FakeRunner {
        fn which(&self, name: &str) -> Option<PathBuf> {
            (!self.missing.contains(&name)).then(|| PathBuf::from("/bin").join(name))
        }

        fn run(&self, cmd: &Cmd) -> std::io::Result<Outcome> {
            self.calls.lock().unwrap().push(cmd.clone());
            Ok((self.handler)(cmd))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::FakeRunner;
    use super::*;
    use crate::config::{LoadOptions, load_config};
    use crate::process::Outcome;

    struct Fixture {
        tmp: tempfile::TempDir,
        env: Env,
    }

    impl Fixture {
        fn new() -> Self {
            let tmp = tempfile::tempdir().unwrap();
            let env = Env::with_home(tmp.path().join("home"));
            Self { tmp, env }
        }

        fn repo(&self) -> PathBuf {
            self.tmp.path().join("repo")
        }

        fn write(&self, path: &Path, text: &str) {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }

        fn config(&self, options: LoadOptions) -> Config {
            std::fs::create_dir_all(self.repo()).unwrap();
            load_config(&self.repo(), &options, &self.env).unwrap()
        }
    }

    fn json(value: serde_json::Value) -> FakeRunner {
        FakeRunner::ok(&value.to_string())
    }

    #[test]
    fn environment_is_the_fallback_without_a_provider() {
        let mut fx = Fixture::new();
        fx.env = fx.env.clone().set("SPECNATIVE_AGENT_MODEL", "env-model").set("OPENAI_API_KEY", "env-key");
        let credentials =
            resolve_credentials(&fx.config(LoadOptions::default()), &fx.env, &FakeRunner::failing()).unwrap();
        assert_eq!(credentials.model, "env-model");
        assert_eq!(credentials.api_key.as_deref(), Some("env-key"));
    }

    #[test]
    fn environment_model_overrides_legacy_sops_model() {
        let mut fx = Fixture::new();
        fx.write(&fx.repo().join(".specnative/agent.secrets.yaml"), "encrypted");
        fx.env = fx.env.clone().set("SPECNATIVE_AGENT_MODEL", "env-model").set("OPENAI_API_KEY", "env-key");
        let runner =
            json(serde_json::json!({"model": "sops-model", "api_base": "https://sops", "api_key": "sops-key"}));
        let credentials = resolve_credentials(&fx.config(LoadOptions::default()), &fx.env, &runner).unwrap();
        assert_eq!(credentials.model, "env-model");
        assert_eq!(credentials.api_base.as_deref(), Some("https://sops"));
        assert_eq!(credentials.api_key.as_deref(), Some("sops-key"));
        let call = &runner.calls()[0];
        assert_eq!(call.program, PathBuf::from("/bin/sops"));
        assert_eq!(&call.args[..2], ["decrypt", "--input-type"]);
    }

    #[test]
    fn invalid_sops_does_not_fall_back_to_the_environment() {
        let mut fx = Fixture::new();
        fx.write(&fx.repo().join(".specnative/agent.secrets.yaml"), "invalid");
        fx.env = fx.env.clone().set("OPENAI_API_KEY", "env-key");
        let error =
            resolve_credentials(&fx.config(LoadOptions::default()), &fx.env, &FakeRunner::failing()).unwrap_err();
        assert!(error.to_string().contains("SOPS no pudo"));
    }

    #[test]
    fn missing_sops_binary_is_reported() {
        let fx = Fixture::new();
        fx.write(&fx.repo().join(".specnative/agent.secrets.yaml"), "x");
        let runner = FakeRunner::ok("{}").without("sops");
        let error = resolve_credentials(&fx.config(LoadOptions::default()), &fx.env, &runner).unwrap_err();
        assert!(error.to_string().contains("No se encontró `sops`"));
    }

    #[test]
    fn gopass_provider_reads_only_declared_references() {
        let fx = Fixture::new();
        fx.write(
            &fx.repo().join(".specnative/agent.gopass.toml"),
            "[references]\nmodel = \"specnative/demo/model\"\napi_key = \"specnative/demo/api-key\"\n",
        );
        let runner = FakeRunner::new(|cmd| Outcome {
            success: true,
            stdout: match cmd.args.last().unwrap().as_str() {
                "specnative/demo/model" => "gopass-model\n".into(),
                _ => "gopass-key\n".into(),
            },
        });
        let credentials = resolve_credentials(&fx.config(LoadOptions::default()), &fx.env, &runner).unwrap();
        assert_eq!(credentials.model, "gopass-model");
        assert_eq!(credentials.api_key.as_deref(), Some("gopass-key"));
        let calls = runner.calls();
        assert_eq!(calls.len(), 2);
        assert!(calls.iter().all(|c| c.args[..2] == ["show", "--password-only"]));
    }

    #[test]
    fn sops_is_autodetected_before_gopass() {
        let fx = Fixture::new();
        fx.write(&fx.repo().join(".specnative/agent.secrets.yaml"), "encrypted");
        fx.write(&fx.repo().join(".specnative/agent.gopass.toml"), "[references]\napi_key = \"wrong\"\n");
        let runner = json(serde_json::json!({"api_key": "sops-key"}));
        let credentials = resolve_credentials(&fx.config(LoadOptions::default()), &fx.env, &runner).unwrap();
        assert_eq!(credentials.api_key.as_deref(), Some("sops-key"));
    }

    #[test]
    fn global_sops_is_used_when_the_project_has_no_secret_file() {
        let mut fx = Fixture::new();
        fx.write(&fx.env.global_sops_file(), "encrypted");
        fx.env = fx.env.clone().set("SPECNATIVE_AGENT_MODEL", "env-model").set("OPENAI_API_KEY", "env-key");
        let runner = json(serde_json::json!({"model": "global-model", "api_key": "global-key"}));
        let credentials = resolve_credentials(&fx.config(LoadOptions::default()), &fx.env, &runner).unwrap();
        assert_eq!(credentials.model, "env-model");
        assert_eq!(credentials.api_key.as_deref(), Some("global-key"));
        assert_eq!(runner.calls()[0].args.last().unwrap(), &fx.env.global_sops_file().to_string_lossy());
    }

    #[test]
    fn sops_decryption_uses_the_asn_age_identity_when_present() {
        let fx = Fixture::new();
        fx.write(&fx.repo().join(".specnative/agent.secrets.yaml"), "encrypted");
        fx.write(&fx.env.age_identity_file(), "AGE-SECRET-KEY-test");
        let runner = json(serde_json::json!({"model": "model", "api_key": "key"}));
        resolve_credentials(&fx.config(LoadOptions::default()), &fx.env, &runner).unwrap();
        let call = &runner.calls()[0];
        assert!(
            call.env.contains(&(
                "SOPS_AGE_KEY_FILE".to_string(),
                fx.env.age_identity_file().to_string_lossy().into_owned()
            ))
        );
    }

    #[test]
    fn project_secrets_take_precedence_over_global_sops() {
        let fx = Fixture::new();
        fx.write(&fx.repo().join(".specnative/agent.secrets.yaml"), "project");
        fx.write(&fx.env.global_sops_file(), "global");
        let runner = json(serde_json::json!({"model": "project-model", "api_key": "project-key"}));
        let credentials = resolve_credentials(&fx.config(LoadOptions::default()), &fx.env, &runner).unwrap();
        assert_eq!(credentials.model, "project-model");
        assert!(runner.calls()[0].args.last().unwrap().ends_with(".specnative/agent.secrets.yaml"));
    }

    #[test]
    fn none_backend_uses_the_environment_even_when_files_exist() {
        let mut fx = Fixture::new();
        fx.write(&fx.repo().join(".specnative/agent.secrets.yaml"), "encrypted");
        fx.env = fx.env.clone().set("OPENAI_API_KEY", "env-key");
        let config = fx.config(LoadOptions { secrets_backend: Some(SecretsBackend::None), ..LoadOptions::default() });
        let runner = FakeRunner::failing();
        assert_eq!(resolve_credentials(&config, &fx.env, &runner).unwrap().api_key.as_deref(), Some("env-key"));
        assert!(runner.calls().is_empty());
    }

    #[test]
    fn debug_output_never_shows_the_api_key() {
        let credentials =
            ResolvedCredentials { model: "m".into(), api_base: None, api_key: Some("super-secret".into()) };
        assert!(!format!("{credentials:?}").contains("super-secret"));
    }

    #[test]
    fn missing_names_and_message_guide_the_user() {
        let fx = Fixture::new();
        let config = fx.config(LoadOptions::default());
        let credentials = ResolvedCredentials { model: " ".into(), api_base: None, api_key: None };
        let missing = missing_credential_names(&config, &credentials);
        assert_eq!(missing, ["SPECNATIVE_AGENT_MODEL", "OPENAI_API_KEY"]);
        assert!(credential_setup_message(&missing, "OPENAI_API_KEY").contains("asn --auth"));
    }
}
