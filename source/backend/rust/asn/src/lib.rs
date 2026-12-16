//! ASN: agente SpecNative en Rust, construido sobre Rig (capa LLM) y rmcp (MCP).
//!
//! Arquitectura hexagonal (regla 02 de ether-rules):
//! - [`domain`]: tipos y reglas puras, sin E/S.
//! - [`ports`]: contratos que el núcleo necesita y los adaptadores implementan.
//! - [`agent`]: orquestación con Rig; sólo prepara propuestas, nunca escribe archivos.

pub mod agent;
pub mod cli;
pub mod config;
pub mod controller;
pub mod domain;
pub mod env;
pub mod failure_log;
pub mod history;
pub mod mcp;
pub mod mcp_check;
pub mod model;
pub mod ports;
pub mod secret_setup;
pub mod secrets;
pub mod session;
pub mod process;
pub mod project_setup;
pub mod provider_check;
