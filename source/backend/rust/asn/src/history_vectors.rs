//! Memoria vectorial de la conversación: reindexación en segundo plano y recuerdo por significado.
//! Port de la parte de embeddings de `HistoryStore` (history.py); usa las mismas tablas `vec0`
//! (`memory_vectors_<huella>`), las mismas claves de `metadata` y los mismos mensajes, de modo que
//! una base escrita por el piloto se lee aquí y al revés.
//!
//! Los vectores viven fuera de `user_version` (DEC-0004): son derivados, y borrar el historial los
//! borra con él.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rusqlite::{Connection, OptionalExtension, params};

use crate::agent::Memory;
use crate::embeddings::{EmbedError, Embedder};
use crate::history::History;
use crate::history_store::{HistoryError, HistoryStore, Worker};
use crate::vectors;

const PREFIX: &str = "memory_vectors_";
const BATCH: i64 = 32;
const REBUILDING: &str = "La memoria vectorial se está reconstruyendo en segundo plano.";

/// Por qué falló una reindexación o una búsqueda; sólo su clase se muestra.
#[derive(Debug, thiserror::Error)]
enum VectorFailure {
    #[error("{0}")]
    Embed(#[from] EmbedError),
    #[error("{0}")]
    Store(#[from] HistoryError),
    #[error("{0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("{0}")]
    Invalid(&'static str),
}

impl VectorFailure {
    fn kind(&self) -> &'static str {
        match self {
            VectorFailure::Embed(error) => error.kind(),
            VectorFailure::Store(_) | VectorFailure::Sqlite(_) => "DatabaseError",
            VectorFailure::Invalid(_) => "ValueError",
        }
    }
}

fn metadata(connection: &Connection, key: &str) -> rusqlite::Result<Option<String>> {
    connection.query_row("SELECT value FROM metadata WHERE key = ?", [key], |row| row.get(0)).optional()
}

fn set_metadata(connection: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    connection.execute("INSERT OR REPLACE INTO metadata(key,value) VALUES(?,?)", params![key, value]).map(|_| ())
}

fn count(connection: &Connection, table: &str) -> rusqlite::Result<i64> {
    connection.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| row.get(0))
}

fn fingerprint_of(embedder: &dyn Embedder) -> String {
    vectors::profile_fingerprint(embedder.model(), embedder.base_url())
}

impl HistoryStore {
    pub(crate) fn embedder(&self) -> Option<Arc<dyn Embedder>> {
        self.shared.embedder.lock().ok().and_then(|guard| guard.clone())
    }

    pub fn vector_enabled(&self) -> bool {
        self.shared.vector_enabled.load(Ordering::SeqCst)
    }

    pub fn set_vector_enabled(&self, enabled: bool) {
        self.shared.vector_enabled.store(enabled, Ordering::SeqCst);
    }

    /// Desactiva la búsqueda vectorial y explica por qué; el historial SQL sigue funcionando.
    pub fn disable_vectors(&self, reason: impl Into<String>) {
        self.set_vector_enabled(false);
        self.set_vector_error(Some(reason.into()));
    }

    /// Selecciona un perfil de embeddings y programa una reindexación reanudable en segundo plano.
    pub fn configure_embeddings(&self, embedder: Arc<dyn Embedder>) {
        if let Ok(mut guard) = self.shared.embedder.lock() {
            *guard = Some(embedder);
        }
        if !self.shared.vec_loaded.load(Ordering::SeqCst) {
            self.set_vector_enabled(false);
            return;
        }
        self.set_vector_enabled(true);
        self.set_vector_error(None);
        self.start_reindex();
    }

    /// Anota que el perfil superó `asn --test-embeddings`: sin esa marca el agente no lo usa.
    pub fn mark_embedding_profile_tested(&self, model: &str, base_url: Option<&str>) -> Result<(), HistoryError> {
        let fingerprint = vectors::profile_fingerprint(model, base_url);
        set_metadata(&self.connect()?, "embedding_test_fingerprint", &fingerprint)?;
        Ok(())
    }

    pub fn embedding_profile_was_tested(&self, model: &str, base_url: Option<&str>) -> bool {
        let fingerprint = vectors::profile_fingerprint(model, base_url);
        self.connect()
            .ok()
            .and_then(|connection| metadata(&connection, "embedding_test_fingerprint").ok().flatten())
            .is_some_and(|stored| stored == fingerprint)
    }

    /// Pide a un hilo en marcha que se detenga sin esperarlo: ya no escribirá nada.
    pub(crate) fn cancel_reindex(&self) {
        if let Ok(mut worker) = self.shared.worker.lock()
            && let Some(running) = worker.take()
        {
            running.cancel.store(true, Ordering::SeqCst);
        }
    }

    /// Espera a que termine la reindexación; `true` si ya no hay hilo en marcha.
    pub fn wait_for_reindex(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            let finished =
                self.shared.worker.lock().map_or(true, |worker| worker.as_ref().is_none_or(|w| w.handle.is_finished()));
            if finished {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Marca la reconstrucción y lanza el hilo, salvo que el perfil ya esté al día.
    pub(crate) fn start_reindex(&self) {
        let Some(embedder) = self.embedder() else { return };
        if !self.shared.vec_loaded.load(Ordering::SeqCst) {
            return;
        }
        let Ok(_guard) = self.shared.vector_lock.lock() else { return };
        let fingerprint = fingerprint_of(embedder.as_ref());
        let prepared = (|| -> Result<bool, VectorFailure> {
            let connection = self.connect()?;
            let state_key = format!("vector_state_{fingerprint}");
            let table = vectors::table_name(PREFIX, &fingerprint);
            let ready = metadata(&connection, &state_key)? == Some("ready".into());
            let total = count(&connection, "turns")?;
            let indexed = if vectors::table_exists(&connection, &table)? { count(&connection, &table)? } else { 0 };
            if ready && total <= indexed {
                set_metadata(&connection, "vector_active_fingerprint", &fingerprint)?;
                return Ok(false);
            }
            set_metadata(&connection, &state_key, "building")?;
            set_metadata(&connection, &format!("vector_build_fingerprint_{fingerprint}"), &fingerprint)?;
            Ok(true)
        })();
        match prepared {
            Ok(false) => {}
            Ok(true) => {
                self.set_vector_error(Some(REBUILDING.into()));
                let Ok(mut worker) = self.shared.worker.lock() else { return };
                if worker.as_ref().is_some_and(|running| !running.handle.is_finished()) {
                    return;
                }
                let cancel = Arc::new(AtomicBool::new(false));
                let store = self.clone();
                let signal = cancel.clone();
                let spawned = std::thread::Builder::new()
                    .name("asn-vector-reindex".into())
                    .spawn(move || store.reindex_worker(embedder, &fingerprint, &signal));
                if let Ok(handle) = spawned {
                    *worker = Some(Worker { handle, cancel });
                }
            }
            Err(error) => self.disable_vectors(format!(
                "No se pudo reconstruir el índice vectorial ({}); el historial SQL se conserva.",
                error.kind()
            )),
        }
    }

    fn reindex_worker(&self, embedder: Arc<dyn Embedder>, fingerprint: &str, cancel: &AtomicBool) {
        if let Err(error) = self.reindex(embedder.as_ref(), fingerprint, cancel) {
            self.disable_vectors(format!(
                "No se pudo reconstruir el índice vectorial ({}); el historial SQL se conserva.",
                error.kind()
            ));
            if let Ok(connection) = self.connect() {
                let _ = set_metadata(&connection, &format!("vector_state_{fingerprint}"), "failed");
            }
        }
    }

    /// Embebe por lotes los turnos que aún no tienen vector, hasta dejar el perfil `ready`.
    fn reindex(&self, embedder: &dyn Embedder, fingerprint: &str, cancel: &AtomicBool) -> Result<(), VectorFailure> {
        let table = vectors::table_name(PREFIX, fingerprint);
        let state_key = format!("vector_state_{fingerprint}");
        let dimension_key = format!("vector_build_dimension_{fingerprint}");
        let build_key = format!("vector_build_fingerprint_{fingerprint}");

        // Un solo reindexador por base, aunque haya varios procesos `asn`.
        let lock_path = {
            let mut name = self.path.file_name().unwrap_or_default().to_os_string();
            name.push(".reindex.lock");
            self.path.with_file_name(name)
        };
        let lock_file = std::fs::OpenOptions::new().create(true).append(true).open(&lock_path).ok();
        if let Some(file) = &lock_file {
            crate::database::restrict(&lock_path, 0o600);
            let _ = file.lock();
        }

        let mut dimension: Option<usize> = None;
        loop {
            if cancel.load(Ordering::SeqCst) {
                return Ok(());
            }
            let rows = {
                let _guard = self.shared.vector_lock.lock().ok();
                let connection = self.connect()?;
                if let Some(stored) = metadata(&connection, &dimension_key)?.and_then(|value| value.parse().ok()) {
                    dimension = Some(stored);
                }
                let exists = vectors::table_exists(&connection, &table)?;
                if metadata(&connection, &state_key)? == Some("ready".into()) {
                    let indexed = if exists { count(&connection, &table)? } else { 0 };
                    if count(&connection, "turns")? <= indexed {
                        set_metadata(&connection, "vector_active_fingerprint", fingerprint)?;
                        return Ok(());
                    }
                }
                let sql = if exists {
                    format!(
                        "SELECT id,initiative,user_message,assistant_message FROM turns WHERE id NOT IN (SELECT rowid FROM {table}) ORDER BY id LIMIT {BATCH}"
                    )
                } else {
                    format!("SELECT id,initiative,user_message,assistant_message FROM turns ORDER BY id LIMIT {BATCH}")
                };
                let rows = connection
                    .prepare(&sql)?
                    .query_map([], |row| {
                        Ok((
                            row.get::<_, i64>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, String>(2)?,
                            row.get::<_, String>(3)?,
                        ))
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                if rows.is_empty() {
                    set_metadata(&connection, "vector_active_fingerprint", fingerprint)?;
                    if let Some(size) = dimension {
                        set_metadata(&connection, "vector_dimension", &size.to_string())?;
                    }
                    set_metadata(&connection, &state_key, "ready")?;
                    connection.execute("DELETE FROM metadata WHERE key IN (?,?)", params![build_key, dimension_key])?;
                    self.set_vector_error(None);
                    return Ok(());
                }
                rows
            };
            for (id, initiative, user, assistant) in rows {
                let vector = embedder.embed(&format!("Usuario: {user}\nAgente: {assistant}"))?;
                if cancel.load(Ordering::SeqCst) {
                    return Ok(());
                }
                if vector.is_empty() {
                    return Err(VectorFailure::Invalid("embedding vacío"));
                }
                if dimension.is_some_and(|size| size != vector.len()) {
                    return Err(VectorFailure::Invalid("dimensiones de embedding inconsistentes"));
                }
                dimension = Some(vector.len());
                let _guard = self.shared.vector_lock.lock().ok();
                if cancel.load(Ordering::SeqCst) {
                    return Ok(());
                }
                let connection = self.connect()?;
                if !vectors::table_exists(&connection, &table)? {
                    vectors::create_table(&connection, &table, vector.len(), "+initiative TEXT")?;
                }
                set_metadata(&connection, &dimension_key, &vector.len().to_string())?;
                connection.execute(
                    &format!("INSERT OR REPLACE INTO {table}(rowid,embedding,initiative) VALUES(?,?,?)"),
                    params![id, vectors::serialize(&vector), initiative],
                )?;
            }
        }
    }

    /// Turnos anteriores parecidos al mensaje, los de `initiative` primero. Vacío si la memoria
    /// vectorial no está lista; nunca falla: ante un error la desactiva y el agente sigue sin ella.
    pub fn recall_similar(&self, query: &str, initiative: &str, limit: usize) -> Vec<Memory> {
        let Some(embedder) = self.embedder().filter(|_| self.vector_enabled()) else { return Vec::new() };
        match self.try_recall(embedder.as_ref(), query, initiative, limit) {
            Ok(memories) => memories,
            Err(error) => {
                self.disable_vectors(format!(
                    "El endpoint de chat no admite embeddings o la búsqueda falló ({}); el agente continúa sin recuerdos vectoriales.",
                    error.kind()
                ));
                Vec::new()
            }
        }
    }

    fn try_recall(
        &self,
        embedder: &dyn Embedder,
        query: &str,
        initiative: &str,
        limit: usize,
    ) -> Result<Vec<Memory>, VectorFailure> {
        let fingerprint = fingerprint_of(embedder);
        let connection = self.connect()?;
        let ready = metadata(&connection, &format!("vector_state_{fingerprint}"))? == Some("ready".into());
        if !ready || metadata(&connection, "vector_active_fingerprint")?.as_deref() != Some(fingerprint.as_str()) {
            drop(connection);
            self.start_reindex();
            return Ok(Vec::new());
        }
        let table = vectors::table_name(PREFIX, &fingerprint);
        let vector = embedder.embed(query)?;
        let nearest = vectors::nearest(&connection, &table, &vector, (limit * 4).max(limit))?;
        if nearest.is_empty() {
            return Ok(Vec::new());
        }
        let marks = vec!["?"; nearest.len()].join(",");
        let mut statement = connection.prepare(&format!(
            "SELECT id,initiative,user_message,assistant_message FROM turns WHERE id IN ({marks})"
        ))?;
        let mut turns = statement
            .query_map(rusqlite::params_from_iter(nearest.iter().map(|(id, _)| *id)), |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let distance = |id: i64| nearest.iter().find(|(known, _)| *known == id).map_or(f64::MAX, |(_, d)| *d);
        turns.sort_by(|a, b| {
            (a.1 != initiative, distance(a.0))
                .partial_cmp(&(b.1 != initiative, distance(b.0)))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        Ok(turns
            .into_iter()
            .take(limit)
            .map(|(_, initiative, user, assistant)| Memory { initiative, user, assistant })
            .collect())
    }
}

impl History for HistoryStore {
    fn recall(&self, message: &str, initiative: &str) -> Vec<Memory> {
        self.recall_similar(message, initiative, 5)
    }

    fn record_turn(&self, user_message: &str, assistant_text: &str, initiative: &str, session_id: &str) {
        let session = Some(session_id).filter(|id| !id.is_empty());
        if HistoryStore::record_turn(self, user_message, assistant_text, initiative, session).is_ok()
            && self.vector_enabled()
            && self.embedder().is_some()
        {
            self.start_reindex();
        }
    }

    fn record_call(&self, call: &crate::history_store::CallRecord) {
        // Un historial que falla nunca debe romper la conversación.
        let _ = HistoryStore::record_call(self, call);
    }

    fn vector_error(&self) -> Option<String> {
        HistoryStore::vector_error(self)
    }
}
