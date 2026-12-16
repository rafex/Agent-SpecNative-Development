use serde::{Deserialize, Serialize};

/// Documento canónico que una propuesta modifica.
///
/// El piloto Python usaba cadenas libres; aquí es un enum (regla 17).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Document {
    Spec,
    Tasks,
}

impl Document {
    pub fn as_str(self) -> &'static str {
        match self {
            Document::Spec => "spec",
            Document::Tasks => "tasks",
        }
    }
}

/// Propuesta completa de SPEC.md o TASKS.md. El contrato se conserva del piloto.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proposal {
    pub initiative: String,
    pub document: Document,
    pub section: String,
    pub content: String,
    pub rationale: String,
    #[serde(default)]
    pub files: Vec<String>,
}
