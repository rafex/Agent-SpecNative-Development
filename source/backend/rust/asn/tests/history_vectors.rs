//! Memoria vectorial del historial con un proveedor de embeddings falso y determinista.

#![allow(clippy::unwrap_used, clippy::expect_used)] // en pruebas, un fallo es el mensaje

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use asn::embeddings::{EmbedError, Embedder};
use asn::history::History;
use asn::history_store::HistoryStore;

const WAIT: Duration = Duration::from_secs(20);

/// Vector por palabra clave: "perro" y "gato" son direcciones distintas; lo demás, una tercera.
struct Keywords {
    model: &'static str,
    calls: AtomicUsize,
    fail_after: Option<usize>,
    dimension_after: Option<(usize, usize)>,
}

impl Keywords {
    fn build(model: &'static str, fail_after: Option<usize>, dimension_after: Option<(usize, usize)>) -> Arc<Self> {
        Arc::new(Self { model, calls: AtomicUsize::new(0), fail_after, dimension_after })
    }

    fn new() -> Arc<Self> {
        Self::build("fake-embed", None, None)
    }

    /// Responde bien `calls` veces y luego falla con HTTP 503.
    fn failing_after(calls: usize) -> Arc<Self> {
        Self::build("fake-embed", Some(calls), None)
    }

    /// Desde la llamada `from` devuelve vectores de `size` dimensiones.
    fn changing_dimension_at(from: usize, size: usize) -> Arc<Self> {
        Self::build("fake-embed", None, Some((from, size)))
    }

    fn named(model: &'static str) -> Arc<Self> {
        Self::build(model, None, None)
    }
}

impl Embedder for Keywords {
    fn model(&self) -> &str {
        self.model
    }
    fn base_url(&self) -> Option<&str> {
        Some("http://fake.local/v1")
    }
    fn embed(&self, text: &str) -> Result<Vec<f32>, EmbedError> {
        let call = self.calls.fetch_add(1, Ordering::SeqCst);
        if self.fail_after.is_some_and(|limit| call >= limit) {
            return Err(EmbedError::Http(503));
        }
        if let Some((_, size)) = self.dimension_after.filter(|(from, _)| call >= *from) {
            return Ok(vec![1.0; size]);
        }
        let lower = text.to_lowercase();
        Ok(if lower.contains("perro") {
            vec![1.0, 0.0, 0.0]
        } else if lower.contains("gato") {
            vec![0.0, 1.0, 0.0]
        } else {
            vec![0.0, 0.0, 1.0]
        })
    }
}

fn store() -> (tempfile::TempDir, HistoryStore) {
    let tmp = tempfile::tempdir().unwrap();
    let store = HistoryStore::open(&tmp.path().join(".specnative/agent/memory.sqlite3")).unwrap();
    (tmp, store)
}

fn users(memories: &[asn::agent::Memory]) -> Vec<String> {
    memories.iter().map(|m| m.user.clone()).collect()
}

#[test]
fn turns_are_embedded_in_the_background_and_recalled_by_meaning() {
    let (_tmp, store) = store();
    store.record_turn("mi perro ladra", "ok perro", "demo", None).unwrap();
    store.record_turn("mi gato duerme", "ok gato", "demo", None).unwrap();
    store.record_turn("el clima", "soleado", "demo", None).unwrap();
    store.configure_embeddings(Keywords::new());
    assert!(store.wait_for_reindex(WAIT), "la reindexación debe terminar");
    assert_eq!(store.vector_error(), None);
    let recalled = store.recall_similar("háblame del perro", "demo", 2);
    assert_eq!(recalled.len(), 2);
    assert_eq!(recalled[0].user, "mi perro ladra");
}

#[test]
fn the_current_initiative_comes_first_even_if_another_turn_is_closer() {
    let (_tmp, store) = store();
    store.record_turn("perro de otra", "r1", "otra", None).unwrap();
    store.record_turn("el clima", "r2", "demo", None).unwrap();
    store.configure_embeddings(Keywords::new());
    assert!(store.wait_for_reindex(WAIT));
    let recalled = store.recall_similar("perro", "demo", 2);
    assert_eq!(users(&recalled), vec!["el clima", "perro de otra"]);
}

#[test]
fn a_turn_recorded_through_the_history_port_gets_indexed() {
    let (_tmp, store) = store();
    store.configure_embeddings(Keywords::new());
    assert!(store.wait_for_reindex(WAIT));
    History::record_turn(&store, "nuevo gato", "miau", "demo", "sesion-1");
    assert!(store.wait_for_reindex(WAIT));
    assert_eq!(users(&History::recall(&store, "gato", "demo")), vec!["nuevo gato"]);
    assert_eq!(store.list_records(10).unwrap().turns[0]["session_id"], "sesion-1");
}

#[test]
fn recall_is_empty_until_the_profile_is_ready_and_never_embeds_without_one() {
    let (_tmp, store) = store();
    assert!(store.recall_similar("perro", "demo", 3).is_empty(), "sin proveedor no hay recuerdos");
    assert!(!store.vector_enabled());
}

#[test]
fn a_failing_endpoint_disables_vectors_but_keeps_the_sql_history() {
    let (_tmp, store) = store();
    store.record_turn("perro", "a", "demo", None).unwrap();
    store.record_turn("gato", "b", "demo", None).unwrap();
    store.configure_embeddings(Keywords::failing_after(1));
    assert!(store.wait_for_reindex(WAIT));
    let error = store.vector_error().unwrap();
    assert!(error.contains("No se pudo reconstruir el índice vectorial (HttpError)"), "{error}");
    assert!(error.contains("el historial SQL se conserva"));
    assert!(!store.vector_enabled());
    assert!(store.recall_similar("perro", "demo", 3).is_empty());
    assert_eq!(store.list_records(10).unwrap().turns.len(), 2, "el historial SQL no se pierde");
}

#[test]
fn inconsistent_dimensions_abort_the_rebuild() {
    let (_tmp, store) = store();
    for text in ["uno", "dos", "tres"] {
        store.record_turn(text, "r", "demo", None).unwrap();
    }
    store.configure_embeddings(Keywords::changing_dimension_at(1, 5));
    assert!(store.wait_for_reindex(WAIT));
    assert!(store.vector_error().unwrap().contains("(ValueError)"));
}

#[test]
fn a_profile_is_usable_only_after_it_was_tested() {
    let (_tmp, store) = store();
    assert!(!store.embedding_profile_was_tested("fake-embed", Some("http://fake.local/v1")));
    store.mark_embedding_profile_tested("fake-embed", Some("http://fake.local/v1")).unwrap();
    assert!(store.embedding_profile_was_tested("fake-embed", Some("http://fake.local/v1")));
    assert!(!store.embedding_profile_was_tested("otro-modelo", Some("http://fake.local/v1")));
    assert!(!store.embedding_profile_was_tested("fake-embed", Some("http://otra.local/v1")));
}

#[test]
fn clear_removes_vectors_and_the_next_configuration_rebuilds_from_scratch() {
    let (_tmp, store) = store();
    store.record_turn("perro", "a", "demo", None).unwrap();
    store.configure_embeddings(Keywords::new());
    assert!(store.wait_for_reindex(WAIT));
    assert_eq!(users(&store.recall_similar("perro", "demo", 3)), vec!["perro"]);
    store.clear().unwrap();
    assert!(store.list_records(10).unwrap().turns.is_empty());
    store.record_turn("gato", "b", "demo", None).unwrap();
    store.configure_embeddings(Keywords::new());
    assert!(store.wait_for_reindex(WAIT));
    assert_eq!(users(&store.recall_similar("gato", "demo", 3)), vec!["gato"]);
}

#[test]
fn each_embedding_profile_gets_its_own_vector_table() {
    let (_tmp, store) = store();
    store.record_turn("perro", "a", "demo", None).unwrap();
    store.configure_embeddings(Keywords::new());
    assert!(store.wait_for_reindex(WAIT));
    store.configure_embeddings(Keywords::named("otro-modelo"));
    assert!(store.wait_for_reindex(WAIT));
    let connection = rusqlite::Connection::open(store.path()).unwrap();
    let tables: i64 = connection
        .query_row("SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name LIKE 'memory_vectors_%' AND sql LIKE '%vec0%'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(tables, 2);
}
