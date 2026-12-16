//! ASN: agente SpecNative en Rust, construido sobre Rig (capa LLM) y rmcp (MCP).
//!
//! Arquitectura hexagonal (regla 02 de ether-rules):
//! - [`domain`]: tipos y reglas puras, sin E/S.
//! - [`ports`]: contratos que el núcleo necesita y los adaptadores implementan.
//! - [`agent`]: orquestación con Rig; sólo prepara propuestas, nunca escribe archivos.

pub mod agent;
pub mod config;
pub mod domain;
pub mod env;
pub mod mcp;
pub mod model;
pub mod ports;
pub mod secret_setup;
pub mod secrets;
pub mod process;
pub mod provider_check;
