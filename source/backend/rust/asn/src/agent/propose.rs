use std::sync::{Arc, Mutex, PoisonError, RwLock};

use rig_core::tool::{Tool, ToolContext};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::domain::{ChangeMode, Document, Proposal};

/// Lee el contenido actual de un documento de la iniciativa (`None` si aún no existe).
pub type DocumentReader = Arc<dyn Fn(Document) -> Option<String> + Send + Sync>;

/// Colector compartido: el controlador lo lee después de cada turno.
#[derive(Clone, Default)]
pub struct ProposalCollector {
    proposals: Arc<Mutex<Vec<Proposal>>>,
    reader: Arc<RwLock<Option<DocumentReader>>>,
}

impl std::fmt::Debug for ProposalCollector {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProposalCollector").field("proposals", &self.proposals).finish_non_exhaustive()
    }
}

impl ProposalCollector {
    pub fn push(&self, proposal: Proposal) {
        self.proposals.lock().unwrap_or_else(PoisonError::into_inner).push(proposal);
    }

    /// Vacía el colector y devuelve las propuestas acumuladas.
    pub fn take(&self) -> Vec<Proposal> {
        std::mem::take(&mut *self.proposals.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// De dónde leer los documentos actuales para componer propuestas de una sección.
    pub fn set_reader(&self, reader: DocumentReader) {
        *self.reader.write().unwrap_or_else(PoisonError::into_inner) = Some(reader);
    }

    fn current(&self, document: Document) -> Option<String> {
        self.reader.read().unwrap_or_else(PoisonError::into_inner).as_ref().and_then(|read| read(document))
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
        Self { initiative: initiative.into(), collector }
    }
}

#[derive(Debug, Deserialize)]
pub struct ProposeChangeArgs {
    pub document: Document,
    pub section: String,
    #[serde(default)]
    pub mode: Option<ChangeMode>,
    #[serde(default)]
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
        "Registra una propuesta de SPEC.md o TASKS.md para que el usuario la revise. Nunca escribe archivos. \
Para cambiar un documento existente propone sólo la sección que cambia: section es su título exacto \
(sin #). Para añadir elementos usa mode=append y en content sólo lo nuevo; para reescribir la \
sección usa mode=replace y en content su texto completo; para quitarla usa mode=delete (content \
vacío), sólo si el usuario lo pidió. ASN conserva el resto del documento y \
una sección que no existe se añade al final. Usa section=complete sólo para crear el documento o reescribirlo \
entero, con su contenido íntegro."
            .into()
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "document": {"type": "string", "enum": ["spec", "tasks"], "description": "spec o tasks"},
                "section": {"type": "string", "description": "Título exacto de la sección que cambia (por ejemplo «Alcance» o un identificador TASK-…), o complete para el documento entero"},
                "mode": {"type": "string", "enum": ["append", "replace", "delete"], "description": "append añade content al final de la sección; replace la reescribe con content; delete la elimina. Por defecto replace"},
                "content": {"type": "string", "description": "Nuevo texto de la sección, o el documento íntegro si section=complete; nunca resúmenes ni marcas como «resto sin cambios»"},
                "rationale": {"type": "string", "description": "Por qué se propone el cambio"},
                "files": {"type": "array", "items": {"type": "string"}, "description": "Archivos que cambiarían"}
            },
            "required": ["document", "section", "rationale"]
        })
    }

    async fn call(&self, _context: &mut ToolContext, args: Self::Args) -> Result<String, Self::Error> {
        let current = self.collector.current(args.document);
        let proposal = Proposal::compose(
            &self.initiative,
            args.document,
            &args.section,
            args.mode.unwrap_or_default(),
            args.content,
            args.rationale,
            args.files.unwrap_or_default(),
            current.as_deref(),
        )
        .map_err(|error| ProposeChangeError(error.to_string()))?;
        let removed = proposal.removed_sections.clone();
        let new_section = proposal.new_section.then(|| proposal.section.clone());
        self.collector.push(proposal);
        let mut reply = "Propuesta registrada para revisión del usuario; no se modificó ningún archivo.".to_owned();
        if let Some(title) = new_section {
            reply.push_str(&format!(
                " La sección «{title}» no existía: se añadirá al final del documento. Si querías cambiar una \
existente, vuelve a proponer con su título exacto."
            ));
        }
        if !removed.is_empty() {
            reply.push_str(&format!(
                " Atención: eliminaría las secciones {}; el usuario deberá confirmarlo. Si no lo pidió, \
propone sólo la sección que cambia.",
                removed.iter().map(|title| format!("«{title}»")).collect::<Vec<_>>().join(", ")
            ));
        }
        Ok(reply)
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
            mode: None,
            content: "# SPEC.md".into(),
            rationale: "primera versión".into(),
            files: None,
        };
        let reply = tool.call(&mut ToolContext::new(), args).await.expect("la herramienta no falla");
        assert!(reply.contains("no se modificó ningún archivo"));
        let proposals = collector.take();
        assert_eq!(proposals.len(), 1);
        assert_eq!(proposals[0].initiative, "demo");
        assert_eq!(proposals[0].document, Document::Spec);
        assert!(proposals[0].files.is_empty());
        assert!(collector.take().is_empty());
    }

    fn args(section: &str, content: &str) -> ProposeChangeArgs {
        ProposeChangeArgs {
            document: Document::Spec,
            section: section.into(),
            mode: None,
            content: content.into(),
            rationale: "r".into(),
            files: None,
        }
    }

    #[tokio::test]
    async fn a_section_proposal_is_composed_with_the_current_document() {
        let collector = ProposalCollector::default();
        collector.set_reader(Arc::new(|document| {
            (document == Document::Spec).then(|| "# SPEC.md\n\n## Resumen\n\nviejo\n\n## Riesgos\n\n- uno\n".to_owned())
        }));
        let tool = ProposeChangeTool::new("demo", collector.clone());
        let reply = tool.call(&mut ToolContext::new(), args("Resumen", "nuevo")).await.unwrap();
        assert!(!reply.contains("Atención"), "{reply}");
        let proposal = collector.take().remove(0);
        assert_eq!(proposal.content, "# SPEC.md\n\n## Resumen\n\nnuevo\n\n## Riesgos\n\n- uno\n");
        assert_eq!(proposal.change.as_deref(), Some("nuevo"));

        let reply =
            tool.call(&mut ToolContext::new(), args("complete", "# SPEC.md\n\n## Resumen\n\nx\n")).await.unwrap();
        assert!(reply.contains("eliminaría las secciones «Riesgos»"), "{reply}");
        assert_eq!(collector.take()[0].removed_sections, ["Riesgos"]);
    }

    #[tokio::test]
    async fn an_ambiguous_section_is_an_error_for_the_model_and_records_nothing() {
        let collector = ProposalCollector::default();
        collector.set_reader(Arc::new(|_| Some("## A\n\n1\n\n## A\n\n2\n".to_owned())));
        let tool = ProposeChangeTool::new("demo", collector.clone());
        let error = tool.call(&mut ToolContext::new(), args("A", "3")).await.unwrap_err();
        assert!(error.to_string().contains("título exacto"));
        assert!(collector.take().is_empty());
    }
}
