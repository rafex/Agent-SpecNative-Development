//! ASN: agente SpecNative en Rust, construido sobre Rig (capa LLM) y rmcp (MCP).
//!
//! Arquitectura hexagonal (regla 02 de ether-rules):
//! - [`domain`]: tipos y reglas puras, sin E/S.
//! - [`ports`]: contratos que el núcleo necesita y los adaptadores implementan.
//! - [`agent`]: orquestación con Rig; sólo prepara propuestas, nunca escribe archivos.

pub mod agent;
pub mod agent_mcp_server;
pub mod chunks;
pub mod cli;
pub mod config;
pub mod controller;
pub mod database;
pub mod domain;
pub mod embeddings;
pub mod entry;
pub mod env;
pub mod failure_log;
pub mod history;
pub mod history_setup;
pub mod history_store;
pub mod history_vectors;
pub mod launcher;
pub mod line_editor;
pub mod mcp;
pub mod mcp_check;
pub mod memory_commands;
pub mod model;
pub mod ports;
pub mod process;
pub mod project_index;
pub mod project_search;
pub mod project_setup;
pub mod project_vectors;
pub mod provider_check;
pub mod search_eval;
pub mod secret_setup;
pub mod secrets;
pub mod session;
pub mod session_manager;
pub mod sqlite_ext;
pub mod vectors;
