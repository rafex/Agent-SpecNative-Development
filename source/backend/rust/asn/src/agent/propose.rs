use std::sync::{Arc, Mutex, PoisonError};

use rig_core::tool::{Tool, ToolContext};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::domain::{Document, Proposal};

/// Colector compartido: el controlador lo lee después de cada turno.
#[derive(Debug, Clone, Default)]
pub struct ProposalCollector(Arc<Mutex<Vec<Proposal>>>);

impl ProposalCollector {
    pub fn push(&self, proposal: Proposal) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(proposal);
    }

    /// Vacía el colector y devuelve las propuestas acumuladas.
    pub fn take(&self) -> Vec<Proposal> {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }

    pub fn clear(&self) {
        self.take();
    }
}

/// Herramienta `propose_change`: registra una propuesta para revisión del usuario.
#[derive(Debug, Clone)]
pub struct ProposeChangeTool {
    initiative: String,
    collector: ProposalCollector,
}

impl ProposeChangeTool {
    pub fn new(initiative: impl Into<String>, collector: ProposalCollector) -> Self {
        Self {
            initiative: initiative.into(),
            collector,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ProposeChangeArgs {
    pub document: Document,
    pub section: String,
    pub content: String,
    pub rationale: String,
    #[serde(default)]
    pub files: Option<Vec<String>>,
}

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct ProposeChangeError(String);

impl Tool for ProposeChangeTool {
    const NAME: &'static str = "propose_change";
    type Args = ProposeChangeArgs;
    type Output = String;
    type Error = ProposeChangeError;

    fn description(&self) -> String {
        "Registra una propuesta completa de SPEC.md o TASKS.md para que el usuario la revise. Nunca escribe archivos.".into()
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "document": {"type": "string", "enum": ["spec", "tasks"], "description": "spec o tasks"},
                "section": {"type": "string", "description": "complete o el nombre de la sección"},
                "content": {"type": "string", "description": "Contenido completo propuesto del archivo"},
                "rationale": {"type": "string", "description": "Por qué se propone el cambio"},
                "files": {"type": "array", "items": {"type": "string"}, "description": "Archivos que cambiarían"}
            },
            "required": ["document", "section", "content", "rationale"]
        })
    }

    async fn call(
        &self,
        _context: &mut ToolContext,
        args: Self::Args,
    ) -> Result<String, Self::Error> {
        self.collector.push(Proposal {
            initiative: self.initiative.clone(),
            document: args.document,
            section: args.section,
            content: args.content,
            rationale: args.rationale,
            files: args.files.unwrap_or_default(),
        });
        Ok("Propuesta registrada para revisión del usuario; no se modificó ningún archivo.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn propose_change_records_without_writing_files() {
        let collector = ProposalCollector::default();
        let tool = ProposeChangeTool::new("demo", collector.clone());
        let args = ProposeChangeArgs {
            document: Document::Spec,
            section: "complete".into(),
            content: "# SPEC.md".into(),
            rationale: "primera versión".into(),
            files: None,
        };
        let reply = tool
            .call(&mut ToolContext::new(), args)
            .await
            .expect("la herramienta no falla");
        assert!(reply.contains("no se modificó ningún archivo"));
        let proposals = collector.take();
        assert_eq!(proposals.len(), 1);
        assert_eq!(proposals[0].initiative, "demo");
        assert_eq!(proposals[0].document, Document::Spec);
        assert!(proposals[0].files.is_empty());
        assert!(collector.take().is_empty());
    }
}
