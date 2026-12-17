use serde_json::Value;

/// Error del puerto MCP.
#[derive(Debug, thiserror::Error)]
pub enum McpError {
    #[error("{0}")]
    NotFound(String),
    #[error("herramienta MCP no disponible: {0}")]
    ToolUnavailable(String),
    #[error("falla del transporte MCP: {0}")]
    Transport(String),
    #[error("{0}")]
    Capability(String),
    #[error("operación MCP no permitida: {0}")]
    NotAllowed(String),
    #[error("la herramienta MCP {tool} falló: {message}")]
    Tool { tool: String, message: String },
}

/// Acceso al MCP de SpecNative. El adaptador con rmcp llega en TASK-AGENTE-SPECNATIV-0031.
#[allow(async_fn_in_trait)]
pub trait McpPort: Send + Sync {
    /// Nombres de las herramientas que ofrece el servidor.
    fn tool_names(&self) -> Vec<String>;

    /// Invoca una herramienta con argumentos JSON y devuelve su resultado.
    async fn call(&self, name: &str, arguments: Value) -> Result<Value, McpError>;
}
