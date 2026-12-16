//! Adaptador MCP: descubre el servidor del framework y lo consume con rmcp.

pub mod client;
pub mod command;
pub mod discovery;

pub use client::{
    APPROVABLE_TOOLS, no_arguments, tool_result_value,
    ApprovedCalls, Backend, Connector, ProcessConnector, READ_ONLY_TOOLS, SpecNativeMcp, WRITE_FLAG,
};
pub use command::{McpCommand, resolve_command};
pub use discovery::{McpRuntime, find_global_mcp, find_local_mcp, resolve_project_repo};
