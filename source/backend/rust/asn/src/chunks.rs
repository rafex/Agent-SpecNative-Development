//! Divide un documento Markdown en los tres niveles enlazados de la estrategia de búsqueda
//! (DEC-0005): documento, título y párrafo. Port de `chunks.py`; los hashes deben coincidir
//! con los del piloto, porque identifican qué texto se vectoriza.
//!
//! - **document**: la clave de entrada. Su texto es el título, el esquema de sus títulos y el
//!   comienzo de su prosa, cortado a `MAX_CHARS`.
//! - **heading**: uno por título, con el texto que cuelga directamente de él.
//! - **paragraph**: cada párrafo bajo un título; uno mayor que `MAX_CHARS` se corta por líneas.
//!
//! Un título dentro de un bloque de código no es un título, y las líneas en blanco dentro de uno no
//! parten un párrafo. Cada título lleva a sus ancestros ("SPEC.md > Requisitos").

use std::sync::LazyLock;

use regex::Regex;
use sha2::{Digest, Sha256};

pub const MAX_CHARS: usize = 1500;
pub const PREAMBLE: &str = "(inicio)";
pub const DOCUMENT: &str = "document";
pub const HEADING_LEVEL: &str = "heading";
pub const PARAGRAPH: &str = "paragraph";

#[allow(clippy::expect_used)]
static HEADING: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(#{1,6})\s+(.+?)\s*#*\s*$").expect("la expresión de títulos es válida"));
#[allow(clippy::expect_used)]
static FENCE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(```|~~~)").expect("la expresión de bloques es válida"));

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    pub level: &'static str,
    pub heading: String,
    pub text: String,
    pub position: usize,
    pub text_hash: String,
    /// Posición del padre en la lista devuelta.
    pub parent: Option<usize>,
}

/// Identidad de lo que se vectorizaría. Igual para un título de un solo párrafo y su párrafo.
pub fn content_hash(heading: &str, text: &str) -> String {
    let digest = Sha256::digest(format!("{heading}\n{text}").as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn char_len(text: &str) -> usize {
    text.chars().count()
}

fn first_chars(text: &str, limit: usize) -> String {
    text.chars().take(limit).collect()
}

/// Divide por los separadores de línea de `str.splitlines()` de Python, sin la cadena vacía final.
fn split_lines(text: &str) -> Vec<&str> {
    let is_break = |c: char| matches!(c, '\n' | '\r' | '\x0b' | '\x0c' | '\x1c'..='\x1e' | '\u{85}' | '\u{2028}' | '\u{2029}');
    let mut lines = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((index, c)) = chars.next() {
        if !is_break(c) {
            continue;
        }
        lines.push(&text[start..index]);
        start = index + c.len_utf8();
        if c == '\r' && matches!(chars.peek(), Some((_, '\n'))) {
            chars.next();
            start += 1;
        }
    }
    if start < text.len() {
        lines.push(&text[start..]);
    }
    lines
}

/// Corta un párrafo demasiado grande por líneas, y dentro de una línea sólo si no queda otra.
fn cut(paragraph: &str, limit: usize) -> Vec<String> {
    let mut pieces = Vec::new();
    let mut current = String::new();
    for line in paragraph.split('\n') {
        let mut line = line.to_string();
        while char_len(&line) > limit {
            if !current.is_empty() {
                pieces.push(std::mem::take(&mut current));
            }
            pieces.push(first_chars(&line, limit));
            line = line.chars().skip(limit).collect();
        }
        if !current.is_empty() && char_len(&current) + 1 + char_len(&line) > limit {
            pieces.push(std::mem::replace(&mut current, line));
        } else if current.is_empty() {
            current = line;
        } else {
            current = format!("{current}\n{line}");
        }
    }
    if !current.is_empty() {
        pieces.push(current);
    }
    pieces
}

/// Bloques separados por líneas en blanco; un bloque de código nunca se parte.
fn paragraphs_of(lines: &[&str]) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    let mut in_fence = false;
    for line in lines {
        if FENCE.is_match(line) {
            in_fence = !in_fence;
        }
        if line.trim().is_empty() && !in_fence {
            if !current.is_empty() {
                blocks.push(current.join("\n").trim().to_string());
                current.clear();
            }
        } else {
            current.push(line);
        }
    }
    if !current.is_empty() {
        blocks.push(current.join("\n").trim().to_string());
    }
    blocks.into_iter().filter(|block| !block.is_empty()).collect()
}

/// El primer título de nivel 1 y los `(ruta del título, líneas)` de cada sección.
fn sections_of(text: &str) -> (Option<String>, Vec<(String, Vec<&str>)>) {
    let mut sections = Vec::new();
    let mut stack: Vec<(usize, String)> = Vec::new();
    let mut title = None;
    let mut heading = PREAMBLE.to_string();
    let mut lines: Vec<&str> = Vec::new();
    let mut in_fence = false;
    for line in split_lines(text) {
        if FENCE.is_match(line) {
            in_fence = !in_fence;
        }
        let matched = if in_fence { None } else { HEADING.captures(line) };
        let Some(captures) = matched else {
            lines.push(line);
            continue;
        };
        sections.push((std::mem::replace(&mut heading, String::new()), std::mem::take(&mut lines)));
        let level = captures[1].len();
        let name = captures[2].to_string();
        if level == 1 && title.is_none() {
            title = Some(name.clone());
        }
        while stack.last().is_some_and(|(top, _)| *top >= level) {
            stack.pop();
        }
        stack.push((level, name));
        heading = stack.iter().map(|(_, name)| name.as_str()).collect::<Vec<_>>().join(" > ");
    }
    sections.push((heading, lines));
    (title, sections)
}

/// Primer párrafo de prosa del documento, saltando bloques de código como los metadatos.
fn opening(sections: &[(String, Vec<String>)]) -> String {
    sections
        .iter()
        .flat_map(|(_, paragraphs)| paragraphs)
        .find(|paragraph| !FENCE.is_match(paragraph))
        .cloned()
        .unwrap_or_default()
}

/// El fragmento del documento primero; luego cada título seguido de sus párrafos.
pub fn split_document(text: &str, fallback_title: &str, max_chars: usize) -> Vec<Chunk> {
    let (title, sections) = sections_of(text);
    let title = title.unwrap_or_else(|| fallback_title.to_string());
    let parsed: Vec<(String, Vec<String>)> = sections
        .into_iter()
        .map(|(heading, lines)| (heading, paragraphs_of(&lines)))
        .filter(|(_, paragraphs)| !paragraphs.is_empty())
        .collect();
    let outline = parsed
        .iter()
        .filter(|(heading, _)| heading != PREAMBLE)
        .map(|(heading, _)| heading.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let document_text = first_chars(
        &[outline, opening(&parsed)].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n\n"),
        max_chars,
    );

    let mut chunks = vec![Chunk {
        level: DOCUMENT,
        heading: title.clone(),
        text_hash: content_hash(&title, &document_text),
        text: document_text,
        position: 0,
        parent: None,
    }];
    let add = |chunks: &mut Vec<Chunk>, level: &'static str, heading: &str, body: String, parent: usize| -> usize {
        let position = chunks.len();
        chunks.push(Chunk {
            level,
            heading: heading.to_string(),
            text_hash: content_hash(heading, &body),
            text: body,
            position,
            parent: Some(parent),
        });
        position
    };

    for (heading, paragraphs) in &parsed {
        let own_text = first_chars(&paragraphs.join("\n\n"), max_chars);
        let section = add(&mut chunks, HEADING_LEVEL, heading, own_text, 0);
        for paragraph in paragraphs {
            let pieces = if char_len(paragraph) > max_chars { cut(paragraph, max_chars) } else { vec![paragraph.clone()] };
            for piece in pieces {
                add(&mut chunks, PARAGRAPH, heading, piece, section);
            }
        }
    }
    chunks
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = "# Título\n\nIntro de la spec.\n\n## Requisitos\n\nPrimer requisito.\n\nSegundo requisito.\n\n### Detalle\n\nTexto del detalle.\n";

    fn levels(chunks: &[Chunk]) -> Vec<(&'static str, &str)> {
        chunks.iter().map(|c| (c.level, c.heading.as_str())).collect()
    }

    #[test]
    fn a_document_is_split_into_document_headings_and_paragraphs_linked_by_parent() {
        let chunks = split_document(DOC, "SPEC", MAX_CHARS);
        assert_eq!(
            levels(&chunks),
            vec![
                ("document", "Título"),
                ("heading", "Título"),
                ("paragraph", "Título"),
                ("heading", "Título > Requisitos"),
                ("paragraph", "Título > Requisitos"),
                ("paragraph", "Título > Requisitos"),
                ("heading", "Título > Requisitos > Detalle"),
                ("paragraph", "Título > Requisitos > Detalle"),
            ]
        );
        assert_eq!(chunks[0].parent, None);
        assert_eq!(chunks[1].parent, Some(0));
        assert_eq!(chunks[2].parent, Some(1));
        assert_eq!(chunks[5].parent, Some(3));
        // El documento resume: esquema de títulos y la primera prosa.
        assert_eq!(chunks[0].text, "Título\nTítulo > Requisitos\nTítulo > Requisitos > Detalle\n\nIntro de la spec.");
        assert_eq!(chunks[3].text, "Primer requisito.\n\nSegundo requisito.");
    }

    #[test]
    fn headings_inside_fenced_blocks_are_not_headings_and_fences_are_never_split() {
        let text = "# A\n\n```\n# no es título\n\nni se parte\n```\n\nDespués.\n";
        let chunks = split_document(text, "x", MAX_CHARS);
        let paragraphs: Vec<&str> = chunks.iter().filter(|c| c.level == PARAGRAPH).map(|c| c.text.as_str()).collect();
        assert_eq!(paragraphs, vec!["```\n# no es título\n\nni se parte\n```", "Después."]);
        assert!(chunks.iter().all(|c| !c.heading.contains("no es título")));
        // El comienzo del documento salta el bloque de código (metadatos) y toma la prosa.
        assert!(chunks[0].text.ends_with("Después."), "{}", chunks[0].text);
    }

    #[test]
    fn text_before_the_first_title_goes_under_the_preamble_and_a_missing_title_uses_the_fallback() {
        let chunks = split_document("Sólo prosa.\n", "notas", MAX_CHARS);
        assert_eq!(chunks[0].heading, "notas");
        assert_eq!(chunks[1].heading, PREAMBLE);
        assert_eq!(chunks[0].text, "Sólo prosa.", "el preámbulo no entra en el esquema de títulos");
    }

    #[test]
    fn an_oversized_paragraph_is_cut_at_line_boundaries_and_then_inside_a_line() {
        let long_line = "x".repeat(25);
        let text = format!("# T\n\nuno\ndos\n{long_line}\ntres\n");
        let pieces: Vec<String> = split_document(&text, "t", 10)
            .into_iter()
            .filter(|c| c.level == PARAGRAPH)
            .map(|c| c.text)
            .collect();
        assert_eq!(pieces, vec!["uno\ndos", "xxxxxxxxxx", "xxxxxxxxxx", "xxxxx\ntres"]);
    }

    #[test]
    fn limits_count_characters_and_not_bytes() {
        let chunks = split_document("# T\n\náéíóúñ\n", "t", 4);
        let paragraph = chunks.iter().find(|c| c.level == PARAGRAPH).unwrap();
        assert_eq!(paragraph.text, "áéíó");
    }

    #[test]
    fn the_hash_is_the_sha256_of_heading_newline_text() {
        // sha256("a\nb") calculado con el piloto: hashlib.sha256(b"a\nb").hexdigest()
        assert_eq!(content_hash("a", "b"), "7e18f737311b2dc3b2f269dd78396b0351f14fb66efa879f768cb23181883c78");
    }

    #[test]
    fn splitlines_follows_python() {
        assert_eq!(split_lines("a\r\nb\rc\nd"), vec!["a", "b", "c", "d"]);
        assert_eq!(split_lines("a\n"), vec!["a"]);
        assert_eq!(split_lines("a\n\nb"), vec!["a", "", "b"]);
        assert_eq!(split_lines(""), Vec::<&str>::new());
    }
}
