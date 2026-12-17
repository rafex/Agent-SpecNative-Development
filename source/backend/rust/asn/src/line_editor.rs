//! Edición de línea de la sesión interactiva (TASK-AGENTE-SPECNATIV-0043).
//!
//! En un terminal, `asn` lee con rustyline: cursor, atajos de Emacs, historial de la sesión con
//! las flechas y autocompletado con Tab de los comandos `/` y de las palabras que ofrezca cada
//! pregunta (las iniciativas). Sin terminal se sigue leyendo stdin tal cual, como en los guiones.

use rustyline::completion::Completer;
use rustyline::error::ReadlineError;
use rustyline::highlight::Highlighter;
use rustyline::hint::Hinter;
use rustyline::history::DefaultHistory;
use rustyline::validate::Validator;
use rustyline::{Context, Editor, Helper};

/// Comandos de la sesión que se autocompletan al empezar la línea con `/`.
pub const SLASH_COMMANDS: &[&str] =
    &["/approve", "/cancel", "/edit", "/exit", "/help", "/model", "/quit", "/reject", "/retry", "/skip", "/template"];

/// Candidatos para la palabra bajo el cursor: posición donde empieza y sustituciones.
///
/// Una línea que empieza por `/` completa comandos. Si no, la palabra bajo el cursor se compara
/// con `words` sin distinguir mayúsculas: primero las que empiezan por ella y después las que la
/// contienen como subsecuencia (como el `FuzzyWordCompleter` que usaba el piloto).
pub fn complete(line: &str, pos: usize, words: &[String]) -> (usize, Vec<String>) {
    let before = line.get(..pos).unwrap_or(line);
    if before.starts_with('/') && !before.contains(char::is_whitespace) {
        let found = SLASH_COMMANDS.iter().filter(|c| c.starts_with(before)).map(|c| (*c).to_string()).collect();
        return (0, found);
    }
    let start =
        before.rfind(char::is_whitespace).map_or(0, |i| i + before[i..].chars().next().map_or(1, char::len_utf8));
    let typed = before[start..].to_lowercase();
    let mut prefixed = Vec::new();
    let mut fuzzy = Vec::new();
    for word in words {
        let lowered = word.to_lowercase();
        if lowered.starts_with(&typed) {
            prefixed.push(word.clone());
        } else if is_subsequence(&typed, &lowered) {
            fuzzy.push(word.clone());
        }
    }
    prefixed.extend(fuzzy);
    (start, prefixed)
}

fn is_subsequence(needle: &str, haystack: &str) -> bool {
    let mut rest = haystack.chars();
    needle.chars().all(|wanted| rest.any(|c| c == wanted))
}

/// Ayudante de rustyline con las palabras de la pregunta en curso.
#[derive(Default)]
pub struct LineHelper {
    pub words: Vec<String>,
}

impl Completer for LineHelper {
    type Candidate = String;

    fn complete(&self, line: &str, pos: usize, _: &Context<'_>) -> rustyline::Result<(usize, Vec<String>)> {
        Ok(complete(line, pos, &self.words))
    }
}

impl Hinter for LineHelper {
    type Hint = String;
}
impl Highlighter for LineHelper {}
impl Validator for LineHelper {}
impl Helper for LineHelper {}

/// Lector con edición de línea; `None` si no se pudo preparar el terminal.
pub struct LineEditor {
    editor: Editor<LineHelper, DefaultHistory>,
}

impl LineEditor {
    pub fn new() -> Option<Self> {
        let mut editor = Editor::<LineHelper, DefaultHistory>::new().ok()?;
        editor.set_helper(Some(LineHelper::default()));
        Some(Self { editor })
    }

    /// Una línea; Ctrl-C la descarta (respuesta vacía) y Ctrl-D termina la entrada.
    pub fn read(&mut self, prompt: &str, words: &[String]) -> Option<String> {
        if let Some(helper) = self.editor.helper_mut() {
            helper.words = words.to_vec();
        }
        // rustyline no admite saltos de línea en el prompt: se imprimen antes.
        let prompt = match prompt.rsplit_once('\n') {
            Some((lead, last)) => {
                println!("{lead}");
                last
            }
            None => prompt,
        };
        match self.editor.readline(prompt) {
            Ok(line) => {
                if !line.trim().is_empty() {
                    let _ = self.editor.add_history_entry(line.as_str());
                }
                Some(line)
            }
            Err(ReadlineError::Interrupted) => Some(String::new()),
            Err(_) => None,
        }
    }
}

/// Markdown para el terminal con `mdcat` si está instalado; si no, el texto tal cual.
pub fn render_markdown(markdown: &str) -> String {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let rendered = Command::new("mdcat")
        .args(["--ansi", "--no-pager", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()
        .and_then(|mut child| {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(markdown.as_bytes());
            }
            child.wait_with_output().ok()
        })
        .filter(|output| output.status.success() && !output.stdout.is_empty())
        .and_then(|output| String::from_utf8(output.stdout).ok());
    rendered.map_or_else(|| markdown.to_string(), |text| text.trim_end_matches('\n').to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|w| (*w).to_string()).collect()
    }

    #[test]
    fn a_leading_slash_completes_commands_only() {
        assert_eq!(complete("/re", 3, &words(&["/reset"])), (0, words(&["/reject", "/retry"])));
        assert_eq!(complete("/", 1, &[]).1.len(), SLASH_COMMANDS.len());
        assert_eq!(complete("/help me", 8, &[]).1, Vec::<String>::new(), "tras un espacio ya no es un comando");
    }

    #[test]
    fn words_match_by_prefix_first_and_then_by_subsequence_ignoring_case() {
        let initiatives = words(&["agente-specnative", "Agenda", "migrar-api", "pagos"]);
        assert_eq!(complete("ag", 2, &initiatives), (0, words(&["agente-specnative", "Agenda", "pagos"])));
        assert_eq!(complete("mapi", 4, &initiatives).1, words(&["migrar-api"]));
        assert_eq!(complete("", 0, &initiatives).1, initiatives);
    }

    #[test]
    fn only_the_word_under_the_cursor_is_replaced() {
        let initiatives = words(&["pagos"]);
        assert_eq!(complete("usa pa", 6, &initiatives), (4, words(&["pagos"])));
        assert_eq!(complete("añadí pa", "añadí pa".len(), &initiatives), ("añadí ".len(), words(&["pagos"])));
    }
}
