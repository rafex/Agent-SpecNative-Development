//! Historial SQLite por repositorio: llamadas al modelo y conversación visible.
//!
//! Abre el mismo `memory.sqlite3` que el piloto, sin migrar datos (DEC-0003). Port de la parte
//! SQL de `history.py`; la memoria vectorial se añade en este mismo tipo (ver `embeddings`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use rusqlite::{Connection, params, types::ValueRef};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::database::{DatabaseError, MEMORY, open_migrated};
use crate::embeddings::Embedder;
use crate::project_index::python_json;
use crate::sqlite_ext;

/// Mensaje cuando sqlite-vec no se puede activar: el historial sigue, sin búsqueda vectorial.
pub const VECTOR_UNAVAILABLE: &str = "No se pudo cargar sqlite-vec; se guardará el historial sin búsqueda vectorial.";

#[derive(Debug, thiserror::Error)]
pub enum HistoryError {
    #[error("{0}")]
    Database(#[from] DatabaseError),
    #[error("SQLite: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

/// Una llamada al modelo o al endpoint de embeddings.
#[derive(Debug, Clone, Default)]
pub struct CallRecord {
    pub model: String,
    pub endpoint: Option<String>,
    pub elapsed_ms: f64,
    pub success: bool,
    pub error_type: Option<String>,
    pub status_code: Option<i64>,
    pub finish_reason: Option<String>,
    /// `chat` o `embedding`.
    pub request_type: String,
    pub cached_tokens: Option<i64>,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
}

impl CallRecord {
    pub fn chat(model: impl Into<String>) -> Self {
        Self { model: model.into(), request_type: "chat".into(), ..Self::default() }
    }
}

/// Filas tal como están en la base, con las columnas en el orden de la tabla.
#[derive(Debug, Clone, Default)]
pub struct Records {
    pub calls: Vec<Map<String, Value>>,
    pub turns: Vec<Map<String, Value>>,
}

/// Hilo de reindexación en curso y su señal de cancelación.
pub(crate) struct Worker {
    pub handle: std::thread::JoinHandle<()>,
    pub cancel: Arc<AtomicBool>,
}

/// Estado compartido entre el almacén y el hilo de reindexación.
#[derive(Default)]
pub(crate) struct Shared {
    pub vector_error: Mutex<Option<String>>,
    /// sqlite-vec está activo en las conexiones de este proceso.
    pub vec_loaded: AtomicBool,
    pub vector_enabled: AtomicBool,
    pub embedder: Mutex<Option<Arc<dyn Embedder>>>,
    /// Serializa los pasos de varias sentencias sobre los vectores (el RLock del piloto).
    pub vector_lock: Mutex<()>,
    pub worker: Mutex<Option<Worker>>,
}

#[derive(Clone)]
pub struct HistoryStore {
    pub(crate) path: PathBuf,
    pub(crate) shared: Arc<Shared>,
}

impl std::fmt::Debug for HistoryStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HistoryStore").field("path", &self.path).finish_non_exhaustive()
    }
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Micros, false)
}

fn sha256_hex(text: &str) -> String {
    Sha256::digest(text.as_bytes()).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// `str(valor)` de Python para lo que puede traer un registro JSONL.
fn py_str(value: Option<&Value>) -> String {
    match value {
        None => String::new(),
        Some(Value::Null) => "None".into(),
        Some(Value::Bool(true)) => "True".into(),
        Some(Value::Bool(false)) => "False".into(),
        Some(Value::String(text)) => text.clone(),
        Some(other) => other.to_string(),
    }
}

fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|n| n != 0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(items)) => !items.is_empty(),
        Some(Value::Object(map)) => !map.is_empty(),
    }
}

impl HistoryStore {
    /// Abre (y migra) la memoria de `path`, creando el directorio con 0700 y el archivo con 0600, e
    /// importa el JSONL heredado una sola vez.
    pub fn open(path: &Path) -> Result<Self, HistoryError> {
        let connection = open_migrated(path, &MEMORY)?;
        let store = Self { path: path.to_path_buf(), shared: Arc::new(Shared::default()) };
        if sqlite_ext::vec_version(&connection).is_some() {
            store.shared.vec_loaded.store(true, Ordering::SeqCst);
        } else {
            store.set_vector_error(Some(VECTOR_UNAVAILABLE.into()));
        }
        drop(connection);
        store.import_legacy_jsonl()?;
        Ok(store)
    }

    pub(crate) fn connect(&self) -> Result<Connection, HistoryError> {
        sqlite_ext::register_vec();
        Ok(Connection::open(&self.path)?)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn vector_error(&self) -> Option<String> {
        self.shared.vector_error.lock().map(|guard| guard.clone()).unwrap_or(None)
    }

    pub(crate) fn set_vector_error(&self, message: Option<String>) {
        if let Ok(mut guard) = self.shared.vector_error.lock() {
            *guard = message;
        }
    }

    fn legacy_file(&self) -> PathBuf {
        self.path.parent().unwrap_or_else(|| Path::new(".")).join("sessions").join("latest.jsonl")
    }

    /// Importa `sessions/latest.jsonl` (el historial anterior a SQLite) como turnos. Se hace una vez.
    fn import_legacy_jsonl(&self) -> Result<(), HistoryError> {
        let legacy = self.legacy_file();
        if !legacy.is_file() {
            return Ok(());
        }
        let Ok(text) = std::fs::read_to_string(&legacy) else { return Ok(()) };
        let events: Vec<Value> = text
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .filter(|record| {
                record.is_object() && matches!(record.get("event").and_then(Value::as_str), Some("user" | "agent"))
            })
            .collect();
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        let imported = transaction
            .query_row("SELECT value FROM metadata WHERE key='legacy_jsonl_imported'", [], |row| {
                row.get::<_, String>(0)
            })
            .is_ok();
        if imported {
            return Ok(());
        }
        let mut pending: Option<&Value> = None;
        for record in &events {
            if record.get("event").and_then(Value::as_str) == Some("user") {
                pending = Some(record);
            } else if let Some(user) = pending.filter(|user| user.get("initiative") == record.get("initiative")) {
                let user_message = py_str(user.get("message"));
                let assistant_message = py_str(record.get("response"));
                let digest =
                    sha256_hex(&format!("{}\0{user_message}\0{assistant_message}", py_str(user.get("timestamp"))));
                let timestamp = if truthy(user.get("timestamp")) {
                    py_str(user.get("timestamp"))
                } else if truthy(record.get("timestamp")) {
                    py_str(record.get("timestamp"))
                } else {
                    now()
                };
                let initiative =
                    if truthy(record.get("initiative")) { py_str(record.get("initiative")) } else { String::new() };
                transaction.execute(
                    "INSERT OR IGNORE INTO turns(timestamp,initiative,user_message,assistant_message,source_hash) VALUES(?,?,?,?,?)",
                    params![timestamp, initiative, user_message, assistant_message, digest],
                )?;
                pending = None;
            }
        }
        transaction.execute("INSERT OR REPLACE INTO metadata(key,value) VALUES('legacy_jsonl_imported',?)", [now()])?;
        transaction.commit()?;
        Ok(())
    }

    pub fn record_turn(
        &self,
        user_message: &str,
        assistant_message: &str,
        initiative: &str,
        session_id: Option<&str>,
    ) -> Result<(), HistoryError> {
        self.connect()?.execute(
            "INSERT INTO turns(timestamp,session_id,initiative,user_message,assistant_message) VALUES(?,?,?,?,?)",
            params![now(), session_id, initiative, user_message, assistant_message],
        )?;
        Ok(())
    }

    pub fn record_call(&self, call: &CallRecord) -> Result<(), HistoryError> {
        let request_type = if call.request_type.is_empty() { "chat" } else { call.request_type.as_str() };
        self.connect()?.execute(
            "INSERT INTO calls(timestamp,model,endpoint,elapsed_ms,success,error_type,status_code,finish_reason,request_type,cached_tokens,input_tokens,output_tokens) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)",
            params![
                now(),
                call.model,
                call.endpoint,
                call.elapsed_ms.max(0.0),
                i64::from(call.success),
                call.error_type,
                call.status_code,
                call.finish_reason,
                request_type,
                call.cached_tokens,
                call.input_tokens,
                call.output_tokens
            ],
        )?;
        Ok(())
    }

    fn rows(connection: &Connection, table: &str, limit: i64) -> Result<Vec<Map<String, Value>>, HistoryError> {
        let mut statement = connection.prepare(&format!("SELECT * FROM {table} ORDER BY id DESC LIMIT ?"))?;
        let names: Vec<String> = statement.column_names().map(str::to_string).collect();
        let rows = statement
            .query_map([limit], |row| {
                let mut record = Map::new();
                for (position, name) in names.iter().enumerate() {
                    let value = match row.get_ref(position)? {
                        ValueRef::Null => Value::Null,
                        ValueRef::Integer(number) => Value::from(number),
                        ValueRef::Real(number) => {
                            serde_json::Number::from_f64(number).map_or(Value::Null, Value::Number)
                        }
                        ValueRef::Text(text) => Value::String(String::from_utf8_lossy(text).into_owned()),
                        ValueRef::Blob(_) => Value::Null,
                    };
                    record.insert(name.clone(), value);
                }
                Ok(record)
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn list_records(&self, limit: usize) -> Result<Records, HistoryError> {
        let connection = self.connect()?;
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        Ok(Records { calls: Self::rows(&connection, "calls", limit)?, turns: Self::rows(&connection, "turns", limit)? })
    }

    /// Una línea JSON por registro, como las escribe `json.dumps(..., ensure_ascii=False)` del piloto.
    pub fn export_jsonl(&self) -> Result<String, HistoryError> {
        let records = self.list_records(1_000_000)?;
        let mut out = String::new();
        for (kind, rows) in [("call", &records.calls), ("turn", &records.turns)] {
            for row in rows {
                let mut line = Map::new();
                line.insert("type".into(), Value::String(kind.into()));
                line.extend(row.clone());
                out.push_str(&python_json(&Value::Object(line), false));
                out.push('\n');
            }
        }
        Ok(out)
    }

    /// Borra llamadas, turnos, vectores y los metadatos vectoriales; no toca el resto de la base.
    pub fn clear(&self) -> Result<(), HistoryError> {
        self.cancel_reindex();
        let _guard = self.shared.vector_lock.lock().ok();
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        transaction.execute("DELETE FROM calls", [])?;
        transaction.execute("DELETE FROM turns", [])?;
        let tables: Vec<String> = {
            let mut statement = transaction.prepare(
                "SELECT name FROM sqlite_master WHERE type='table' AND sql LIKE '%USING vec0%' AND name LIKE 'memory_vectors%'",
            )?;
            statement.query_map([], |row| row.get(0))?.collect::<Result<Vec<_>, _>>()?
        };
        for table in tables {
            transaction.execute(&format!("DELETE FROM {table}"), [])?;
        }
        transaction.execute("DELETE FROM metadata WHERE key LIKE 'vector_%'", [])?;
        transaction.execute("DELETE FROM metadata WHERE key='embedding_test_fingerprint'", [])?;
        transaction.commit()?;
        let _ = std::fs::remove_file(self.legacy_file());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, HistoryStore) {
        let tmp = tempfile::tempdir().unwrap();
        let store = HistoryStore::open(&tmp.path().join(".specnative/agent/memory.sqlite3")).unwrap();
        (tmp, store)
    }

    #[test]
    fn turns_and_calls_round_trip_in_newest_first_order() {
        let (_tmp, store) = store();
        store.record_turn("hola", "¿qué tal?", "demo", Some("s1")).unwrap();
        store.record_turn("otra", "respuesta", "demo", None).unwrap();
        store
            .record_call(&CallRecord {
                model: "m".into(),
                endpoint: Some("https://e/v1".into()),
                elapsed_ms: -5.0,
                success: false,
                error_type: Some("Timeout".into()),
                cached_tokens: Some(7),
                ..CallRecord::chat("m")
            })
            .unwrap();
        let records = store.list_records(100).unwrap();
        assert_eq!(records.turns.len(), 2);
        assert_eq!(records.turns[0]["user_message"], "otra");
        assert_eq!(records.turns[0]["session_id"], Value::Null);
        assert_eq!(records.turns[1]["session_id"], "s1");
        let call = &records.calls[0];
        assert_eq!(call["elapsed_ms"], 0.0, "el tiempo negativo se guarda como 0");
        assert_eq!((call["success"].clone(), call["request_type"].clone()), (Value::from(0), Value::from("chat")));
        assert_eq!(call["cached_tokens"], 7);
        assert_eq!(store.list_records(1).unwrap().turns.len(), 1);
    }

    #[test]
    fn export_writes_calls_then_turns_as_python_style_json_lines() {
        let (_tmp, store) = store();
        store.record_turn("ñ", "b", "demo", None).unwrap();
        store.record_call(&CallRecord { elapsed_ms: 12.5, success: true, ..CallRecord::chat("m") }).unwrap();
        let lines: Vec<String> = store.export_jsonl().unwrap().lines().map(str::to_string).collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].starts_with("{\"type\": \"call\", \"id\": 1, \"timestamp\": \""), "{}", lines[0]);
        assert!(lines[0].contains("\"elapsed_ms\": 12.5, \"success\": 1"), "{}", lines[0]);
        assert!(lines[1].starts_with("{\"type\": \"turn\", \"id\": 1, \"timestamp\": \""), "{}", lines[1]);
        assert!(lines[1].contains("\"user_message\": \"ñ\""), "ensure_ascii=False: {}", lines[1]);
        assert!(lines[1].ends_with("\"source_hash\": null}"), "{}", lines[1]);
    }

    #[test]
    fn clear_empties_calls_turns_vectors_and_vector_metadata_but_keeps_other_metadata() {
        let (_tmp, store) = store();
        store.record_turn("a", "b", "demo", None).unwrap();
        store.record_call(&CallRecord::chat("m")).unwrap();
        let connection = store.connect().unwrap();
        crate::vectors::create_table(&connection, "memory_vectors_abcd", 2, "+initiative TEXT").unwrap();
        connection
            .execute(
                "INSERT INTO memory_vectors_abcd(rowid, embedding, initiative) VALUES (1, ?, 'demo')",
                [crate::vectors::serialize(&[1.0, 0.0])],
            )
            .unwrap();
        connection
            .execute_batch(
                "INSERT INTO metadata VALUES ('vector_state_x','ready'),('embedding_test_fingerprint','f'),('legacy_jsonl_imported','t')",
            )
            .unwrap();
        drop(connection);
        store.clear().unwrap();
        let connection = store.connect().unwrap();
        let count = |sql: &str| connection.query_row(sql, [], |row| row.get::<_, i64>(0)).unwrap();
        assert_eq!(count("SELECT COUNT(*) FROM calls") + count("SELECT COUNT(*) FROM turns"), 0);
        assert_eq!(count("SELECT COUNT(*) FROM memory_vectors_abcd"), 0);
        assert_eq!(count("SELECT COUNT(*) FROM metadata"), 1);
    }

    #[test]
    fn the_legacy_jsonl_is_imported_once_pairing_user_and_agent_by_initiative() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join(".specnative/agent/memory.sqlite3");
        let sessions = path.parent().unwrap().join("sessions");
        std::fs::create_dir_all(&sessions).unwrap();
        let lines = [
            r#"{"event":"user","initiative":"a","message":"uno","timestamp":"2026-01-01T00:00:00"}"#,
            r#"{"event":"agent","initiative":"a","response":"dos","timestamp":"2026-01-01T00:00:01"}"#,
            "esto no es json",
            r#"{"event":"user","initiative":"b","message":"tres"}"#,
            r#"{"event":"agent","initiative":"c","response":"ignorada"}"#,
            r#"{"event":"agent","initiative":"b","response":"cuatro","timestamp":"2026-01-02T00:00:00"}"#,
            r#"{"event":"otro","initiative":"b"}"#,
        ];
        std::fs::write(sessions.join("latest.jsonl"), lines.join("\n")).unwrap();
        let store = HistoryStore::open(&path).unwrap();
        let turns = store.list_records(10).unwrap().turns;
        let summary: Vec<(String, String, String, String)> = turns
            .iter()
            .rev()
            .map(|t| {
                let text = |key: &str| t[key].as_str().unwrap().to_string();
                (text("initiative"), text("user_message"), text("assistant_message"), text("timestamp"))
            })
            .collect();
        assert_eq!(
            summary,
            vec![
                ("a".into(), "uno".into(), "dos".into(), "2026-01-01T00:00:00".into()),
                ("b".into(), "tres".into(), "cuatro".into(), "2026-01-02T00:00:00".into()),
            ]
        );
        assert_eq!(turns[0]["source_hash"].as_str().unwrap().len(), 64);
        // Reabrir no duplica: la marca de importación manda.
        drop(store);
        assert_eq!(HistoryStore::open(&path).unwrap().list_records(10).unwrap().turns.len(), 2);
    }

    #[test]
    fn a_new_database_has_private_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let (_tmp, store) = store();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(store.path()), 0o600);
        assert_eq!(mode(store.path().parent().unwrap()), 0o700);
        assert_eq!(store.vector_error(), None, "sqlite-vec va enlazado: no hay degradación");
    }
}
