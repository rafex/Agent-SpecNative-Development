//! Busca en el índice del proyecto por palabras (FTS5) y devuelve párrafos con su procedencia.
//! Port de `project_search.py`.

use std::collections::HashSet;
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use rusqlite::{Connection, OpenFlags};

use crate::project_index::index_path;

const HEADING_WEIGHT: f64 = 5.0;
const TEXT_WEIGHT: f64 = 1.0;

#[allow(clippy::expect_used)]
static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\w+").expect("la expresión de palabras es válida"));
#[allow(clippy::expect_used)]
static IDENTIFIER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\w+(?:-\w+)+").expect("la expresión de identificadores es válida"));

/// El índice no existe o se construyó antes de que existiera la búsqueda.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct IndexNotReady(pub String);

#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub path: String,
    pub heading: String,
    pub snippet: String,
    pub score: f64,
    pub kind: String,
    pub doc_id: Option<String>,
}

fn unique<'a>(matches: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let mut seen = HashSet::new();
    matches.filter(|item| seen.insert(*item)).collect()
}

/// Convierte texto libre en una consulta FTS5 segura: cada palabra, más cada identificador con
/// guiones como frase. Las palabras van entre comillas para que `-`, `:` o `"` (sintaxis de FTS5)
/// en algo como `TASK-BASE-0003` no rompan ni cambien la consulta. Los términos se unen con OR y
/// se ordenan por bm25, de modo que las palabras raras pesan más que las comunes.
pub fn fts_query(text: &str) -> Option<String> {
    let words = unique(WORD.find_iter(text).map(|m| m.as_str()));
    if words.is_empty() {
        return None;
    }
    let phrases: Vec<String> = unique(IDENTIFIER.find_iter(text).map(|m| m.as_str()))
        .into_iter()
        .map(|identifier| WORD.find_iter(identifier).map(|m| m.as_str()).collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>();
    let mut seen = HashSet::new();
    let phrases = phrases.into_iter().filter(|phrase| seen.insert(phrase.clone()));
    let terms: Vec<String> =
        words.iter().map(|w| format!("\"{w}\"")).chain(phrases.map(|p| format!("\"{p}\""))).collect();
    Some(terms.join(" OR "))
}

pub fn search(repo: &Path, query: &str, limit: usize) -> Result<Vec<Hit>, IndexNotReady> {
    let path = index_path(repo);
    if !path.exists() {
        return Err(IndexNotReady("el índice no existe: ejecuta `asn index build`".into()));
    }
    let Some(match_expression) = fts_query(query) else { return Ok(Vec::new()) };
    let not_searchable = || IndexNotReady("el índice no tiene búsqueda: ejecuta `asn index build`".into());
    let connection =
        Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|_| not_searchable())?;
    let mut statement = connection
        .prepare(&format!(
            "SELECT c.doc_path, c.heading, snippet(chunks_fts, 1, '«', '»', '…', 24), \
             bm25(chunks_fts, {HEADING_WEIGHT:?}, {TEXT_WEIGHT:?}), c.kind, c.doc_id \
             FROM chunks_fts JOIN chunks c ON c.id = chunks_fts.rowid \
             WHERE chunks_fts MATCH ? ORDER BY 4 LIMIT ?"
        ))
        .map_err(|_| not_searchable())?;
    let rows = statement
        .query_map(rusqlite::params![match_expression, limit as i64], |row| {
            Ok(Hit {
                path: row.get(0)?,
                heading: row.get(1)?,
                snippet: row.get::<_, String>(2)?.replace('\n', " "),
                score: row.get(3)?,
                kind: row.get(4)?,
                doc_id: row.get(5)?,
            })
        })
        .map_err(|_| not_searchable())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| not_searchable())?;
    Ok(rows)
}

/// Los ids de los `limit` párrafos con más peso para `query` por palabras, en orden.
pub fn search_ids(connection: &Connection, query: &str, limit: usize) -> rusqlite::Result<Vec<i64>> {
    let Some(match_expression) = fts_query(query) else { return Ok(Vec::new()) };
    let mut statement = connection.prepare(&format!(
        "SELECT rowid FROM chunks_fts WHERE chunks_fts MATCH ? ORDER BY bm25(chunks_fts, {HEADING_WEIGHT:?}, {TEXT_WEIGHT:?}) LIMIT ?"
    ))?;
    statement.query_map(rusqlite::params![match_expression, limit as i64], |row| row.get(0))?.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn free_text_becomes_a_safe_or_query_with_identifiers_as_phrases() {
        assert_eq!(
            fts_query("¿qué es TASK-BASE-0003?").as_deref(),
            Some("\"qué\" OR \"es\" OR \"TASK\" OR \"BASE\" OR \"0003\" OR \"TASK BASE 0003\"")
        );
        assert_eq!(fts_query("a a b").as_deref(), Some("\"a\" OR \"b\""));
        assert_eq!(fts_query("¿?! --"), None);
        assert_eq!(fts_query("\"OR\" NEAR(x)").as_deref(), Some("\"OR\" OR \"NEAR\" OR \"x\""));
    }
}
