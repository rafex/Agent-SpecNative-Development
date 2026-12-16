//! Contratos del núcleo. Los adaptadores (rmcp, SQLite, proveedor de modelo) los implementan.

pub mod mcp;

pub use mcp::{McpError, McpPort};
