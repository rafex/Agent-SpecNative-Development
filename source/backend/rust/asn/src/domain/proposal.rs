use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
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

impl Document {
    /// Ruta del archivo que reemplaza una propuesta de este documento para una iniciativa.
    pub fn path(self, repo: &Path, initiative: &str) -> PathBuf {
        let (directory, file) = match self {
            Document::Spec => ("specs", "SPEC.md"),
            Document::Tasks => ("tasks", "TASKS.md"),
        };
        repo.join("spec-native").join(directory).join(initiative).join(file)
    }
}

/// Una propuesta que conserva menos de esta fracción del archivo actual merece una advertencia.
const SHRINK_WARNING_BELOW: f64 = 0.7;

/// Marcas con las que un modelo abrevia un documento que debía reproducir entero.
#[allow(clippy::expect_used)] // el patrón es una constante revisada por las pruebas
static ELISION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)for brevity|por brevedad|omitted|omitid[oa]s?|rest of (the )?(spec|document|tasks|file)|resto del (documento|archivo|spec)|se (mantienen|conservan) (todas )?las (secciones|tareas)|\.\.\.\s*\(",
    )
    .expect("patrón de elisión válido")
});

fn sections(text: &str) -> usize {
    text.lines().filter(|line| line.starts_with("## ")).count()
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

impl Proposal {
    /// Avisos sobre lo que perdería el archivo si se aprueba esta propuesta.
    ///
    /// Una escritura aprobada reemplaza el documento entero, y un modelo puede abreviar lo que debía
    /// copiar (se vio con GPT-OSS en Groq: un SPEC de 12 KB quedó en 2 KB con «rest of SPEC omitted for
    /// brevity» dentro). El aviso sólo informa: la decisión sigue siendo de quien aprueba.
    pub fn replacement_warnings(&self, repo: &Path) -> Vec<String> {
        let mut warnings = Vec::new();
        if let Some(line) = self.content.lines().find(|line| ELISION.is_match(line)) {
            let quoted: String = line.trim().chars().take(80).collect();
            warnings.push(format!(
                "El contenido parece abreviado: incluye «{quoted}». Al aprobar, ese texto quedaría escrito en el archivo."
            ));
        }
        let target = self.document.path(repo, &self.initiative);
        if let Ok(current) = std::fs::read_to_string(&target)
            && !current.is_empty()
            && (self.content.len() as f64) < (current.len() as f64) * SHRINK_WARNING_BELOW
        {
            let lost = 100 - (self.content.len() * 100 / current.len());
            warnings.push(format!(
                "Esta propuesta reemplaza {} entero y lo reduce de {} a {} bytes (-{lost} %), de {} a {} secciones. Revisa que no falte contenido.",
                target.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default(),
                current.len(),
                self.content.len(),
                sections(&current),
                sections(&self.content),
            ));
        }
        warnings
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proposal(content: &str) -> Proposal {
        Proposal {
            initiative: "demo".into(),
            document: Document::Spec,
            section: "complete".into(),
            content: content.into(),
            rationale: "r".into(),
            files: Vec::new(),
        }
    }

    fn repo_with_spec(text: &str) -> tempfile::TempDir {
        let repo = tempfile::tempdir().unwrap();
        let path = Document::Spec.path(repo.path(), "demo");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
        repo
    }

    fn big_spec() -> String {
        (1..=9).map(|n| format!("## Sección {n}\n{}\n", "contenido ".repeat(40))).collect()
    }

    #[test]
    fn a_complete_replacement_raises_no_warning() {
        let spec = big_spec();
        let repo = repo_with_spec(&spec);
        assert!(proposal(&format!("{spec}- una línea nueva\n")).replacement_warnings(repo.path()).is_empty());
    }

    #[test]
    fn a_proposal_that_drops_most_of_the_file_reports_sizes_and_sections() {
        let spec = big_spec();
        let repo = repo_with_spec(&spec);
        let warnings = proposal("## Resumen\ntexto\n## Riesgos\n- uno\n").replacement_warnings(repo.path());
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(
            warnings[0].contains(&format!("de {} a ", spec.len())) && warnings[0].contains("de 9 a 2 secciones"),
            "{warnings:?}"
        );
        assert!(warnings[0].contains("(-"), "{warnings:?}");
        assert!(warnings[0].contains("SPEC.md"));
    }

    #[test]
    fn elision_markers_are_flagged_even_when_the_size_is_similar() {
        let spec = big_spec();
        let repo = repo_with_spec(&spec);
        for marker in [
            "... (rest of SPEC omitted for brevity) ...",
            "... (se mantienen todas las secciones existentes) ...",
            "(resto del documento sin cambios)",
            "[omitido por brevedad]",
        ] {
            let warnings = proposal(&format!("{spec}\n{marker}\n")).replacement_warnings(repo.path());
            assert!(warnings.iter().any(|w| w.contains("parece abreviado")), "{marker}: {warnings:?}");
        }
    }

    #[test]
    fn a_new_file_has_nothing_to_lose() {
        let repo = tempfile::tempdir().unwrap();
        assert!(proposal("## Resumen\nnuevo\n").replacement_warnings(repo.path()).is_empty());
    }

    #[test]
    fn tasks_proposals_point_at_the_tasks_file() {
        assert_eq!(Document::Tasks.path(Path::new("/r"), "demo"), PathBuf::from("/r/spec-native/tasks/demo/TASKS.md"));
    }
}
