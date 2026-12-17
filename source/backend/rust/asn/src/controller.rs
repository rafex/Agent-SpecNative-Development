//! Controlador interactivo de la CLI: elige la iniciativa, conduce la conversación y exige
//! confirmación antes de cualquier escritura. Los fallos del modelo son recuperables
//! (`/retry`, `/edit`, `/skip`); los de aprobación dejan la propuesta pendiente.

use std::collections::BTreeSet;
use std::fs;
use std::io::{BufRead, Write};
use std::sync::Arc;

use crate::agent::AgentError;
use crate::config::{Config, effective_reasoning_effort};
use crate::domain::ChangeMode;
use crate::failure_log::{Failure, FailureLog};
use crate::history::History;
use crate::line_editor::{LineEditor, render_markdown};
use crate::mcp::{Connector, SpecNativeMcp, no_arguments};
use crate::model::{BuiltModel, ModelError};
use crate::ports::{McpError, McpPort};
use crate::session::{
    Action, AgentSession, SessionError, SessionResponse, Status, deletion_notice, required_tools_for,
    validation_passed, value_text,
};

pub const PROPOSAL_PREVIEW_CHARS: usize = 3000;

/// Entrada y salida del usuario; en pruebas se reemplaza por un guion.
pub trait Terminal {
    fn say(&mut self, text: &str);
    /// Una línea del usuario, o `None` si la entrada terminó.
    fn read_line(&mut self, prompt: &str) -> Option<String>;
    /// Como [`Terminal::read_line`], ofreciendo `words` para autocompletar en un terminal.
    fn read_line_completing(&mut self, prompt: &str, words: &[String]) -> Option<String> {
        let _ = words;
        self.read_line(prompt)
    }
    /// Texto Markdown; un terminal puede darle formato.
    fn say_markdown(&mut self, markdown: &str) {
        self.say(markdown);
    }
    /// Si la entrada es un terminal interactivo.
    fn interactive(&self) -> bool {
        false
    }
}

impl<T: Terminal + ?Sized> Terminal for &mut T {
    fn say(&mut self, text: &str) {
        (**self).say(text);
    }
    fn read_line(&mut self, prompt: &str) -> Option<String> {
        (**self).read_line(prompt)
    }
    fn read_line_completing(&mut self, prompt: &str, words: &[String]) -> Option<String> {
        (**self).read_line_completing(prompt, words)
    }
    fn say_markdown(&mut self, markdown: &str) {
        (**self).say_markdown(markdown);
    }
    fn interactive(&self) -> bool {
        (**self).interactive()
    }
}

/// Terminal real: con edición de línea si stdin y stdout son un terminal, si no stdin tal cual.
#[derive(Default)]
pub struct StdTerminal {
    editor: Option<LineEditor>,
    editor_failed: bool,
}

impl StdTerminal {
    fn editor(&mut self) -> Option<&mut LineEditor> {
        if self.editor.is_none() && !self.editor_failed && self.interactive() {
            self.editor = LineEditor::new();
            self.editor_failed = self.editor.is_none();
        }
        self.editor.as_mut()
    }
}

impl Terminal for StdTerminal {
    fn say(&mut self, text: &str) {
        println!("{text}");
    }

    fn read_line(&mut self, prompt: &str) -> Option<String> {
        self.read_line_completing(prompt, &[])
    }

    fn read_line_completing(&mut self, prompt: &str, words: &[String]) -> Option<String> {
        if let Some(editor) = self.editor() {
            return editor.read(prompt, words);
        }
        print!("{prompt}");
        let _ = std::io::stdout().flush();
        let mut line = String::new();
        match std::io::stdin().lock().read_line(&mut line) {
            Ok(0) | Err(_) => None,
            Ok(_) => Some(line.trim_end_matches(['\n', '\r']).to_owned()),
        }
    }

    fn say_markdown(&mut self, markdown: &str) {
        if self.interactive() {
            println!("{}", render_markdown(markdown));
        } else {
            println!("{markdown}");
        }
    }

    fn interactive(&self) -> bool {
        use std::io::IsTerminal;
        std::io::stdin().is_terminal() && std::io::stdout().is_terminal()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ControllerError {
    #[error("Debes indicar una iniciativa.")]
    InitiativeRequired,
    #[error("Debes seleccionar una de las iniciativas existentes sugeridas.")]
    InitiativeNotChosen,
    #[error(transparent)]
    Model(#[from] ModelError),
    #[error(transparent)]
    Session(#[from] SessionError),
    #[error(transparent)]
    Mcp(#[from] McpError),
}

/// Insertar, borrar o sustituir exactamente un carácter.
pub fn one_edit_apart(left: &str, right: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (left.chars().collect(), right.chars().collect());
    if a == b || a.len().abs_diff(b.len()) > 1 {
        return false;
    }
    let (mut i, mut j, mut edits) = (0, 0, 0);
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            i += 1;
            j += 1;
            continue;
        }
        edits += 1;
        if edits > 1 {
            return false;
        }
        match a.len().cmp(&b.len()) {
            std::cmp::Ordering::Greater => i += 1,
            std::cmp::Ordering::Less => j += 1,
            std::cmp::Ordering::Equal => {
                i += 1;
                j += 1;
            }
        }
    }
    if i < a.len() || j < b.len() {
        edits += 1;
    }
    edits == 1
}

pub struct Controller<T: Terminal> {
    config: Config,
    term: T,
    failures: Arc<FailureLog>,
    history: Arc<dyn History>,
    api_key: Option<String>,
}

impl<T: Terminal> Controller<T> {
    pub fn new(config: Config, term: T, failures: Arc<FailureLog>, history: Arc<dyn History>) -> Self {
        Self { config, term, failures, history, api_key: None }
    }

    /// La credencial, sólo para ocultarla de los registros de fallas.
    #[must_use]
    pub fn with_api_key(mut self, api_key: Option<String>) -> Self {
        self.api_key = api_key;
        self
    }

    pub fn terminal(&self) -> &T {
        &self.term
    }

    fn say(&mut self, text: &str) {
        self.term.say(text);
    }

    fn confirm(&mut self, prompt: &str) -> bool {
        self.term
            .read_line(&format!("{prompt} [s/N] "))
            .is_some_and(|answer| matches!(answer.trim().to_lowercase().as_str(), "s" | "si" | "sí" | "y" | "yes"))
    }

    /// La eliminación de secciones se confirma escribiendo la palabra, no con un «s» rápido.
    fn confirm_deletions(&mut self) -> bool {
        self.term
            .read_line("Para eliminar esas secciones escribe «eliminar» (cualquier otra respuesta la rechaza): ")
            .is_some_and(|answer| answer.trim().eq_ignore_ascii_case("eliminar"))
    }

    fn record(&self, failure: Failure<'_>) {
        let failure = failure.api_key(self.api_key.as_deref()).endpoint(self.config.api_base.as_deref());
        self.failures.record(&failure);
    }

    fn existing_initiatives(&self) -> Vec<String> {
        let mut names = BTreeSet::new();
        for (directory, artifact) in [("spec-native/specs", "SPEC.md"), ("spec-native/tasks", "TASKS.md")] {
            let Ok(entries) = fs::read_dir(self.config.repo.join(directory)) else { continue };
            for entry in entries.flatten() {
                if entry.path().is_dir() && entry.path().join(artifact).is_file() {
                    names.insert(entry.file_name().to_string_lossy().into_owned());
                }
            }
        }
        let mut names: Vec<String> = names.into_iter().collect();
        names.sort_by_key(|name| name.to_lowercase());
        names
    }

    pub fn choose_initiative(&mut self) -> Result<String, ControllerError> {
        let initiatives = self.existing_initiatives();
        if initiatives.is_empty() {
            self.say("No hay iniciativas existentes. Puedes escribir un slug nuevo.");
        } else {
            self.say(&format!("Iniciativas disponibles: {}", initiatives.join(", ")));
        }
        let value = self
            .term
            .read_line_completing("Iniciativa (slug nuevo o existente): ", &initiatives)
            .unwrap_or_default()
            .trim()
            .to_owned();
        if value.is_empty() {
            return Err(ControllerError::InitiativeRequired);
        }
        let lowered = value.to_lowercase();
        if let Some(exact) = initiatives.iter().find(|i| i.to_lowercase() == lowered) {
            return Ok(exact.clone());
        }
        let similar: Vec<String> =
            initiatives.iter().filter(|i| one_edit_apart(&lowered, &i.to_lowercase())).cloned().collect();
        if !similar.is_empty() {
            self.say(&format!("Iniciativa(s) existente(s) con nombre parecido: {}", similar.join(", ")));
            if !self.confirm(&format!("¿Crear `{value}` de todas formas? Se creará una iniciativa distinta")) {
                if similar.len() == 1 {
                    return Ok(similar[0].clone());
                }
                let chosen = self
                    .term
                    .read_line(&format!("Escribe el slug que quieres usar ({}): ", similar.join(", ")))
                    .unwrap_or_default();
                return similar
                    .iter()
                    .find(|i| i.to_lowercase() == chosen.trim().to_lowercase())
                    .cloned()
                    .ok_or(ControllerError::InitiativeNotChosen);
            }
        }
        Ok(value)
    }

    async fn run_preflight<C: Connector>(&mut self, mcp: &SpecNativeMcp<C>) -> Result<bool, ControllerError> {
        let validation = value_text(&mcp.call("validate", no_arguments()).await?);
        self.say(&validation);
        let passed = validation_passed(&validation);
        if !passed {
            self.record(
                Failure::new("preflight", &std::io::Error::other(validation.clone())).model(&self.config.model),
            );
        }
        Ok(passed)
    }

    /// Conduce la sesión hasta `/quit`. Devuelve el código de salida.
    pub async fn run<C: Connector>(
        &mut self,
        mcp: Arc<SpecNativeMcp<C>>,
        build_model: impl FnOnce() -> Result<BuiltModel, ModelError>,
        initiative: Option<&str>,
        preflight: bool,
    ) -> Result<i32, ControllerError> {
        if preflight && !self.run_preflight(&mcp).await? {
            self.say("Preflight SpecNative falló; no se inició el modelo ni se modificaron archivos.");
            return Ok(2);
        }
        let initiative = match initiative {
            Some(name) => name.to_owned(),
            None => self.choose_initiative()?,
        };
        let session = AgentSession::from_mcp(
            self.config.clone(),
            &initiative,
            mcp,
            build_model()?,
            self.history.clone(),
            None,
            false,
        )
        .await?;
        let model_id = session.model_id().to_owned();
        self.say(&format!("Modelo activo: {}", if model_id.is_empty() { "desconocido" } else { &model_id }));
        if let Some(path) = session.eval_log_path() {
            self.say(&format!("Eval de llamadas al modelo: {}", path.display()));
        }
        self.say("ASN iniciado. Usa /help para ayuda o /quit (también /exit) para cerrar ASN.");
        let code = self.conversation(&session, &model_id).await;
        session.close().await;
        code
    }

    async fn conversation<C: Connector>(
        &mut self,
        session: &AgentSession<C>,
        model_id: &str,
    ) -> Result<i32, ControllerError> {
        let mut failed_message: Option<String> = None;
        let mut approval_token: Option<String> = None;
        loop {
            let Some(line) = self.term.read_line_completing("\n> ", &[]) else { return Ok(0) };
            let mut message = line.trim().to_owned();
            match message.as_str() {
                "/quit" | "/exit" => return Ok(0),
                "/help" => {
                    self.term.say_markdown(crate::project_setup::HELP_TEXT);
                    continue;
                }
                "/model" => {
                    self.say(&format!("Modelo activo en esta sesión: {model_id}"));
                    continue;
                }
                "" => continue,
                _ => {}
            }

            if let Some(token) = approval_token.clone() {
                match message.as_str() {
                    "/approve" => {
                        if self.apply(session, &token, model_id).await {
                            approval_token = None;
                        } else {
                            self.say("La propuesta sigue pendiente. Reintenta con /approve, usa /reject o /help.");
                        }
                    }
                    "/reject" => {
                        let text = session.reject(&token)?.text;
                        self.say(&text);
                        approval_token = None;
                    }
                    _ => self.say(
                        "Hay una propuesta aprobada cuya escritura falló. Usa /approve para reintentar o /reject \
para descartarla.",
                    ),
                }
                continue;
            }

            if let Some(failed) = failed_message.clone() {
                match message.as_str() {
                    "/skip" => {
                        failed_message = None;
                        self.say("Turno fallido descartado; la sesión sigue activa.");
                        continue;
                    }
                    "/edit" => {
                        let replacement = self
                            .term
                            .read_line("Nuevo mensaje (vacío o /cancel para conservar el anterior): ")
                            .unwrap_or_default();
                        let replacement = replacement.trim();
                        if replacement.is_empty() || replacement == "/cancel" {
                            self.say("Se conserva el mensaje fallido. Usa /retry o /skip.");
                        } else {
                            failed_message = Some(replacement.to_owned());
                            self.say(
                                "Mensaje pendiente actualizado. Usa /retry para enviarlo o /skip para descartarlo.",
                            );
                        }
                        continue;
                    }
                    "/retry" => message = failed,
                    _ => {
                        self.say(
                            "Hay un turno fallido pendiente. Usa /retry, /edit o /skip antes de escribir otro mensaje.",
                        );
                        continue;
                    }
                }
            }

            let result = match session.message(&message).await {
                Ok(result) => result,
                Err(SessionError::Agent(error)) => {
                    self.report_agent_failure(&error, model_id);
                    failed_message = Some(message);
                    continue;
                }
                Err(other) => return Err(other.into()),
            };
            failed_message = None;
            if let Some(warning) = &result.memory_warning {
                self.say(&format!("Aviso de memoria: {warning}"));
            }
            self.say(&result.text);
            if result.status != Status::ApprovalRequired {
                continue;
            }
            for proposal in result.proposals.iter().flatten() {
                self.say(&format!("\n[{}/{}] {}", proposal.document.as_str(), proposal.section, proposal.rationale));
                if proposal.change.is_some() {
                    let line = match proposal.mode {
                        _ if proposal.new_section => {
                            format!("Añade la sección nueva «{}» al final del documento.", proposal.section)
                        }
                        ChangeMode::Append => format!("Añade al final de la sección «{}».", proposal.section),
                        ChangeMode::Replace => format!("Reemplaza sólo la sección «{}».", proposal.section),
                        ChangeMode::Delete => format!("Elimina la sección «{}».", proposal.section),
                    };
                    self.say(&format!("{line} El resto del documento se conserva."));
                }
                let preview = proposal.preview();
                if !preview.trim().is_empty() {
                    self.say(&preview.chars().take(PROPOSAL_PREVIEW_CHARS).collect::<String>());
                }
                if preview.chars().count() > PROPOSAL_PREVIEW_CHARS {
                    self.say(&format!(
                        "[… vista previa: se muestran {PROPOSAL_PREVIEW_CHARS} de {} caracteres …]",
                        preview.chars().count()
                    ));
                }
                for warning in proposal.replacement_warnings(&self.config.repo) {
                    self.say(&format!("⚠ {warning}"));
                }
            }
            let Some(token) = result.approval_token.clone() else { continue };
            approval_token = Some(token.clone());
            let backend = self.announce_backend(session, &result);
            self.say(&format!("Al aprobar, ASN usará: {backend}."));
            let deletions = deletion_notice(result.proposals.as_deref().unwrap_or_default());
            if let Some(text) = &deletions {
                self.say(&format!("⚠ {text}"));
            }
            if self.confirm("¿Confirmar la propuesta?") && (deletions.is_none() || self.confirm_deletions()) {
                if self.apply(session, &token, model_id).await {
                    approval_token = None;
                } else {
                    self.say("La propuesta sigue pendiente. Usa /approve para reintentar o /reject para descartarla.");
                }
            } else {
                let text = session.reject(&token)?.text;
                self.say(&text);
                approval_token = None;
            }
        }
    }

    fn announce_backend<C: Connector>(&self, session: &AgentSession<C>, result: &SessionResponse) -> &'static str {
        let proposals = result.proposals.clone().unwrap_or_default();
        let required = required_tools_for(result.action.unwrap_or(Action::Proposals), &proposals);
        session.approval_backend_for(&required)
    }

    /// Aplica la propuesta pendiente; `false` si falló y debe seguir pendiente.
    async fn apply<C: Connector>(&mut self, session: &AgentSession<C>, token: &str, model_id: &str) -> bool {
        // Sólo se llega aquí con la propuesta confirmada, incluida la eliminación de secciones si la había.
        match session.approve_with(token, true).await {
            Ok(applied) => {
                self.say(&applied.text);
                self.say(applied.validation.as_deref().unwrap_or_default());
                self.say(applied.health_check.as_deref().unwrap_or_default());
                self.say(&format!(
                    "Escritura realizada mediante: {}",
                    applied.approval_backend.as_deref().unwrap_or("MCP")
                ));
                true
            }
            Err(error) => {
                self.record(Failure::new("approval", &error).model(model_id).error_type("ApprovalError"));
                self.say(&format!("No se pudo aplicar la propuesta: {error}"));
                false
            }
        }
    }

    fn report_agent_failure(&mut self, error: &AgentError, model_id: &str) {
        let effort = effective_reasoning_effort(&self.config, Some(model_id));
        let attempts = match error {
            AgentError::EmptyOutput(empty) => empty.attempts,
            AgentError::Prompt(_) => 1,
        };
        self.record(
            Failure::new("agent_generation", error)
                .model(model_id)
                .reasoning_effort(effort.as_deref())
                .attempts(attempts)
                .error_type(match error {
                    AgentError::EmptyOutput(_) => "EmptyModelOutputError",
                    AgentError::Prompt(_) => "AgentGenerationError",
                }),
        );
        match error {
            AgentError::EmptyOutput(empty) => self.say(&format!(
                "Error del modelo ({model_id}): {empty} ASN agotó el turno tras {attempts} intento(s). El texto queda \
en memoria para recuperarlo."
            )),
            AgentError::Prompt(detail) => self.say(&format!(
                "Error del modelo ({model_id}): {detail}\nASN requiere un modelo y endpoint compatibles con tool \
calling. El turno queda recuperable en esta sesión."
            )),
        }
        self.say(
            "Usa /retry para repetir, /edit para corregir el mensaje o /skip para descartarlo. /model muestra el \
modelo activo.",
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_edit_matches_insertions_deletions_and_substitutions_only() {
        assert!(one_edit_apart("portal", "portall"));
        assert!(one_edit_apart("portal", "portl"));
        assert!(one_edit_apart("portal", "portel"));
        assert!(!one_edit_apart("portal", "portal"));
        assert!(!one_edit_apart("portal", "portel2"));
        assert!(!one_edit_apart("portal", "pxrtel"));
        assert!(!one_edit_apart("a", "abc"));
        assert!(one_edit_apart("añ", "an"));
    }
}
