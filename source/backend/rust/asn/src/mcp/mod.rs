//! Adaptador MCP: descubre el servidor del framework y lo consume con rmcp.

pub mod client;
pub mod command;
pub mod discovery;
pub mod provider;

pub use client::{
    APPROVABLE_TOOLS, ApprovedCalls, Backend, Connector, ProcessConnector, READ_ONLY_TOOLS, SpecNativeMcp, WRITE_FLAG,
    no_arguments, tool_result_value,
};
pub use command::{McpCommand, resolve_command};
pub use discovery::{McpRuntime, find_global_mcp, find_local_mcp, resolve_project_repo};
pub use provider::{ProviderConfig, UpdateMode};
