//! Cliente del MCP de SpecNative con rmcp y rig-rmcp.
//!
//! El modelo sólo recibe las herramientas de [`READ_ONLY_TOOLS`]. Las escrituras las hace el
//! controlador dentro de una operación aprobada ([`SpecNativeMcp::approved`]), nunca el modelo.

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::time::Duration;

use rig_core::tool::DynamicTool;
use rig_rmcp::rmcp::ServiceExt;
use rig_rmcp::rmcp::model::{CallToolRequestParams, CallToolResult, ContentBlock, Tool};
use rig_rmcp::rmcp::transport::{ConfigureCommandExt, TokioChildProcess};
use rig_rmcp::{McpConnection, McpTool, client_config};
use serde_json::{Map, Value};
use tokio::sync::Mutex;

use super::command::{McpCommand, resolve_command};
use super::discovery::McpRuntime;
use super::provider::{self, ProviderConfig};
use crate::ports::{McpError, McpPort};

/// Herramientas de lectura que puede usar el modelo.
pub const READ_ONLY_TOOLS: &[&str] = &[
    "status",
    "validate",
    "list_specs",
    "list_tasks",
    "board",
    "read_spec",
    "read_context",
    "export_index",
    "resume",
    "brief",
    "context_snapshot",
    "health_check",
    "suggest_next",
    "read_template",
    "list_archetypes",
    "read_archetype",
    "list_decisions",
    "list_architecture",
    "list_conventions",
    "read_context_artifact",
    "list_templates",
];

/// Operaciones que el controlador puede ejecutar tras la aprobación del usuario.
pub const APPROVABLE_TOOLS: &[&str] = &["write_spec", "write_tasks", "apply_spec_template", "validate", "health_check"];

/// Bandera con que el servidor registra sus herramientas de escritura.
pub const WRITE_FLAG: &str = "--enable-write-tools";

const LIST_TIMEOUT: Duration = Duration::from_secs(30);
const CALL_TIMEOUT: Duration = Duration::from_secs(120);

/// Servidor que atendió las operaciones aprobadas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    /// El MCP del proyecto ya ofrecía todas las herramientas.
    Project,
    /// Un MCP aparte con las herramientas de escritura habilitadas.
    WriteEnabled,
}

impl Backend {
    pub fn label(self) -> &'static str {
        match self {
            Backend::Project => "MCP del proyecto",
            Backend::WriteEnabled => "MCP de SpecNative con escritura habilitada",
        }
    }
}

/// Cómo se abre una conexión con el servidor; sustituible en pruebas.
pub trait Connector: Send + Sync {
    fn connect(&self, extra: &[&str]) -> impl Future<Output = Result<McpConnection, McpError>> + Send;
}

/// Lanza el MCP del framework como proceso hijo por stdio.
#[derive(Debug, Clone)]
pub struct ProcessConnector {
    repo: std::path::PathBuf,
    explicit: Option<McpRuntime>,
    provider: Option<ProviderConfig>,
}

impl ProcessConnector {
    /// Con el proveedor remoto configurado por las variables del proceso.
    pub fn new(repo: impl Into<std::path::PathBuf>, explicit: Option<McpRuntime>) -> Self {
        Self { repo: repo.into(), explicit, provider: None }
    }

    /// Fija la configuración del tercer escalón (descarga del release).
    pub fn with_provider(mut self, provider: ProviderConfig) -> Self {
        self.provider = Some(provider);
        self
    }

    /// Indicado, del proyecto, global y, si no hay ninguno, el release verificado.
    async fn command(&self, extra: &[&str]) -> Result<McpCommand, McpError> {
        match resolve_command(&self.repo, self.explicit.as_ref(), extra) {
            Err(McpError::NotFound(_)) => {
                let config = self.provider.clone().unwrap_or_else(|| ProviderConfig::from_env(&provider::stderr_log));
                let runtime = provider::remote_runtime(&config, &provider::stderr_log).await?;
                Ok(McpCommand::new(&runtime, &self.repo, extra))
            }
            other => other,
        }
    }
}

impl Connector for ProcessConnector {
    async fn connect(&self, extra: &[&str]) -> Result<McpConnection, McpError> {
        let command = self.command(extra).await?;
        let process = tokio::process::Command::new(&command.program).configure(|cmd| {
            cmd.args(&command.args).current_dir(&command.cwd);
        });
        let transport = TokioChildProcess::new(process)
            .map_err(|e| McpError::Transport(format!("no se pudo iniciar {}: {e}", command.program.display())))?;
        let running = client_config("asn", env!("CARGO_PKG_VERSION"))
            .serve(transport)
            .await
            .map_err(|e| McpError::Transport(format!("falló el handshake MCP: {e}")))?;
        Ok(McpConnection::new(running))
    }
}

struct Approval {
    connection: McpConnection,
    tools: BTreeSet<String>,
}

/// Sesión con el MCP de SpecNative.
pub struct SpecNativeMcp<C: Connector> {
    connector: C,
    main: McpConnection,
    tools: BTreeMap<String, Tool>,
    approval: Mutex<Option<Approval>>,
}

impl<C: Connector> SpecNativeMcp<C> {
    /// Abre la conexión principal y lista sus herramientas.
    pub async fn connect(connector: C) -> Result<Self, McpError> {
        let main = connector.connect(&[]).await?;
        let tools = list(&main).await?;
        Ok(Self { connector, main, tools, approval: Mutex::new(None) })
    }

    /// Herramientas de lectura para el agente, como herramientas dinámicas de Rig.
    pub fn read_tools(&self) -> Vec<DynamicTool> {
        self.tools
            .values()
            .filter(|tool| READ_ONLY_TOOLS.contains(&tool.name.as_ref()))
            .filter_map(|tool| DynamicTool::try_from(McpTool::new(tool.clone(), &self.main)).ok())
            .collect()
    }

    /// Qué servidor atendería una operación aprobada con estas herramientas.
    pub fn backend_for(&self, required: &[&str]) -> Backend {
        if required.iter().all(|name| self.tools.contains_key(*name)) {
            Backend::Project
        } else {
            Backend::WriteEnabled
        }
    }

    /// Abre una operación aprobada; sólo permite las herramientas declaradas en `required`.
    pub async fn approved(&self, required: &[&str]) -> Result<ApprovedCalls, McpError> {
        if let Some(unsupported) = required.iter().find(|name| !APPROVABLE_TOOLS.contains(name)) {
            return Err(McpError::NotAllowed(format!("Unsupported approved MCP operation: {unsupported}")));
        }
        let allowed: BTreeSet<String> = required.iter().map(ToString::to_string).collect();
        if self.backend_for(required) == Backend::Project {
            return Ok(ApprovedCalls { connection: self.main.clone(), allowed, backend: Backend::Project });
        }
        let mut slot = self.approval.lock().await;
        if slot.is_none() {
            let connection = self.connector.connect(&[WRITE_FLAG]).await?;
            let tools = list(&connection).await?.into_keys().collect();
            *slot = Some(Approval { connection, tools });
        }
        let Some(approval) = slot.as_ref() else {
            return Err(McpError::Transport("conexión de aprobación no disponible".into()));
        };
        let missing: Vec<&str> = required.iter().copied().filter(|name| !approval.tools.contains(*name)).collect();
        if !missing.is_empty() {
            let mut names = missing;
            names.sort_unstable();
            return Err(McpError::Capability(format!(
                "El servidor MCP de SpecNative no ofrece: {}. Hace falta un framework con herramientas \
                 de escritura ({WRITE_FLAG}); actualiza el servidor con `python3 install.py --global` \
                 desde un release reciente.",
                names.join(", ")
            )));
        }
        Ok(ApprovedCalls { connection: approval.connection.clone(), allowed, backend: Backend::WriteEnabled })
    }

    /// Cierra las conexiones abiertas.
    pub async fn close(&self) {
        if let Some(approval) = self.approval.lock().await.take() {
            approval.connection.close().await;
        }
        self.main.close().await;
    }
}

impl<C: Connector> McpPort for SpecNativeMcp<C> {
    fn tool_names(&self) -> Vec<String> {
        self.tools.keys().cloned().collect()
    }

    async fn call(&self, name: &str, arguments: Value) -> Result<Value, McpError> {
        if !self.tools.contains_key(name) {
            return Err(McpError::ToolUnavailable(name.to_string()));
        }
        call_tool(&self.main, name, arguments).await
    }
}

/// Llamadas permitidas dentro de una operación aprobada por el usuario.
pub struct ApprovedCalls {
    connection: McpConnection,
    allowed: BTreeSet<String>,
    backend: Backend,
}

impl ApprovedCalls {
    pub fn backend(&self) -> Backend {
        self.backend
    }

    pub async fn call(&self, name: &str, arguments: Value) -> Result<Value, McpError> {
        if !self.allowed.contains(name) {
            return Err(McpError::NotAllowed("La operación MCP no fue declarada para esta aprobación".into()));
        }
        call_tool(&self.connection, name, arguments).await
    }
}

async fn list(connection: &McpConnection) -> Result<BTreeMap<String, Tool>, McpError> {
    let tools = connection
        .list_tools(LIST_TIMEOUT)
        .await
        .map_err(|e| McpError::Transport(format!("no se pudieron listar las herramientas MCP: {e}")))?;
    Ok(tools.into_iter().map(|t| (t.name.to_string(), t)).collect())
}

async fn call_tool(connection: &McpConnection, name: &str, arguments: Value) -> Result<Value, McpError> {
    let mut params = CallToolRequestParams::new(name.to_string());
    params.arguments = match arguments {
        Value::Null => None,
        Value::Object(map) => Some(map),
        other => {
            return Err(McpError::Tool {
                tool: name.to_string(),
                message: format!("los argumentos deben ser un objeto JSON, no {other}"),
            });
        }
    };
    let result = tokio::time::timeout(CALL_TIMEOUT, connection.peer().call_tool(params))
        .await
        .map_err(|_| McpError::Transport(format!("la herramienta {name} excedió {CALL_TIMEOUT:?}")))?
        .map_err(|e| McpError::Transport(format!("falló la llamada a {name}: {e}")))?;
    tool_result_value(name, &result)
}

/// Resultado de una herramienta como JSON: el contenido estructurado (sin el envoltorio
/// `{"result": ...}`) o, si no hay, el texto concatenado.
pub fn tool_result_value(name: &str, result: &CallToolResult) -> Result<Value, McpError> {
    let value = match &result.structured_content {
        Some(Value::Object(map)) if map.len() == 1 && map.contains_key("result") => map["result"].clone(),
        Some(value) => value.clone(),
        None => Value::String(text_of(&result.content)),
    };
    if result.is_error == Some(true) {
        let message = match &value {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        };
        return Err(McpError::Tool { tool: name.to_string(), message });
    }
    Ok(value)
}

fn text_of(content: &[ContentBlock]) -> String {
    content
        .iter()
        .filter_map(|block| match block {
            ContentBlock::Text(text) => Some(text.text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Argumentos vacíos para herramientas sin parámetros.
pub fn no_arguments() -> Value {
    Value::Object(Map::new())
}
