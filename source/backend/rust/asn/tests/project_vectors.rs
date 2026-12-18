#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Vectores del índice del proyecto (TASK-BUSQUEDA-SEMANT-0004) con un embedder falso y
//! determinista: sin red ni modelo.

use std::collections::HashSet;
use std::sync::atomic::{AtomicUsize, Ordering};

use asn::embeddings::{EmbedError, Embedder};
use asn::project_index::{self, Document, Snapshot};
use asn::project_search;
use asn::project_vectors::{self, Strategy, VectorError};
use asn::vectors::profile_fingerprint;
use serde_json::json;

const DIMENSION: usize = 32;

/// Bolsa de palabras con hash: textos que comparten palabras quedan cerca.
struct FakeEmbedder {
    calls: AtomicUsize,
    fail_after: Option<usize>,
}

impl FakeEmbedder {
    fn new() -> Self {
        Self { calls: AtomicUsize::new(0), fail_after: None }
    }
    fn failing_after(calls: usize) -> Self {
        Self { calls: AtomicUsize::new(0), fail_after: Some(calls) }
    }
    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl Embedder for FakeEmbedder {
    fn model(&self) -> &str {
        "falso"
    }
    fn base_url(&self) -> Option<&str> {
        Some("http://embeddings.invalid/v1")
    }
    fn embed(&self, text: &str) -> Result<Vec<f32>, EmbedError> {
        let call = self.calls.fetch_add(1, Ordering::SeqCst);
        if self.fail_after.is_some_and(|limit| call >= limit) {
            return Err(EmbedError::Transport("caído".into()));
        }
        let mut vector = vec![0.0f32; DIMENSION];
        for word in text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 3) {
            let slot = word.bytes().fold(7usize, |acc, b| acc.wrapping_mul(31).wrapping_add(b as usize)) % DIMENSION;
            vector[slot] += 1.0;
        }
        let norm = vector.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-6);
        Ok(vector.into_iter().map(|v| v / norm).collect())
    }
}

const SALAS: &str = "# Reservas\n\n## Resumen\n\nReservar salas de reuniones para equipos.\n\n## Calendario\n\nCada sala muestra su calendario semanal de ocupación.\n\nLas reservas se cancelan desde el calendario.\n";
const PAGOS: &str = "# Pagos\n\n## Resumen\n\nCobrar facturas con tarjeta.\n\n## Reembolsos\n\nUn reembolso devuelve el importe de la factura a la tarjeta.\n";

fn snapshot(documents: &[(&str, &str)]) -> Snapshot {
    Snapshot {
        data: json!({"specs": [], "tasks": [], "decisions": []}),
        documents: documents
            .iter()
            .map(|(path, text)| Document { path: (*path).into(), kind: "spec", doc_id: None, text: (*text).into() })
            .collect(),
        warnings: vec![],
    }
}

fn chunk_hashes(repo: &std::path::Path) -> HashSet<String> {
    let connection = rusqlite::Connection::open(project_index::index_path(repo)).unwrap();
    connection
        .prepare("SELECT text_hash FROM chunks")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn query(embedder: &FakeEmbedder, text: &str) -> Vec<f32> {
    embedder.embed(text).unwrap()
}

#[test]
fn every_chunk_is_vectorized_once_and_an_unchanged_rebuild_asks_for_nothing() {
    let repo = tempfile::tempdir().unwrap();
    let docs = [("spec-native/specs/salas/SPEC.md", SALAS), ("spec-native/specs/pagos/SPEC.md", PAGOS)];
    project_index::build(repo.path(), &snapshot(&docs)).unwrap();
    let embedder = FakeEmbedder::new();
    let first = project_vectors::vectorize(repo.path(), &embedder).unwrap();
    let unique = chunk_hashes(repo.path()).len();
    assert_eq!((first.requests, first.cached, first.dimension), (unique, 0, DIMENSION));
    assert!(first.vectors >= unique, "documento, títulos y párrafos tienen vector");

    // Reconstruir sin cambios: la caché pasa al índice nuevo y no se pide nada.
    project_index::build(repo.path(), &snapshot(&docs)).unwrap();
    let again = FakeEmbedder::new();
    let second = project_vectors::vectorize(repo.path(), &again).unwrap();
    assert_eq!((second.requests, second.cached, again.calls()), (0, unique, 0));
    assert_eq!(second.vectors, first.vectors);
}

#[test]
fn a_modified_document_only_sends_its_changed_chunks() {
    let repo = tempfile::tempdir().unwrap();
    let path = "spec-native/specs/salas/SPEC.md";
    project_index::build(repo.path(), &snapshot(&[(path, SALAS), ("spec-native/specs/pagos/SPEC.md", PAGOS)])).unwrap();
    project_vectors::vectorize(repo.path(), &FakeEmbedder::new()).unwrap();
    let before = chunk_hashes(repo.path());

    let edited = SALAS.replace("se cancelan desde", "se anulan desde");
    project_index::build(repo.path(), &snapshot(&[(path, &edited), ("spec-native/specs/pagos/SPEC.md", PAGOS)]))
        .unwrap();
    let changed = chunk_hashes(repo.path()).difference(&before).count();
    let embedder = FakeEmbedder::new();
    let report = project_vectors::vectorize(repo.path(), &embedder).unwrap();
    assert!(changed > 0);
    assert_eq!(report.requests, changed, "sólo el párrafo editado y lo que lo contiene");
    assert_eq!(embedder.calls(), changed);
}

#[test]
fn a_failing_endpoint_keeps_the_word_index_and_the_next_build_resumes_from_the_cache() {
    let repo = tempfile::tempdir().unwrap();
    let docs = [("spec-native/specs/salas/SPEC.md", SALAS), ("spec-native/specs/pagos/SPEC.md", PAGOS)];
    project_index::build(repo.path(), &snapshot(&docs)).unwrap();
    let error = project_vectors::vectorize(repo.path(), &FakeEmbedder::failing_after(3)).unwrap_err();
    assert!(matches!(error, VectorError::Embed { requests: 4, .. }), "{error}");
    assert!(error.to_string().contains("sigue disponible para buscar por palabras"), "{error}");

    // Por palabras se sigue buscando; por significado, todavía no.
    assert!(!project_search::search(repo.path(), "calendario", 5).unwrap().is_empty());
    let fingerprint = profile_fingerprint("falso", Some("http://embeddings.invalid/v1"));
    let vector = query(&FakeEmbedder::new(), "calendario");
    let refused = project_vectors::search_vectors(repo.path(), &vector, &fingerprint, Strategy::Flat, 5).unwrap_err();
    assert!(refused.to_string().contains("no tiene vectores"), "{refused}");

    // Los tres vectores obtenidos quedaron en la caché.
    let unique = chunk_hashes(repo.path()).len();
    let resumed = project_vectors::vectorize(repo.path(), &FakeEmbedder::new()).unwrap();
    assert_eq!((resumed.cached, resumed.requests), (3, unique - 3));
}

#[test]
fn searching_by_meaning_walks_documents_headings_and_paragraphs() {
    let repo = tempfile::tempdir().unwrap();
    let docs = [("spec-native/specs/salas/SPEC.md", SALAS), ("spec-native/specs/pagos/SPEC.md", PAGOS)];
    project_index::build(repo.path(), &snapshot(&docs)).unwrap();
    let embedder = FakeEmbedder::new();
    let report = project_vectors::vectorize(repo.path(), &embedder).unwrap();
    let vector = query(&embedder, "devolver el importe de una factura");

    for strategy in [Strategy::Hierarchical, Strategy::Flat] {
        let hits = project_vectors::search_vectors(repo.path(), &vector, &report.fingerprint, strategy, 3).unwrap();
        let top = &hits[0];
        assert_eq!(top.path, "spec-native/specs/pagos/SPEC.md", "{strategy:?}: {hits:?}");
        assert_eq!(top.heading, "Pagos > Reembolsos", "{strategy:?}");
        assert!(top.snippet.contains("reembolso"), "{strategy:?}: {}", top.snippet);
    }
    // El recorrido jerárquico sólo devuelve párrafos de los documentos elegidos en el primer paso.
    let hits =
        project_vectors::search_vectors(repo.path(), &vector, &report.fingerprint, Strategy::Hierarchical, 10).unwrap();
    assert!(hits.iter().all(|hit| hit.kind == "spec"));
}

#[test]
fn another_profile_has_its_own_vectors() {
    let repo = tempfile::tempdir().unwrap();
    project_index::build(repo.path(), &snapshot(&[("spec-native/specs/salas/SPEC.md", SALAS)])).unwrap();
    let report = project_vectors::vectorize(repo.path(), &FakeEmbedder::new()).unwrap();
    let other = profile_fingerprint("otro-modelo", None);
    assert_ne!(report.fingerprint, other);
    let vector = query(&FakeEmbedder::new(), "salas");
    assert!(project_vectors::search_vectors(repo.path(), &vector, &other, Strategy::Flat, 5).is_err());
}

#[test]
fn the_hybrid_search_fuses_words_and_meaning_and_needs_vectors() {
    let repo = tempfile::tempdir().unwrap();
    let docs = [("spec-native/specs/salas/SPEC.md", SALAS), ("spec-native/specs/pagos/SPEC.md", PAGOS)];
    project_index::build(repo.path(), &snapshot(&docs)).unwrap();
    let embedder = FakeEmbedder::new();
    let fingerprint = profile_fingerprint("falso", Some("http://embeddings.invalid/v1"));
    assert!(!project_vectors::has_vectors(repo.path(), &fingerprint));
    let text = "reembolso de la factura";
    let vector = query(&embedder, text);
    assert!(project_vectors::search_hybrid(repo.path(), text, &vector, &fingerprint, 5).is_err());

    project_vectors::vectorize(repo.path(), &embedder).unwrap();
    assert!(project_vectors::has_vectors(repo.path(), &fingerprint));
    let hits = project_vectors::search_hybrid(repo.path(), text, &vector, &fingerprint, 3).unwrap();
    assert_eq!(hits.len(), 3, "la fusión rellena con lo que sólo encuentra una de las dos listas");
    assert_eq!(hits[0].heading, "Pagos > Reembolsos", "{hits:?}");
    assert!(hits.windows(2).all(|pair| pair[0].score >= pair[1].score), "ordenados por la fusión");
}

/// Lo que publica docs/sqlite-contract.md sobre la caché y las tablas `vec0` (TASK-BUSQUEDA-SEMANT-0006).
#[test]
fn the_cache_and_the_level_tables_follow_the_published_contract() {
    use sha2::{Digest, Sha256};

    let repo = tempfile::tempdir().unwrap();
    project_index::build(repo.path(), &snapshot(&[("spec-native/specs/salas/SPEC.md", SALAS)])).unwrap();
    let embedder = FakeEmbedder::new();
    let report = project_vectors::vectorize(repo.path(), &embedder).unwrap();

    // Huella: 20 hex del SHA-256 de «api_base \0 modelo».
    let digest = Sha256::digest(b"http://embeddings.invalid/v1\0falso");
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(report.fingerprint, hex[..20]);

    asn::sqlite_ext::register_vec();
    let connection = rusqlite::Connection::open(project_index::index_path(repo.path())).unwrap();
    // text_hash = SHA-256 de «heading \n text», y el vector, float32 little-endian de ese texto.
    let (heading, text, hash, blob, dimension): (String, String, String, Vec<u8>, i64) = connection
        .query_row(
            "SELECT c.heading, c.text, c.text_hash, e.vector, e.dimension FROM chunks c \
             JOIN embeddings e ON e.text_hash = c.text_hash AND e.fingerprint = ? WHERE c.level = 'paragraph' LIMIT 1",
            [&report.fingerprint],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
        )
        .unwrap();
    let hashed: String =
        Sha256::digest(format!("{heading}\n{text}").as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(hash, hashed);
    assert_eq!((blob.len(), dimension), (4 * DIMENSION, DIMENSION as i64));
    let decoded: Vec<f32> = blob.chunks(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
    assert_eq!(decoded, embedder.embed(&format!("{heading}\n{text}")).unwrap());

    // Una tabla vec0 por nivel; rowid = id del fragmento y parent_id el de chunks (0 si no tiene).
    for level in ["document", "heading", "paragraph"] {
        let table = format!("chunk_vectors_{level}_{}", report.fingerprint);
        let mismatched: i64 = connection
            .query_row(
                &format!(
                    "SELECT count(*) FROM {table} v JOIN chunks c ON c.id = v.rowid \
                     WHERE c.level != ? OR coalesce(c.parent_id, 0) != v.parent_id"
                ),
                [level],
                |row| row.get(0),
            )
            .unwrap();
        let rows: i64 = connection.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| row.get(0)).unwrap();
        let expected: i64 =
            connection.query_row("SELECT count(*) FROM chunks WHERE level = ?", [level], |row| row.get(0)).unwrap();
        assert_eq!((mismatched, rows), (0, expected), "{table}");
    }
}
