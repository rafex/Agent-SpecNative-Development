//! Línea de comandos de `asn`: orquesta configuración, credenciales, diagnósticos y la conversación.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use clap::{Args, Parser, Subcommand, ValueEnum};

use crate::config::{Config, LoadOptions, SecretsBackend, effective_reasoning_effort, load_config};
use crate::controller::{Controller, ControllerError, Terminal};
use crate::env::Env;
use crate::failure_log::{Failure, FailureLog};
use crate::embeddings::{HttpEmbedder, check_embeddings};
use crate::history::{History, NullHistory};
use crate::history_store::HistoryStore;
use crate::database::database_path;
use crate::mcp::{ProcessConnector, SpecNativeMcp, resolve_project_repo};
use crate::mcp::discovery::McpRuntime;
use crate::mcp_check::check_agent_mcp;
use crate::model::{ModelError, build_traced};
use crate::process::CommandRunner;
use crate::project_setup::{Client, setup_project};
use crate::provider_check::{check_provider, list_provider_models, prepare_request};
use crate::secret_setup::{InitOptions, Prompter, authenticate, initialize_secrets};
use crate::secrets::{ResolvedCredentials, credential_setup_message, missing_credential_names, resolve_credentials};

#[derive(Debug, Parser)]
#[command(name = "asn", version, about = "Piloto interactivo de definición SpecNative")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Command>,
    /// Repositorio destino (por defecto, cwd o su proyecto SpecNative).
    #[arg(long, global = true)]
    pub repo: Option<PathBuf>,
    /// Configura credenciales ASN cifradas con SOPS/age.
    #[arg(long, conflicts_with_all = ["test", "test_mcp", "test_embeddings"])]
    pub auth: bool,
    /// Valida URL, modelo y token con una petición corta.
    #[arg(long, conflicts_with_all = ["test_mcp", "test_embeddings"])]
    pub test: bool,
    /// Prueba el ciclo del agente con el catálogo MCP seguro real.
    #[arg(long, conflicts_with = "test_embeddings")]
    pub test_mcp: bool,
    /// Valida endpoint, modelo y credencial de embeddings.
    #[arg(long)]
    pub test_embeddings: bool,
    /// Valida el contexto antes de iniciar el modelo (`asn` siempre lo hace).
    #[arg(long)]
    pub preflight: bool,
    /// `true` en `specnative-agent`, que sólo valida con `--preflight`; lo fija el ejecutable.
    #[arg(skip)]
    pub optional_preflight: bool,
    #[arg(long, global = true)]
    pub initiative: Option<String>,
    #[arg(long, global = true)]
    pub config: Option<PathBuf>,
    #[arg(long, value_enum, global = true)]
    pub question_mode: Option<QuestionMode>,
    /// Python que ejecuta el MCP externo.
    #[arg(long, requires = "mcp_script", global = true)]
    pub mcp_python: Option<PathBuf>,
    /// Script del MCP externo.
    #[arg(long, requires = "mcp_python", global = true)]
    pub mcp_script: Option<PathBuf>,
    #[arg(long, value_enum, global = true)]
    pub secrets_backend: Option<BackendArg>,
    /// Archivo SOPS de credenciales.
    #[arg(long)]
    pub secrets_file: Option<PathBuf>,
    /// Archivo de referencias gopass.
    #[arg(long)]
    pub gopass_file: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum QuestionMode {
    Single,
    Batch,
}

impl QuestionMode {
    fn as_str(self) -> &'static str {
        match self {
            QuestionMode::Single => "single",
            QuestionMode::Batch => "batch",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum BackendArg {
    Auto,
    None,
    Sops,
    Gopass,
}

impl From<BackendArg> for SecretsBackend {
    fn from(value: BackendArg) -> Self {
        match value {
            BackendArg::Auto => SecretsBackend::Auto,
            BackendArg::None => SecretsBackend::None,
            BackendArg::Sops => SecretsBackend::Sops,
            BackendArg::Gopass => SecretsBackend::Gopass,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ClientArg {
    All,
    Codex,
    Claude,
    Opencode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum InitBackend {
    Sops,
    Gopass,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Instala la skill y registra los servidores MCP en los clientes de IA del proyecto.
    Setup {
        #[arg(long, value_enum, default_value = "all")]
        clients: ClientArg,
    },
    /// Administra el backend de secretos del proyecto.
    Secrets {
        #[command(subcommand)]
        action: SecretsAction,
    },
    /// Lista los modelos que ofrece el proveedor.
    Models,
    /// Historial local de llamadas y turnos.
    History {
        #[command(subcommand)]
        action: HistoryAction,
    },
    /// Índice de búsqueda del proyecto.
    Index {
        #[command(subcommand)]
        action: IndexAction,
    },
}

#[derive(Debug, Subcommand)]
pub enum SecretsAction {
    /// Crea las referencias o el archivo de secretos del proyecto.
    Init(InitArgs),
}

#[derive(Debug, Args)]
pub struct InitArgs {
    #[arg(long, value_enum)]
    pub backend: InitBackend,
    /// Prefijo de referencias para gopass.
    #[arg(long)]
    pub prefix: Option<String>,
    /// Archivo SOPS de credenciales.
    #[arg(long = "secrets-file", id = "init_secrets_file")]
    pub secrets_file: Option<PathBuf>,
    /// Archivo de referencias gopass.
    #[arg(long = "gopass-file", id = "init_gopass_file")]
    pub gopass_file: Option<PathBuf>,
}

#[derive(Debug, Subcommand)]
pub enum HistoryAction {
    List,
    Export {
        #[arg(long)]
        output: Option<PathBuf>,
    },
    Clear {
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum IndexAction {
    Build,
    Status,
    Search {
        query: String,
        #[arg(long, default_value_t = 5)]
        limit: usize,
    },
}

/// Lo que la CLI necesita del mundo exterior; en pruebas se reemplaza.
pub struct Context {
    pub env: Env,
    pub runner: Arc<dyn CommandRunner>,
    pub cwd: PathBuf,
    pub failures: Arc<FailureLog>,
    /// Historial inyectado (pruebas); `None` abre el SQLite del proyecto según la configuración.
    pub history: Option<Arc<dyn History>>,
}

fn resolved(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

/// Ejecuta la línea de comandos y devuelve el código de salida.
pub async fn run<T: Terminal>(
    cli: Cli,
    ctx: &Context,
    term: &mut T,
    prompter: &mut dyn Prompter,
) -> i32 {
    if cli.auth {
        return run_auth(&cli, ctx, term, prompter);
    }
    match &cli.command {
        Some(Command::Secrets { action: SecretsAction::Init(args) }) => {
            return run_secrets_init(&cli, args, ctx, term, prompter);
        }
        Some(Command::History { action }) => return crate::memory_commands::run_history(&cli, action, ctx, term),
        Some(Command::Index { action }) => return crate::memory_commands::run_index(&cli, action, ctx, term).await,
        Some(Command::Setup { clients }) => return run_setup(&cli, *clients, ctx, term),
        Some(Command::Models) | None => {}
    }
    let repo = cli.repo.as_deref().map_or_else(|| resolve_project_repo(&ctx.cwd), resolved);
    let options = LoadOptions {
        config_path: cli.config.clone(),
        question_mode: cli.question_mode.map(|m| m.as_str().to_owned()),
        mcp_python: cli.mcp_python.clone(),
        mcp_script: cli.mcp_script.clone(),
        secrets_backend: cli.secrets_backend.map(Into::into),
        secrets_file: cli.secrets_file.clone(),
        gopass_file: cli.gopass_file.clone(),
    };
    let config = match load_config(&repo, &options, &ctx.env) {
        Ok(config) => config,
        Err(error) => {
            term.say(&format!("Error de configuración ASN: {error}"));
            return 2;
        }
    };
    if cli.test_embeddings {
        return run_test_embeddings(ctx, term, &config).await;
    }
    let credentials = match resolve_credentials(&config, &ctx.env, ctx.runner.as_ref()) {
        Ok(credentials) => {
            let missing = missing_credential_names(&config, &credentials);
            if !missing.is_empty() {
                let message = credential_setup_message(&missing, &config.api_key_env);
                record(ctx, Failure::new("credentials", &std::io::Error::other(message.clone())).model(&config.model), &config, None);
                term.say(&message);
                return 2;
            }
            credentials
        }
        Err(error) => {
            record(ctx, Failure::new("credentials", &error).model(&config.model), &config, None);
            term.say(&format!("No se pudieron resolver las credenciales ASN: {error}"));
            term.say("Revisa el backend configurado o ejecuta `asn --auth` para configurarlo.");
            return 2;
        }
    };
    if cli.test {
        return run_test(ctx, term, &config, &credentials).await;
    }
    if cli.test_mcp {
        return run_test_mcp(ctx, term, &config, &credentials).await;
    }
    if matches!(cli.command, Some(Command::Models)) {
        return run_models(ctx, term, &config, &credentials).await;
    }
    run_conversation(&cli, ctx, term, config, credentials).await
}

fn record(ctx: &Context, failure: Failure<'_>, config: &Config, credentials: Option<&ResolvedCredentials>) {
    let endpoint = credentials.and_then(|c| c.api_base.as_deref()).or(config.api_base.as_deref());
    let effort = credentials.and_then(|c| effective_reasoning_effort(config, Some(&c.model)));
    ctx.failures.record(
        &failure
            .endpoint(endpoint)
            .api_key(credentials.and_then(|c| c.api_key.as_deref()))
            .reasoning_effort(effort.as_deref()),
    );
}

fn run_auth<T: Terminal>(cli: &Cli, ctx: &Context, term: &mut T, prompter: &mut dyn Prompter) -> i32 {
    if cli.command.is_some() {
        term.say("`--auth` no se combina con otro comando");
        return 2;
    }
    let project = cli.repo.as_deref();
    match authenticate(project, &ctx.env, prompter, ctx.runner.as_ref()) {
        Err(error) => {
            term.say(&format!("Error configurando autenticación ASN: {error}"));
            2
        }
        Ok((_, true)) => {
            term.say("Autenticación cancelada; no se modificó ningún archivo.");
            0
        }
        Ok((changed, false)) => {
            let scope = project.map_or_else(|| "tu usuario".to_owned(), |p| format!("el proyecto {}", resolved(p).display()));
            term.say(&format!("API key cifrada y configuración ASN actualizada para {scope}."));
            for path in changed {
                term.say(&format!("- {}", path.display()));
            }
            0
        }
    }
}

fn run_secrets_init<T: Terminal>(
    cli: &Cli,
    args: &InitArgs,
    ctx: &Context,
    term: &mut T,
    prompter: &mut dyn Prompter,
) -> i32 {
    let repo = cli.repo.as_deref().map_or_else(|| ctx.cwd.clone(), resolved);
    let backend = match args.backend {
        InitBackend::Sops => "sops",
        InitBackend::Gopass => "gopass",
    };
    let options = InitOptions {
        secrets_file: args.secrets_file.clone().or_else(|| cli.secrets_file.clone()),
        gopass_file: args.gopass_file.clone().or_else(|| cli.gopass_file.clone()),
        prefix: args.prefix.clone(),
    };
    match initialize_secrets(&repo, backend, &options, prompter, ctx.runner.as_ref()) {
        Err(error) => {
            term.say(&format!("Error configurando secretos ASN: {error}"));
            2
        }
        Ok((changed, instructions)) => {
            term.say(&format!("Backend de secretos `{backend}` configurado en {}.", repo.display()));
            for path in changed {
                term.say(&format!("- {}", path.strip_prefix(&repo).unwrap_or(&path).display()));
            }
            if !instructions.is_empty() {
                term.say("\nRegistra las referencias gopass con:");
                for instruction in instructions {
                    term.say(&format!("  {instruction}"));
                }
            }
            0
        }
    }
}

fn run_setup<T: Terminal>(cli: &Cli, clients: ClientArg, ctx: &Context, term: &mut T) -> i32 {
    let repo = cli.repo.as_deref().map_or_else(|| ctx.cwd.clone(), resolved);
    let selected: std::collections::BTreeSet<Client> = match clients {
        ClientArg::All => Client::ALL.into_iter().collect(),
        ClientArg::Codex => [Client::Codex].into(),
        ClientArg::Claude => [Client::Claude].into(),
        ClientArg::Opencode => [Client::OpenCode].into(),
    };
    match setup_project(&repo, &selected) {
        Err(error) => {
            term.say(&format!("Error configurando ASN: {error}"));
            2
        }
        Ok(changed) => {
            let names: Vec<&str> = selected.iter().map(|c| c.name()).collect();
            term.say(&format!("ASN configurado en {} para: {}.", repo.display(), names.join(", ")));
            if changed.is_empty() {
                term.say("La configuración ya estaba actualizada.");
            } else {
                term.say("Archivos creados o actualizados:");
                let root = resolved(&repo);
                for path in changed {
                    term.say(&format!("- {}", path.strip_prefix(&root).unwrap_or(&path).display()));
                }
            }
            0
        }
    }
}

async fn run_test<T: Terminal>(ctx: &Context, term: &mut T, config: &Config, credentials: &ResolvedCredentials) -> i32 {
    let effort = effective_reasoning_effort(config, Some(&credentials.model));
    // El resumen se muestra antes de enviar, para que se vea qué se manda mientras se espera.
    if let Ok(request) = prepare_request(credentials, effort.as_deref(), config.enable_thinking) {
        term.say(&request.summary);
    }
    match check_provider(credentials, effort.as_deref(), config.enable_thinking, None).await {
        Ok(result) => {
            term.say(&format!(
                "Proveedor validado: modelo `{}`, HTTP {}, respuesta: {}",
                result.model, result.status_code, result.response
            ));
            0
        }
        Err(error) => {
            record(ctx, Failure::new("provider_test", &error).model(&credentials.model), config, Some(credentials));
            term.say(&format!("Falló la validación del proveedor: {error}"));
            2
        }
    }
}

/// Credencial y URL del endpoint de embeddings: los propios si están configurados y, si no, los del chat.
///
/// `chat` es la credencial del chat ya resuelta, o `None` si todavía no se resolvió: sólo se pide
/// cuando hace falta, como en el piloto.
fn embedding_endpoint(
    ctx: &Context,
    config: &Config,
    chat: impl FnOnce() -> Option<ResolvedCredentials>,
) -> (Option<String>, Option<String>) {
    let override_var = config.embedding_api_key_env.as_deref().filter(|name| !name.is_empty());
    let mut key = override_var.and_then(|name| ctx.env.get(name)).map(str::to_owned);
    let needs_chat = (override_var.is_none() && key.is_none())
        || (config.embedding_api_base.is_none() && config.api_base.is_none());
    let resolved = if needs_chat { chat() } else { None };
    if override_var.is_none() {
        key = resolved.as_ref().and_then(|credentials| credentials.api_key.clone());
    }
    let base = config
        .embedding_api_base
        .clone()
        .or_else(|| resolved.as_ref().map_or_else(|| config.api_base.clone(), |credentials| credentials.api_base.clone()));
    (key, base)
}

async fn run_test_embeddings<T: Terminal>(ctx: &Context, term: &mut T, config: &Config) -> i32 {
    let (key, base) = embedding_endpoint(ctx, config, || resolve_credentials(config, &ctx.env, ctx.runner.as_ref()).ok());
    let result = match check_embeddings(key.as_deref(), config.embedding_model.as_deref(), base.as_deref()).await {
        Ok(result) => result,
        Err(error) => {
            term.say(&format!("Falló la validación de embeddings: {error}"));
            return 2;
        }
    };
    if config.history {
        let marked = HistoryStore::open(&database_path(&config.repo, "memory")).and_then(|store| {
            store.mark_embedding_profile_tested(config.embedding_model.as_deref().unwrap_or_default(), base.as_deref())
        });
        if let Err(error) = marked {
            term.say(&format!("Falló la validación de embeddings: {error}"));
            return 2;
        }
    }
    term.say(&format!(
        "Embeddings validados: modelo `{}`, endpoint {}, dimensión {}, duración {:.0} ms.",
        result.model, result.endpoint, result.dimension, result.elapsed_ms
    ));
    0
}

/// El historial de la sesión: el inyectado, el SQLite del proyecto o ninguno (`history = false`).
///
/// La búsqueda vectorial sólo se activa con un perfil de embeddings configurado y validado con
/// `asn --test-embeddings`; en cualquier otro caso queda desactivada y se explica por qué.
fn history_for<T: Terminal>(ctx: &Context, config: &Config, credentials: &ResolvedCredentials, term: &mut T) -> Arc<dyn History> {
    if let Some(injected) = &ctx.history {
        return injected.clone();
    }
    if !config.history {
        return Arc::new(NullHistory);
    }
    let store = match HistoryStore::open(&database_path(&config.repo, "memory")) {
        Ok(store) => store,
        Err(error) => {
            term.say(&format!("No se pudo abrir el historial ({error}); continúo sin memoria de conversaciones."));
            return Arc::new(NullHistory);
        }
    };
    let Some(model) = config.embedding_model.as_deref().filter(|model| !model.is_empty()) else {
        store.disable_vectors("Búsqueda vectorial desactivada; configura [agent].embedding_model o SPECNATIVE_AGENT_EMBEDDING_MODEL.");
        return Arc::new(store);
    };
    let (key, base) = embedding_endpoint(ctx, config, || Some(credentials.clone()));
    match key.filter(|key| !key.is_empty()) {
        None => store.disable_vectors("No se pudo configurar embeddings (SecretResolutionError); el historial sigue activo."),
        Some(key) if store.embedding_profile_was_tested(model, base.as_deref()) => {
            let embedder = HttpEmbedder::new(key, model, base).with_call_history(store.clone());
            store.configure_embeddings(Arc::new(embedder));
        }
        Some(_) => store.disable_vectors(
            "Perfil de embeddings sin validar; ejecuta `asn --test-embeddings` para habilitar la búsqueda vectorial.",
        ),
    }
    Arc::new(store)
}

async fn run_models<T: Terminal>(ctx: &Context, term: &mut T, config: &Config, credentials: &ResolvedCredentials) -> i32 {
    match list_provider_models(credentials).await {
        Err(error) => {
            record(ctx, Failure::new("provider_models", &error).model(&credentials.model), config, Some(credentials));
            term.say(&format!("No se pudo consultar el catálogo del proveedor: {error}"));
            2
        }
        Ok(list) => {
            term.say(&format!("GET {} — HTTP {}", list.endpoint, list.status_code));
            let available = if list.configured_model_available() { "disponible" } else { "no aparece en el catálogo" };
            term.say(&format!("Modelo configurado: {} ({available})", list.model));
            term.say(&format!("Modelos disponibles ({}):", list.model_ids.len()));
            for id in &list.model_ids {
                term.say(&format!("- {id}"));
            }
            if list.configured_model_available() { 0 } else { 2 }
        }
    }
}

/// Dónde viven los registros de evaluación: `TMPDIR` si está definido, si no el temporal del sistema.
fn eval_dir(ctx: &Context) -> PathBuf {
    ctx.env.get("TMPDIR").filter(|value| !value.is_empty()).map_or_else(std::env::temp_dir, PathBuf::from)
}

fn connector(config: &Config) -> ProcessConnector {
    ProcessConnector::new(config.repo.clone(), config.mcp.clone().map(|m: McpRuntime| m))
}

async fn run_test_mcp<T: Terminal>(ctx: &Context, term: &mut T, config: &Config, credentials: &ResolvedCredentials) -> i32 {
    let model = match build_traced(config, credentials, Some(&eval_dir(ctx))) {
        Ok(model) => model,
        Err(error) => {
            term.say(&format!("Falló la prueba agente-MCP: {error}"));
            return 2;
        }
    };
    let mcp = match SpecNativeMcp::connect(connector(config)).await {
        Ok(mcp) => mcp,
        Err(error) => {
            record(ctx, Failure::new("agent_mcp_test", &error).model(&credentials.model), config, Some(credentials));
            term.say(&format!("Falló la prueba agente-MCP en etapa inicio de MCP: {error}"));
            return 2;
        }
    };
    let result = check_agent_mcp(&mcp, model).await;
    mcp.close().await;
    match result {
        Ok(result) => {
            term.say("Prueba agente-MCP validada: el agente llamó a status y continuó tras recibir la respuesta.");
            term.say(&format!("Modelo: {}", result.model));
            term.say(&format!("Peticiones al modelo: {}; duración: {:.0} ms", result.request_count, result.elapsed_ms));
            if let Some(path) = &result.eval_log_path {
                term.say(&format!("Eval temporal: {}", path.display()));
            }
            0
        }
        Err(error) => {
            record(
                ctx,
                Failure::new("agent_mcp_test", &error).model(&credentials.model).attempts(error.attempts),
                config,
                Some(credentials),
            );
            term.say(&format!("Falló la prueba agente-MCP en etapa {}: {error}", error.stage));
            term.say(&format!("Peticiones al modelo: {}", error.request_count));
            if let Some(path) = &error.eval_log_path {
                term.say(&format!("Eval temporal: {}", path.display()));
            }
            2
        }
    }
}

async fn run_conversation<T: Terminal>(
    cli: &Cli,
    ctx: &Context,
    term: &mut T,
    config: Config,
    credentials: ResolvedCredentials,
) -> i32 {
    let mcp = match SpecNativeMcp::connect(connector(&config)).await {
        Ok(mcp) => Arc::new(mcp),
        Err(error) => {
            record(ctx, Failure::new("asn_cli", &error).model(&credentials.model), &config, Some(&credentials));
            term.say(&format!("Error del piloto: {error}"));
            return 2;
        }
    };
    let build = || -> Result<_, ModelError> { build_traced(&config, &credentials, Some(&eval_dir(ctx))) };
    let result = {
        let history = history_for(ctx, &config, &credentials, term);
        let mut controller = Controller::new(config.clone(), &mut *term, ctx.failures.clone(), history)
            .with_api_key(credentials.api_key.clone());
        // `asn` valida siempre el repositorio antes de iniciar el modelo; `specnative-agent`, sólo con la opción.
        let preflight = !cli.optional_preflight || cli.preflight;
        controller.run(mcp.clone(), build, cli.initiative.as_deref(), preflight).await
    };
    mcp.close().await;
    match result {
        Ok(code) => code,
        Err(error @ (ControllerError::Mcp(_) | ControllerError::Session(_) | ControllerError::Model(_))) => {
            record(ctx, Failure::new("asn_cli", &error).model(&credentials.model), &config, Some(&credentials));
            term.say(&format!("Error del piloto: {error}"));
            2
        }
        Err(error) => {
            term.say(&format!("Error del piloto: {error}"));
            2
        }
    }
}
