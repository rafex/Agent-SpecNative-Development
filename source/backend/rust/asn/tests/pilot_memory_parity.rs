//! La memoria vectorial es compatible con la del piloto en las dos direcciones: Rust lee las tablas
//! `vec0` que escribió Python y Python lee las que escribió Rust, sin migrar nada (DEC-0003).
//!
//! Necesita un Python con `sqlite_vec` (versión 0.1.9, la que enlaza Rust). Se indica con
//! `ASN_TEST_PYTHON_VEC`; sin él la prueba se omite.

#![allow(clippy::unwrap_used, clippy::expect_used)] // en pruebas, un fallo es el mensaje

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use asn::embeddings::{EmbedError, Embedder};
use asn::history_store::HistoryStore;

const MODEL: &str = "fake-embed";
const BASE: &str = "http://fake.local/v1";

struct Keywords(AtomicUsize);

impl Embedder for Keywords {
    fn model(&self) -> &str {
        MODEL
    }
    fn base_url(&self) -> Option<&str> {
        Some(BASE)
    }
    fn embed(&self, text: &str) -> Result<Vec<f32>, EmbedError> {
        self.0.fetch_add(1, Ordering::SeqCst);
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

/// El mismo proveedor falso, del lado de Python.
const PYTHON_FAKE: &str = r#"
import json, sys
from pathlib import Path
sys.path.insert(0, sys.argv[1])
from specnative_pilot.history import HistoryStore

class Fake:
    model = "fake-embed"
    base_url = "http://fake.local/v1"
    calls = 0
    def embed(self, text):
        Fake.calls += 1
        t = text.lower()
        return [1.0, 0.0, 0.0] if "perro" in t else [0.0, 1.0, 0.0] if "gato" in t else [0.0, 0.0, 1.0]

store = HistoryStore(Path(sys.argv[2]))
mode = sys.argv[3]
if mode == "write":
    store.record_turn("mi perro ladra", "ok perro", initiative="demo")
    store.record_turn("mi gato duerme", "ok gato", initiative="demo")
    store.record_turn("el clima", "soleado", initiative="demo")
store.configure_embeddings(Fake())
assert store.wait_for_reindex(30), "la reindexación no terminó"
recalled = store.recall("quiero hablar del perro", initiative="demo", limit=2)
print(json.dumps({"calls": Fake.calls, "error": store.vector_error, "recalled": [r["user"] for r in recalled]}))
"#;

fn setup() -> Option<(PathBuf, PathBuf)> {
    let python = PathBuf::from(std::env::var_os("ASN_TEST_PYTHON_VEC")?);
    let pilot = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../pilot/src").canonicalize().ok()?;
    if python.is_file() && pilot.is_dir() {
        Some((python, pilot))
    } else {
        eprintln!("omitida: ASN_TEST_PYTHON_VEC no apunta a un Python válido");
        None
    }
}

fn run_python(python: &Path, pilot: &Path, database: &Path, mode: &str) -> serde_json::Value {
    let output =
        Command::new(python).args(["-I", "-c", PYTHON_FAKE]).arg(pilot).arg(database).arg(mode).output().unwrap();
    assert!(output.status.success(), "Python falló: {}", String::from_utf8_lossy(&output.stderr));
    serde_json::from_str(String::from_utf8_lossy(&output.stdout).lines().last().unwrap()).unwrap()
}

#[test]
fn rust_reads_the_vector_tables_the_pilot_wrote_without_recomputing_anything() {
    let Some((python, pilot)) = setup() else { return };
    let tmp = tempfile::tempdir().unwrap();
    let database = tmp.path().join(".specnative/agent/memory.sqlite3");
    let written = run_python(&python, &pilot, &database, "write");
    assert_eq!(written["recalled"][0], "mi perro ladra", "{written}");

    let store = HistoryStore::open(&database).unwrap();
    let embedder = Arc::new(Keywords(AtomicUsize::new(0)));
    store.configure_embeddings(embedder.clone());
    assert!(store.wait_for_reindex(Duration::from_secs(20)));
    assert_eq!(embedder.0.load(Ordering::SeqCst), 0, "el perfil ya estaba `ready`: no se recalcula ningún vector");
    assert_eq!(store.vector_error(), None);
    let recalled: Vec<String> =
        store.recall_similar("quiero hablar del perro", "demo", 2).into_iter().map(|m| m.user).collect();
    assert_eq!(
        recalled,
        written["recalled"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect::<Vec<_>>()
    );
}

#[test]
fn the_pilot_reads_the_vector_tables_rust_wrote_without_recomputing_anything() {
    let Some((python, pilot)) = setup() else { return };
    let tmp = tempfile::tempdir().unwrap();
    let database = tmp.path().join(".specnative/agent/memory.sqlite3");
    let store = HistoryStore::open(&database).unwrap();
    for (user, assistant) in [("mi perro ladra", "ok perro"), ("mi gato duerme", "ok gato"), ("el clima", "soleado")] {
        store.record_turn(user, assistant, "demo", None).unwrap();
    }
    store.configure_embeddings(Arc::new(Keywords(AtomicUsize::new(0))));
    assert!(store.wait_for_reindex(Duration::from_secs(20)));
    assert_eq!(store.vector_error(), None);
    drop(store);

    let read = run_python(&python, &pilot, &database, "read");
    assert_eq!(read["error"], serde_json::Value::Null, "{read}");
    assert_eq!(read["calls"], 1, "sólo se embebe la consulta; los turnos ya tenían vector: {read}");
    assert_eq!(read["recalled"][0], "mi perro ladra", "{read}");
}
