#![allow(clippy::unwrap_used, clippy::expect_used)]
//! El conjunto de evaluación de la búsqueda (TASK-BUSQUEDA-SEMANT-0003) sigue siendo válido:
//! bastantes consultas, respuestas que existen en `spec-native/` y consultas redactadas con otras
//! palabras, no copiadas del documento que deben encontrar.

use std::path::PathBuf;

use asn::search_eval::EvalSet;
use regex::Regex;

/// Palabras seguidas que una consulta no puede compartir con su documento esperado.
const COPIED_RUN: usize = 4;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../..").canonicalize().unwrap()
}

fn set() -> EvalSet {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/search_eval/queries.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn words(text: &str) -> Vec<String> {
    Regex::new(r"\w+").unwrap().find_iter(&text.to_lowercase()).map(|m| m.as_str().to_owned()).collect()
}

#[test]
fn there_are_at_least_twenty_queries_with_answers() {
    let set = set();
    assert!(set.queries.len() >= 20, "{}", set.queries.len());
    assert!(set.queries.iter().all(|q| !q.query.trim().is_empty() && !q.expected.is_empty()));
}

#[test]
fn every_expected_fragment_exists_in_the_project() {
    let root = repo_root();
    for query in set().queries {
        for expected in &query.expected {
            let text = std::fs::read_to_string(root.join(&expected.path))
                .unwrap_or_else(|_| panic!("no existe {} ({})", expected.path, query.query));
            if let Some(heading) = &expected.heading {
                // El último título de la ruta (o el identificador de la tarea) está en el documento.
                let last = heading.rsplit(" > ").next().unwrap();
                let key = last.split(" - ").next().unwrap();
                assert!(text.contains(key), "{key} no está en {}", expected.path);
            }
        }
    }
}

#[test]
fn queries_are_not_copied_from_the_documents_they_must_find() {
    let root = repo_root();
    for query in set().queries {
        let asked = words(&query.query);
        for expected in &query.expected {
            let document =
                format!(" {} ", words(&std::fs::read_to_string(root.join(&expected.path)).unwrap()).join(" "));
            for run in asked.windows(COPIED_RUN) {
                let run = format!(" {} ", run.join(" "));
                assert!(!document.contains(&run), "«{}» copia «{}» de {}", query.query, run.trim(), expected.path);
            }
        }
    }
}
