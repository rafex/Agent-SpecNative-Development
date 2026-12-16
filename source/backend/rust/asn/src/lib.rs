//! ASN: agente SpecNative en Rust, construido sobre Rig (capa LLM) y rmcp (MCP).
//!
//! Arquitectura hexagonal (regla 02 de ether-rules):
//! - [`domain`]: tipos y reglas puras, sin E/S.
//! - [`ports`]: contratos que el núcleo necesita y los adaptadores implementan.
//! - [`agent`]: orquestación con Rig; sólo prepara propuestas, nunca escribe archivos.

pub mod agent;
pub mod domain;
pub mod mcp;
pub mod ports;
