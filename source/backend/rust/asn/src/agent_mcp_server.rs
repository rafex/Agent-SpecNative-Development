//! Servidor MCP del agente (`agent_mcp_server.py`): seis herramientas `agent_session_*` sobre el
//! [`SessionManager`]. Por stdio, stdout es el protocolo; todo lo demás va a stderr.

use std::sync::Arc;

use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig};
use rmcp::{ServerHandler, tool, tool_handler, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;

use crate::mcp::Connector;
use crate::session_manager::SessionManager;

pub const INSTRUCTIONS: &str = "ASN es el agente de definición SpecNative para el repositorio configurado. \
Usa agent_session_start antes de enviar mensajes. Las propuestas y plantillas requieren aprobación \
explícita mediante agent_session_approve.";

#[derive(Debug, Deserialize, JsonSchema)]
pub struct StartParams {
    /// Iniciativa sobre la que trabajar; sin ella la respuesta lista las existentes.
    pub initiative: Option<String>,
    /// `single` o `batch`.
    pub question_mode: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SessionParams {
    /// Identificador devuelto por agent_session_start.
    pub session_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct MessageParams {
    /// Identificador devuelto por agent_session_start.
    pub session_id: String,
    /// Mensaje para el agente.
    pub message: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ApprovalParams {
    /// Identificador devuelto por agent_session_start.
    pub session_id: String,
    /// Token de la propuesta o plantilla pendiente.
    pub approval_token: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ApproveParams {
    /// Identificador devuelto por agent_session_start.
    pub session_id: String,
    /// Token de la propuesta o plantilla pendiente.
    pub approval_token: String,
    /// Confirma que el usuario pidió eliminar las secciones que la propuesta quita del documento.
    /// Sin esta confirmación, una propuesta que elimina secciones no se aplica.
    #[serde(default)]
    pub confirm_deletions: bool,
}

/// Un resultado del contrato: JSON estructurado, o un error de herramienta si el piloto lo levantaba.
fn reply(result: Result<Value, String>) -> CallToolResult {
    match result {
        Ok(value) => CallToolResult::structured(value),
        Err(text) => CallToolResult::error(vec![ContentBlock::text(text)]),
    }
}

pub struct AgentMcpServer<C: Connector + 'static> {
    manager: Arc<SessionManager<C>>,
    tool_router: ToolRouter<Self>,
}

impl<C: Connector + 'static> AgentMcpServer<C> {
    pub fn new(manager: Arc<SessionManager<C>>) -> Self {
        Self { manager, tool_router: Self::tool_router() }
    }
}

#[tool_router]
impl<C: Connector + 'static> AgentMcpServer<C> {
    /// Valida el repositorio y abre una sesión del agente ASN.
    #[tool(name = "agent_session_start")]
    async fn agent_session_start(&self, Parameters(params): Parameters<StartParams>) -> CallToolResult {
        CallToolResult::structured(
            self.manager.start(params.initiative.as_deref(), params.question_mode.as_deref()).await,
        )
    }

    /// Envía un mensaje al agente sin aplicar propuestas pendientes.
    #[tool(name = "agent_session_message")]
    async fn agent_session_message(&self, Parameters(params): Parameters<MessageParams>) -> CallToolResult {
        reply(self.manager.message(&params.session_id, &params.message).await)
    }

    /// Consulta el estado y la aprobación pendiente de una sesión.
    #[tool(name = "agent_session_status")]
    async fn agent_session_status(&self, Parameters(params): Parameters<SessionParams>) -> CallToolResult {
        reply(self.manager.status(&params.session_id))
    }

    /// Aprueba y aplica una propuesta o plantilla pendiente.
    #[tool(name = "agent_session_approve")]
    async fn agent_session_approve(&self, Parameters(params): Parameters<ApproveParams>) -> CallToolResult {
        reply(self.manager.approve(&params.session_id, &params.approval_token, params.confirm_deletions).await)
    }

    /// Rechaza una propuesta o plantilla pendiente sin modificar archivos.
    #[tool(name = "agent_session_reject")]
    async fn agent_session_reject(&self, Parameters(params): Parameters<ApprovalParams>) -> CallToolResult {
        reply(self.manager.reject(&params.session_id, &params.approval_token))
    }

    /// Cierra una sesión y libera su conexión MCP interna.
    #[tool(name = "agent_session_close")]
    async fn agent_session_close(&self, Parameters(params): Parameters<SessionParams>) -> CallToolResult {
        reply(self.manager.close(&params.session_id).await)
    }
}

#[tool_handler(router = self.tool_router)]
impl<C: Connector + 'static> ServerHandler for AgentMcpServer<C> {
    fn get_info(&self) -> ServerConfig {
        let mut info =
            ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_instructions(INSTRUCTIONS);
        info.server_info = Implementation::new("asn-agent", env!("CARGO_PKG_VERSION"));
        info
    }
}

/// Argumentos de `asn-agent-mcp` (los mismos que el servidor del piloto).
#[derive(Debug, clap::Parser)]
#[command(name = "asn-agent-mcp", version = env!("ASN_VERSION"), about = "Servidor MCP del agente ASN")]
pub struct ServerArgs {
    /// Repositorio destino.
    #[arg(long)]
    pub repo: Option<std::path::PathBuf>,
    /// Archivo .specnative/agent.toml alternativo.
    #[arg(long)]
    pub config: Option<std::path::PathBuf>,
    /// Python que ejecuta el MCP SpecNative externo.
    #[arg(long, requires = "mcp_script")]
    pub mcp_python: Option<std::path::PathBuf>,
    /// Script del MCP SpecNative externo.
    #[arg(long, requires = "mcp_python")]
    pub mcp_script: Option<std::path::PathBuf>,
    #[arg(long, value_enum)]
    pub secrets_backend: Option<crate::cli::BackendArg>,
    /// Archivo SOPS de credenciales.
    #[arg(long)]
    pub secrets_file: Option<std::path::PathBuf>,
    /// Archivo de referencias gopass.
    #[arg(long)]
    pub gopass_file: Option<std::path::PathBuf>,
    #[arg(long, value_enum, default_value = "stdio")]
    pub transport: Transport,
    /// Puerto del transporte sse (no disponible en esta versión).
    #[arg(long, default_value_t = 8765)]
    pub port: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Transport {
    Stdio,
    Sse,
}

/// Sirve el agente por stdio hasta que el cliente cierre; devuelve el código de salida.
pub async fn run(args: ServerArgs, env: crate::env::Env) -> i32 {
    use rmcp::ServiceExt;

    use crate::config::{LoadOptions, load_config};
    use crate::failure_log::{Failure, FailureLog};
    use crate::mcp::{ProcessConnector, resolve_project_repo};
    use crate::process::SystemRunner;

    let failures = Arc::new(FailureLog::for_process(&env));
    if args.transport == Transport::Sse {
        eprintln!("asn-agent-mcp: el transporte sse no está disponible en la versión Rust; usa stdio.");
        return 2;
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| ".".into());
    let repo = args
        .repo
        .as_ref()
        .map_or_else(|| resolve_project_repo(&cwd), |path| path.canonicalize().unwrap_or_else(|_| path.clone()));
    let options = LoadOptions {
        config_path: args.config.clone(),
        question_mode: None,
        mcp_python: args.mcp_python.clone(),
        mcp_script: args.mcp_script.clone(),
        secrets_backend: args.secrets_backend.map(Into::into),
        secrets_file: args.secrets_file.clone(),
        gopass_file: args.gopass_file.clone(),
        embedding_no_api_key: false,
    };
    let config = match load_config(&repo, &options, &env) {
        Ok(config) => config,
        Err(error) => {
            failures.record(&Failure::new("agent_mcp_server", &error));
            eprintln!("asn-agent-mcp: error de configuración ASN: {error}");
            return 2;
        }
    };
    let provider = crate::cli::provider_config(&env);
    let connector: Arc<crate::session_manager::ConnectorFactory<ProcessConnector>> = Arc::new(move |config| {
        ProcessConnector::new(config.repo.clone(), config.mcp.clone()).with_provider(provider.clone())
    });
    let manager = Arc::new(SessionManager::new(config, env, Arc::new(SystemRunner), failures.clone(), connector));
    let service = match AgentMcpServer::new(manager.clone()).serve(rmcp::transport::stdio()).await {
        Ok(service) => service,
        Err(error) => {
            failures.record(&Failure::new("agent_mcp_server", &error));
            eprintln!("asn-agent-mcp: no se pudo iniciar el servidor: {error}");
            return 2;
        }
    };
    let outcome = service.waiting().await;
    manager.close_all().await;
    if let Err(error) = outcome {
        failures.record(&Failure::new("agent_mcp_server", &error));
        eprintln!("asn-agent-mcp: {error}");
        return 2;
    }
    0
}
