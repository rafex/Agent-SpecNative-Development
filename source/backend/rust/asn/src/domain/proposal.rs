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

/// El texto sin diferencias de espaciado ni saltos de línea, para comparar tamaños.
fn squeeze(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn sections(text: &str) -> usize {
    text.lines().filter(|line| line.starts_with("## ")).count()
}

/// Valor de `section` que pide reemplazar el documento entero.
pub const COMPLETE: &str = "complete";

/// Qué hace una propuesta con su sección: reemplazarla o añadir texto al final.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChangeMode {
    #[default]
    Replace,
    Append,
    /// Quita la sección (y sus subsecciones); requiere confirmar la eliminación.
    Delete,
}

impl ChangeMode {
    fn is_replace(&self) -> bool {
        *self == ChangeMode::Replace
    }
}

/// Propuesta de SPEC.md o TASKS.md.
///
/// `content` es siempre el documento completo que se escribiría al aprobar (el contrato del piloto).
/// Cuando el modelo propone una sola sección, ASN compone ese documento a partir del archivo actual
/// y guarda en `change` el texto de la sección propuesta, para mostrarlo en la revisión.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proposal {
    pub initiative: String,
    pub document: Document,
    pub section: String,
    pub content: String,
    pub rationale: String,
    #[serde(default)]
    pub files: Vec<String>,
    /// El texto propuesto para la sección, si la propuesta no reemplaza el documento entero.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<String>,
    /// Si `change` reemplaza la sección, se añade al final de ella o la elimina.
    #[serde(default, skip_serializing_if = "ChangeMode::is_replace")]
    pub mode: ChangeMode,
    /// La sección no existía: la propuesta la añade al final del documento.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub new_section: bool,
    /// Títulos de sección del archivo actual que desaparecerían al aprobar.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed_sections: Vec<String>,
}

/// Un título Markdown (`#`…`######`) fuera de bloques de código.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Heading {
    line: usize,
    level: usize,
    title: String,
}

fn heading_of(line: &str) -> Option<(usize, String)> {
    let level = line.chars().take_while(|c| *c == '#').count();
    let rest = line.get(level..)?;
    ((1..=6).contains(&level) && rest.starts_with(' ')).then(|| (level, rest.trim().to_owned()))
}

fn headings(text: &str) -> Vec<Heading> {
    let mut fenced = false;
    let mut found = Vec::new();
    for (line, raw) in text.lines().enumerate() {
        if raw.trim_start().starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if !fenced && let Some((level, title)) = heading_of(raw) {
            found.push(Heading { line, level, title });
        }
    }
    found
}

/// Títulos (nivel 2 o más) de `before` que no aparecen en `after`, contando repeticiones.
pub fn removed_sections(before: &str, after: &str) -> Vec<String> {
    let mut remaining: Vec<String> = headings(after).into_iter().filter(|h| h.level >= 2).map(|h| h.title).collect();
    let mut removed = Vec::new();
    for heading in headings(before).into_iter().filter(|h| h.level >= 2) {
        match remaining.iter().position(|title| *title == heading.title) {
            Some(index) => {
                remaining.remove(index);
            }
            None => removed.push(heading.title),
        }
    }
    removed
}

fn normalize(name: &str) -> String {
    name.trim().trim_start_matches('#').trim().to_lowercase()
}

/// Por qué no se pudo componer una propuesta de sección; el texto vuelve al modelo.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CompositionError {
    #[error("La sección «{section}» coincide con varios títulos ({}); usa el título exacto.", .matches.join(", "))]
    Ambiguous { section: String, matches: Vec<String> },
    #[error("El contenido de la sección está vacío; para eliminar una sección usa mode=delete.")]
    Empty,
    #[error("No existe la sección «{0}»; no hay nada que eliminar. Usa el título exacto.")]
    Missing(String),
}

/// Reemplaza la sección `section` de `current` por `body`, o la añade al final si no existe.
///
/// La sección abarca desde su título hasta el siguiente título del mismo nivel o superior. Si `body`
/// empieza con un título, se usa tal cual (permite renombrar o fijar el nivel); si no, se conserva el
/// título original (o `## section` para una sección nueva). Una sección se busca por su título exacto
/// sin distinguir mayúsculas o, si no lo hay, por el inicio del título seguido de un espacio (los
/// identificadores de tarea: `TASK-…-0042` encuentra `TASK-…-0042 - Título`).
pub fn compose_section(current: &str, section: &str, body: &str) -> Result<String, CompositionError> {
    compose(current, section, body, ChangeMode::Replace)
}

/// Como [`compose_section`], pero añade `body` al final de la sección en lugar de reemplazarla.
pub fn append_to_section(current: &str, section: &str, body: &str) -> Result<String, CompositionError> {
    compose(current, section, body, ChangeMode::Append)
}

/// La sección `section` de `text` (título incluido), si existe y es única.
pub fn section_text(text: &str, section: &str) -> Option<String> {
    let all = headings(text);
    let found = find(&all, section).ok()??;
    let lines: Vec<&str> = text.lines().collect();
    let end = section_end(&all, found, lines.len());
    Some(lines[found.line..end].join("\n"))
}

fn find<'a>(all: &'a [Heading], section: &str) -> Result<Option<&'a Heading>, CompositionError> {
    let wanted = normalize(section);
    let mut matches: Vec<&Heading> = all.iter().filter(|h| h.title.to_lowercase() == wanted).collect();
    if matches.is_empty() {
        matches = all.iter().filter(|h| h.title.to_lowercase().starts_with(&format!("{wanted} "))).collect();
    }
    if matches.len() > 1 {
        return Err(CompositionError::Ambiguous {
            section: section.trim().to_owned(),
            matches: matches.iter().map(|h| h.title.clone()).collect(),
        });
    }
    Ok(matches.first().copied())
}

fn section_end(all: &[Heading], found: &Heading, total: usize) -> usize {
    all.iter().find(|h| h.line > found.line && h.level <= found.level).map_or(total, |h| h.line)
}

/// Quita la sección `section` (con sus subsecciones) de `current`.
pub fn delete_section(current: &str, section: &str) -> Result<String, CompositionError> {
    let all = headings(current);
    let found = find(&all, section)?.ok_or_else(|| CompositionError::Missing(section.trim().to_owned()))?;
    let lines: Vec<&str> = current.lines().collect();
    let end = section_end(&all, found, lines.len());
    let mut kept: Vec<&str> = lines[..found.line].to_vec();
    while kept.last().is_some_and(|line| line.trim().is_empty()) {
        kept.pop();
    }
    if end < lines.len() {
        kept.push("");
        kept.extend(&lines[end..]);
    }
    Ok(format!("{}\n", kept.join("\n").trim_end()))
}

fn compose(current: &str, section: &str, body: &str, mode: ChangeMode) -> Result<String, CompositionError> {
    if mode == ChangeMode::Delete {
        return delete_section(current, section);
    }
    let body = body.trim_matches('\n').trim_end();
    if body.trim().is_empty() {
        return Err(CompositionError::Empty);
    }
    let all = headings(current);
    let found = find(&all, section)?;
    let lines: Vec<&str> = current.lines().collect();
    let starts_with_heading = body.lines().next().and_then(heading_of).is_some();
    let Some(found) = found else {
        let block = if starts_with_heading { body.to_owned() } else { format!("## {}\n\n{body}", section.trim()) };
        let head = current.trim_end();
        return Ok(if head.is_empty() { format!("{block}\n") } else { format!("{head}\n\n{block}\n") });
    };
    let end = section_end(&all, found, lines.len());
    let block = match mode {
        ChangeMode::Delete => unreachable!("se resolvió arriba"),
        ChangeMode::Replace if starts_with_heading => body.to_owned(),
        ChangeMode::Replace => format!("{}\n\n{body}", lines[found.line]),
        ChangeMode::Append => {
            let existing = lines[found.line..end].join("\n");
            // Un elemento de lista se pega a la lista anterior; cualquier otro texto, en párrafo aparte.
            let separator = if body.trim_start().starts_with(['-', '*'])
                || body.trim_start().starts_with(|c: char| c.is_ascii_digit())
            {
                "\n"
            } else {
                "\n\n"
            };
            format!("{}{separator}{body}", existing.trim_end())
        }
    };
    let mut out: Vec<String> = lines[..found.line].iter().map(|l| (*l).to_owned()).collect();
    out.push(block);
    if end < lines.len() {
        out.push(String::new());
        out.extend(lines[end..].iter().map(|l| (*l).to_owned()));
    }
    Ok(format!("{}\n", out.join("\n").trim_end()))
}

impl Proposal {
    /// Construye la propuesta a partir de lo que pidió el modelo y del archivo actual.
    ///
    /// `section` es `complete` (el documento entero) o un título: entonces `text` es sólo esa sección
    /// y ASN compone el documento. Sin archivo actual, una sección forma un documento nuevo.
    #[allow(clippy::too_many_arguments)] // los campos de la llamada propose_change, uno a uno
    pub fn compose(
        initiative: &str,
        document: Document,
        section: &str,
        mode: ChangeMode,
        text: String,
        rationale: String,
        files: Vec<String>,
        current: Option<&str>,
    ) -> Result<Self, CompositionError> {
        let complete = section.trim().eq_ignore_ascii_case(COMPLETE) || section.trim().is_empty();
        let existing = current.unwrap_or_default();
        let new_section = !complete && mode != ChangeMode::Delete && find(&headings(existing), section)?.is_none();
        let (content, change) =
            if complete { (text, None) } else { (compose(existing, section, &text, mode)?, Some(text)) };
        let removed_sections = current.map(|before| removed_sections(before, &content)).unwrap_or_default();
        Ok(Self {
            initiative: initiative.to_owned(),
            document,
            section: if complete { COMPLETE.to_owned() } else { section.trim().to_owned() },
            content,
            rationale,
            files,
            change,
            mode: if complete { ChangeMode::Replace } else { mode },
            new_section,
            removed_sections,
        })
    }

    /// El texto que se muestra en la revisión: la sección propuesta o el documento entero.
    pub fn preview(&self) -> &str {
        self.change.as_deref().unwrap_or(&self.content)
    }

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
        let current_text = std::fs::read_to_string(&target).ok();
        if self.change.is_some()
            && self.mode == ChangeMode::Replace
            && let Some(current) = &current_text
            && let (Some(before), Some(after)) =
                (section_text(current, &self.section), section_text(&self.content, &self.section))
        {
            let (before, after) = (squeeze(&before), squeeze(&after));
            if !before.is_empty() && (after.len() as f64) < (before.len() as f64) * SHRINK_WARNING_BELOW {
                warnings.push(format!(
                    "La sección «{}» pasa de {} a {} caracteres (-{} %): el texto propuesto la reemplaza entera. \
Revisa que no falte contenido; para sólo añadir, el agente debe usar mode=append.",
                    self.section,
                    before.len(),
                    after.len(),
                    100 - (after.len() * 100 / before.len()),
                ));
            }
        }
        if let Some(current) = current_text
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
            change: None,
            mode: ChangeMode::Replace,
            new_section: false,
            removed_sections: Vec::new(),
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

    const SPEC: &str = "# SPEC.md\n\n```toml\nid = \"SPEC-0001\"\n# no es un título\n```\n\n## Resumen\n\nTexto.\n\n## Alcance\n\n- uno\n\n### Fuera de alcance\n\n- dos\n\n## Riesgos\n\n- tres\n";

    #[test]
    fn a_section_body_replaces_only_that_section_and_keeps_its_heading() {
        let out = compose_section(SPEC, "Alcance", "- uno\n- nuevo").unwrap();
        assert_eq!(
            out,
            "# SPEC.md\n\n```toml\nid = \"SPEC-0001\"\n# no es un título\n```\n\n## Resumen\n\nTexto.\n\n## Alcance\n\n- uno\n- nuevo\n\n## Riesgos\n\n- tres\n"
        );
        assert_eq!(removed_sections(SPEC, &out), ["Fuera de alcance"], "la subsección era parte de la sección");
    }

    #[test]
    fn a_body_with_its_own_heading_is_used_as_is_and_the_lookup_ignores_case_and_hashes() {
        let out = compose_section(SPEC, "## riesgos", "## Riesgos\n\n- tres\n- cuatro\n").unwrap();
        assert!(out.ends_with("## Riesgos\n\n- tres\n- cuatro\n"), "{out}");
        assert!(removed_sections(SPEC, &out).is_empty());
    }

    #[test]
    fn an_unknown_section_is_appended_and_a_code_comment_is_not_a_heading() {
        let out = compose_section(SPEC, "Plan de validación", "- make check").unwrap();
        assert!(
            out.starts_with(SPEC.trim_end()) && out.ends_with("\n\n## Plan de validación\n\n- make check\n"),
            "{out}"
        );
        assert!(compose_section(SPEC, "no es un título", "x").unwrap().ends_with("## no es un título\n\nx\n"));
    }

    #[test]
    fn a_task_is_found_by_its_identifier() {
        let tasks = "# TASKS.md\n\n## Tareas\n\n### TASK-X-0001 - Primera\n\nuno\n\n### TASK-X-0002 - Segunda\n\ndos\n";
        let out = compose_section(tasks, "TASK-X-0001", "uno, editado").unwrap();
        assert!(
            out.contains("### TASK-X-0001 - Primera\n\nuno, editado\n\n### TASK-X-0002 - Segunda\n\ndos\n"),
            "{out}"
        );
        let added = compose_section(tasks, "TASK-X-0003", "### TASK-X-0003 - Tercera\n\ntres").unwrap();
        assert!(added.ends_with("dos\n\n### TASK-X-0003 - Tercera\n\ntres\n"), "{added}");
    }

    #[test]
    fn ambiguous_or_empty_sections_are_explained_to_the_model() {
        let doc = "## Notas\n\na\n\n## Notas\n\nb\n";
        let error = compose_section(doc, "Notas", "c").unwrap_err();
        assert!(matches!(error, CompositionError::Ambiguous { .. }) && error.to_string().contains("título exacto"));
        assert_eq!(compose_section(doc, "Otra", "  \n").unwrap_err(), CompositionError::Empty);
    }

    #[test]
    fn a_complete_proposal_that_drops_sections_lists_them() {
        let p = Proposal::compose(
            "demo",
            Document::Spec,
            "complete",
            ChangeMode::Replace,
            "# SPEC.md\n\n## Resumen\n\nTexto.\n".into(),
            "r".into(),
            vec![],
            Some(SPEC),
        )
        .unwrap();
        assert_eq!(p.removed_sections, ["Alcance", "Fuera de alcance", "Riesgos"]);
        assert!(p.change.is_none());
        assert_eq!(p.preview(), p.content);
    }

    #[test]
    fn a_section_proposal_keeps_the_rest_of_the_document_and_shows_only_the_change() {
        let p = Proposal::compose(
            "demo",
            Document::Spec,
            "Riesgos",
            ChangeMode::Replace,
            "- tres\n- cuatro".into(),
            "r".into(),
            vec![],
            Some(SPEC),
        )
        .unwrap();
        assert!(p.removed_sections.is_empty());
        assert_eq!((p.section.as_str(), p.preview()), ("Riesgos", "- tres\n- cuatro"));
        assert!(p.content.contains("## Alcance") && p.content.contains("- cuatro"));
        let fresh = Proposal::compose(
            "demo",
            Document::Spec,
            "Resumen",
            ChangeMode::Replace,
            "nuevo".into(),
            "r".into(),
            vec![],
            None,
        )
        .unwrap();
        assert_eq!(fresh.content, "## Resumen\n\nnuevo\n");
    }

    #[test]
    fn append_adds_to_the_end_of_the_section_without_repeating_it() {
        let out = append_to_section(SPEC, "Alcance", "- nuevo").unwrap();
        assert!(out.contains("### Fuera de alcance\n\n- dos\n- nuevo\n\n## Riesgos"), "{out}");
        assert!(removed_sections(SPEC, &out).is_empty());
        let para = append_to_section(SPEC, "Riesgos", "Nota final.").unwrap();
        assert!(para.ends_with("## Riesgos\n\n- tres\n\nNota final.\n"), "{para}");
        assert!(append_to_section(SPEC, "Nueva", "x").unwrap().ends_with("## Nueva\n\nx\n"));
    }

    #[test]
    fn replacing_a_section_with_much_less_text_is_flagged() {
        let spec = "# SPEC\n\n## Riesgos\n\n- uno largo con bastante texto\n- dos largo con bastante texto\n- tres largo con bastante texto\n\n## Fin\n\nx\n";
        let repo = repo_with_spec(spec);
        let replaced = Proposal::compose(
            "demo",
            Document::Spec,
            "Riesgos",
            ChangeMode::Replace,
            "- nuevo".into(),
            "r".into(),
            vec![],
            Some(spec),
        )
        .unwrap();
        let warnings = replaced.replacement_warnings(repo.path());
        assert!(
            warnings.iter().any(|w| w.contains("La sección «Riesgos» pasa de") && w.contains("mode=append")),
            "{warnings:?}"
        );
        let appended = Proposal::compose(
            "demo",
            Document::Spec,
            "Riesgos",
            ChangeMode::Append,
            "- nuevo".into(),
            "r".into(),
            vec![],
            Some(spec),
        )
        .unwrap();
        assert!(appended.replacement_warnings(repo.path()).is_empty());
        assert_eq!(appended.mode, ChangeMode::Append);
        let unwrapped = spec.replace("- uno largo con bastante texto\n", "- uno largo con\n  bastante texto\n");
        let reflowed = Proposal::compose(
            "demo",
            Document::Spec,
            "Riesgos",
            ChangeMode::Replace,
            "- uno largo con bastante texto\n- dos largo con bastante texto\n- tres largo con bastante texto\n- cuatro"
                .into(),
            "r".into(),
            vec![],
            Some(&unwrapped),
        )
        .unwrap();
        assert!(reflowed.replacement_warnings(repo.path()).is_empty(), "reflujo de líneas no es pérdida");
    }

    #[test]
    fn delete_removes_the_section_and_its_subsections_and_reports_them() {
        let out = delete_section(SPEC, "Alcance").unwrap();
        assert!(out.contains("Texto.\n\n## Riesgos\n\n- tres\n") && !out.contains("Fuera de alcance"), "{out}");
        let p = Proposal::compose(
            "demo",
            Document::Spec,
            "Riesgos",
            ChangeMode::Delete,
            String::new(),
            "r".into(),
            vec![],
            Some(SPEC),
        )
        .unwrap();
        assert_eq!(p.removed_sections, ["Riesgos"]);
        assert!(p.content.trim_end().ends_with("- dos"), "{}", p.content);
        assert_eq!(delete_section(SPEC, "TOML").unwrap_err(), CompositionError::Missing("TOML".into()));
    }

    #[test]
    fn a_section_that_does_not_exist_is_marked_as_new() {
        let p = Proposal::compose(
            "demo",
            Document::Spec,
            "TOML",
            ChangeMode::Replace,
            "x".into(),
            "r".into(),
            vec![],
            Some(SPEC),
        )
        .unwrap();
        assert!(p.new_section);
        let existing = Proposal::compose(
            "demo",
            Document::Spec,
            "Riesgos",
            ChangeMode::Append,
            "- x".into(),
            "r".into(),
            vec![],
            Some(SPEC),
        )
        .unwrap();
        assert!(!existing.new_section);
    }
}
