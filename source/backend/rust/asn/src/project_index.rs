//! Índice SQLite reconstruible de `spec-native/`, alimentado por el MCP de SpecNative.
//!
//! Los Markdown siguen siendo la fuente de verdad: el índice es una copia derivada que responde
//! preguntas estructurales (qué tareas están listas, qué depende de qué, qué tareas tocan un
//! archivo) sin abrir documentos. Se reconstruye entero en un archivo temporal que luego se
//! intercambia, así que una construcción interrumpida nunca daña el índice anterior, y se puede
//! borrar en cualquier momento. Port de `project_index.py`; comparte archivo y `source_hash` con él.

use std::path::{Component, Path, PathBuf};

use rusqlite::{Connection, params, types::Value as Sql};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::chunks::{self, split_document};
use crate::database::{self, DatabaseError, INDEX, database_path, ensure_private_dir, restrict};
use crate::ports::mcp::{McpError, McpPort};

pub const MISSING_TASKS_WARNING: &str = "El MCP no exporta tareas ni decisiones (hace falta un framework con export_index(detailed)); se indexaron sólo las specs.";

#[derive(Debug, thiserror::Error)]
pub enum IndexError {
    #[error("{0}")]
    Mcp(#[from] McpError),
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
    #[error("{0}")]
    Invalid(String),
}

#[derive(Debug, Clone)]
pub struct IndexReport {
    pub path: PathBuf,
    /// En el orden en que se muestran.
    pub counts: Vec<(String, i64)>,
    pub source_hash: String,
    pub warnings: Vec<String>,
    pub dangling_dependencies: i64,
}

#[derive(Debug, Clone)]
pub struct Document {
    pub path: String,
    pub kind: &'static str,
    pub doc_id: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct Snapshot {
    pub data: Value,
    pub documents: Vec<Document>,
    pub warnings: Vec<String>,
}

pub fn index_path(repo: &Path) -> PathBuf {
    database_path(repo, "index")
}

// ---------------------------------------------------------------------------------------------
// JSON como lo escribe Python (`json.dumps(..., sort_keys=True, ensure_ascii=False)`): el hash de
// la fuente es el de ese texto, y el índice del piloto y el de Rust deben coincidir.

fn python_string(text: &str, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

pub(crate) fn python_json(value: &Value, sort_keys: bool) -> String {
    fn write(value: &Value, sort_keys: bool, out: &mut String) {
        match value {
            Value::Null => out.push_str("null"),
            Value::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
            Value::Number(number) => out.push_str(&number.to_string()),
            Value::String(text) => python_string(text, out),
            Value::Array(items) => {
                out.push('[');
                for (position, item) in items.iter().enumerate() {
                    if position > 0 {
                        out.push_str(", ");
                    }
                    write(item, sort_keys, out);
                }
                out.push(']');
            }
            Value::Object(map) => {
                out.push('{');
                let mut entries: Vec<(&String, &Value)> = map.iter().collect();
                if sort_keys {
                    entries.sort_by(|a, b| a.0.cmp(b.0));
                }
                for (position, (key, item)) in entries.into_iter().enumerate() {
                    if position > 0 {
                        out.push_str(", ");
                    }
                    python_string(key, out);
                    out.push_str(": ");
                    write(item, sort_keys, out);
                }
                out.push('}');
            }
        }
    }
    let mut out = String::new();
    write(value, sort_keys, &mut out);
    out
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

// ---------------------------------------------------------------------------------------------

/// Pide al MCP todo lo que puede exportar y degrada con un aviso si no puede.
///
/// Un MCP anterior a `detailed` rechaza el argumento o lo ignora; en ambos casos el resultado no
/// trae `tasks` y sólo hay un aviso, nunca un error.
pub async fn fetch_source<P: McpPort>(mcp: &P) -> Result<(Value, Vec<String>), IndexError> {
    let detailed = mcp.call("export_index", serde_json::json!({"detailed": true})).await.ok().and_then(parse_export);
    let data = match detailed {
        Some(data) => data,
        None => parse_export(mcp.call("export_index", Value::Object(Map::new())).await?)
            .ok_or_else(|| IndexError::Invalid("export_index no devolvió un objeto JSON".into()))?,
    };
    let warnings = if data.get("tasks").is_some() { Vec::new() } else { vec![MISSING_TASKS_WARNING.to_string()] };
    Ok((data, warnings))
}

fn parse_export(result: Value) -> Option<Value> {
    let value = match result {
        Value::String(text) => serde_json::from_str(&text).ok()?,
        other => other,
    };
    value.is_object().then_some(value)
}

fn string_field<'a>(item: &'a Value, key: &str) -> Option<&'a str> {
    item.get(key).and_then(Value::as_str)
}

/// Como la veracidad de Python: ausente, nulo, vacío, 0 y falso no cuentan.
fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|n| n != 0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(items)) => !items.is_empty(),
        Some(Value::Object(map)) => !map.is_empty(),
    }
}

fn items<'a>(data: &'a Value, key: &str) -> &'a [Value] {
    data.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

/// Normaliza `.` y `..` sin tocar el disco, para decidir si una ruta sale del repositorio aunque no exista.
fn normalized(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            Component::ParentDir => {
                result.pop();
            }
            Component::CurDir => {}
            other => result.push(other.as_os_str()),
        }
    }
    result
}

/// Lee los Markdown que el MCP declaró en su export, y ninguna otra ruta.
pub fn read_documents(repo: &Path, data: &Value) -> Result<(Vec<Document>, Vec<String>), IndexError> {
    let declared = items(data, "specs")
        .iter()
        .filter(|item| truthy(item.get("_path")))
        .map(|item| ("spec", item, "id"))
        .chain(
            items(data, "task_files")
                .iter()
                .filter(|item| truthy(item.get("_path")))
                .map(|item| ("tasks", item, "initiative")),
        )
        .chain(
            items(data, "decisions")
                .iter()
                .filter(|item| truthy(item.get("_path")))
                .map(|item| ("decision", item, "id")),
        );

    let root = repo.canonicalize().map_err(|source| IndexError::Io { path: repo.to_path_buf(), source })?;
    let mut documents = Vec::new();
    let mut warnings = Vec::new();
    let mut seen = Vec::<String>::new();
    for (kind, item, id_key) in declared {
        let Some(relative) = string_field(item, "_path") else { continue };
        if seen.iter().any(|known| known == relative) {
            continue;
        }
        seen.push(relative.to_string());
        let joined = root.join(relative);
        if !normalized(&joined).starts_with(&root) {
            warnings.push(format!("Se ignoró {relative}: queda fuera del repositorio."));
            continue;
        }
        match joined.canonicalize() {
            Ok(real) if !real.starts_with(&root) => {
                warnings.push(format!("Se ignoró {relative}: queda fuera del repositorio."));
            }
            Ok(real) if real.is_file() => {
                let text =
                    std::fs::read_to_string(&real).map_err(|source| IndexError::Io { path: real.clone(), source })?;
                documents.push(Document {
                    path: relative.to_string(),
                    kind,
                    doc_id: string_field(item, id_key).map(str::to_string),
                    text,
                });
            }
            _ => warnings.push(format!("No se encontró {relative}, declarado por el MCP.")),
        }
    }
    Ok((documents, warnings))
}

/// Todo de lo que se construye un índice: el export del MCP y el texto de los documentos que nombra.
pub fn snapshot(repo: &Path, data: Value, warnings: Vec<String>) -> Result<Snapshot, IndexError> {
    let (documents, missing) = read_documents(repo, &data)?;
    Ok(Snapshot { data, documents, warnings: warnings.into_iter().chain(missing).collect() })
}

impl Snapshot {
    /// Hash del export y de cada documento: una edición de prosa deja el índice desactualizado.
    pub fn digest(&self) -> String {
        let mut content = Map::new();
        for document in &self.documents {
            content.insert(document.path.clone(), Value::String(sha256_hex(document.text.as_bytes())));
        }
        let mut payload = Map::new();
        payload.insert("export".into(), self.data.clone());
        payload.insert("documents".into(), Value::Object(content));
        sha256_hex(python_json(&Value::Object(payload), true).as_bytes())
    }
}

fn initiative_of(path: &str) -> String {
    Path::new(path)
        .parent()
        .and_then(Path::file_name)
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Un valor del export como valor SQL; lo que SQLite no admite (listas, objetos) va como su JSON.
fn sql(value: Option<&Value>) -> Sql {
    match value {
        None | Some(Value::Null) => Sql::Null,
        Some(Value::Bool(flag)) => Sql::Integer(i64::from(*flag)),
        Some(Value::Number(number)) => match number.as_i64() {
            Some(integer) => Sql::Integer(integer),
            None => Sql::Real(number.as_f64().unwrap_or_default()),
        },
        Some(Value::String(text)) => Sql::Text(text.clone()),
        Some(other) => Sql::Text(python_json(other, false)),
    }
}

fn required<'a>(item: &'a Value, key: &str, what: &str) -> Result<&'a str, IndexError> {
    string_field(item, key).ok_or_else(|| IndexError::Invalid(format!("El export trae {what} sin `{key}`.")))
}

fn populate(connection: &Connection, data: &Value) -> Result<Vec<(String, i64)>, IndexError> {
    let mut spec_of_initiative: Vec<(String, Value)> = Vec::new();
    for task_file in items(data, "task_files") {
        let initiative = if truthy(task_file.get("initiative")) {
            string_field(task_file, "initiative").unwrap_or_default().to_string()
        } else {
            initiative_of(required(task_file, "_path", "un archivo de tareas")?)
        };
        let spec_id = task_file.get("spec_id").cloned().unwrap_or(Value::Null);
        spec_of_initiative.retain(|(known, _)| *known != initiative);
        spec_of_initiative.push((initiative, spec_id));
    }
    let spec_for = |initiative: &str| {
        spec_of_initiative
            .iter()
            .find(|(known, _)| known == initiative)
            .map(|(_, spec)| sql(Some(spec)))
            .unwrap_or(Sql::Null)
    };

    for spec in items(data, "specs") {
        if !truthy(spec.get("id")) {
            continue;
        }
        let path = required(spec, "_path", "una spec")?;
        connection.execute(
            "INSERT OR REPLACE INTO specs (id, initiative, state, owner, created_at, updated_at, path) VALUES (?, ?, ?, ?, ?, ?, ?)",
            params![
                sql(spec.get("id")),
                initiative_of(path),
                sql(spec.get("state")),
                sql(spec.get("owner")),
                sql(spec.get("created_at")),
                sql(spec.get("updated_at")),
                path
            ],
        )?;
        for relation in ["related_tasks", "related_decisions"] {
            for target in spec.get(relation).and_then(Value::as_array).into_iter().flatten() {
                connection.execute(
                    "INSERT OR IGNORE INTO links (source, target, relation) VALUES (?, ?, ?)",
                    params![sql(spec.get("id")), sql(Some(target)), relation],
                )?;
            }
        }
    }
    for task in items(data, "tasks") {
        let id = required(task, "id", "una tarea")?;
        let initiative = required(task, "initiative", "una tarea")?;
        let title = if truthy(task.get("title")) { sql(task.get("title")) } else { Sql::Text(id.to_string()) };
        let state = if truthy(task.get("state")) { sql(task.get("state")) } else { Sql::Text("todo".into()) };
        let source = if truthy(task.get("source")) { sql(task.get("source")) } else { Sql::Text(String::new()) };
        connection.execute(
            "INSERT OR REPLACE INTO tasks (id, initiative, spec_id, title, state, priority, owner, source) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            params![id, initiative, spec_for(initiative), title, state, sql(task.get("priority")), sql(task.get("owner")), source],
        )?;
        for dependency in task.get("dependencies").and_then(Value::as_array).into_iter().flatten() {
            connection.execute(
                "INSERT OR IGNORE INTO task_dependencies (task_id, depends_on) VALUES (?, ?)",
                params![id, sql(Some(dependency))],
            )?;
        }
        for path in task.get("expected_files").and_then(Value::as_array).into_iter().flatten() {
            connection.execute(
                "INSERT OR IGNORE INTO task_files (task_id, path) VALUES (?, ?)",
                params![id, sql(Some(path))],
            )?;
        }
    }
    for decision in items(data, "decisions") {
        if !truthy(decision.get("id")) {
            continue;
        }
        let path = required(decision, "_path", "una decisión")?;
        connection.execute(
            "INSERT OR REPLACE INTO decisions (id, title, status, path) VALUES (?, ?, ?, ?)",
            params![sql(decision.get("id")), sql(decision.get("title")), sql(decision.get("status")), path],
        )?;
        for relation in ["related_specs", "related_tasks"] {
            for target in decision.get(relation).and_then(Value::as_array).into_iter().flatten() {
                connection.execute(
                    "INSERT OR IGNORE INTO links (source, target, relation) VALUES (?, ?, ?)",
                    params![sql(decision.get("id")), sql(Some(target)), relation],
                )?;
            }
        }
    }
    let mut counts = Vec::new();
    for table in ["specs", "tasks", "task_dependencies", "decisions", "links"] {
        let count: i64 = connection.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| row.get(0))?;
        counts.push((table.to_string(), count));
    }
    Ok(counts)
}

fn populate_chunks(connection: &Connection, documents: &[Document]) -> Result<i64, IndexError> {
    for document in documents {
        let fallback =
            Path::new(&document.path).file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
        let mut ids: Vec<i64> = Vec::new();
        for chunk in split_document(&document.text, &fallback, chunks::MAX_CHARS) {
            let parent = chunk.parent.map(|position| ids[position]);
            connection.execute(
                "INSERT INTO chunks (parent_id, level, doc_path, doc_id, kind, heading, position, text, text_hash) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params![
                    parent,
                    chunk.level,
                    document.path,
                    document.doc_id,
                    document.kind,
                    chunk.heading,
                    chunk.position as i64,
                    chunk.text,
                    chunk.text_hash
                ],
            )?;
            ids.push(connection.last_insert_rowid());
        }
    }
    connection.execute("INSERT INTO chunks_fts(chunks_fts) VALUES ('rebuild')", [])?;
    Ok(connection.query_row("SELECT COUNT(*) FROM chunks", [], |row| row.get(0))?)
}

fn fill(
    connection: &mut Connection,
    captured: &Snapshot,
    digest: &str,
) -> Result<(Vec<(String, i64)>, i64), IndexError> {
    database::migrate(connection, &INDEX)?;
    let transaction = connection.transaction()?;
    let mut counts = populate(&transaction, &captured.data)?;
    counts.push(("chunks".to_string(), populate_chunks(&transaction, &captured.documents)?));
    let dangling: i64 = transaction.query_row("SELECT COUNT(*) FROM dangling_dependencies", [], |row| row.get(0))?;
    let counts_json = Value::Object(counts.iter().map(|(name, count)| (name.clone(), Value::from(*count))).collect());
    let warnings_json = Value::Array(captured.warnings.iter().cloned().map(Value::String).collect());
    let built_at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Micros, false);
    for (key, value) in [
        ("source_hash", digest.to_string()),
        ("built_at", built_at),
        ("counts", python_json(&counts_json, false)),
        ("warnings", python_json(&warnings_json, false)),
    ] {
        transaction.execute("INSERT INTO meta (key, value) VALUES (?, ?)", params![key, value])?;
    }
    transaction.commit()?;
    Ok((counts, dangling))
}

/// Reconstruye el índice de `repo` y reemplaza el archivo anterior de forma atómica.
pub fn build(repo: &Path, captured: &Snapshot) -> Result<IndexReport, IndexError> {
    let digest = captured.digest();
    let target = index_path(repo);
    if let Some(parent) = target.parent() {
        ensure_private_dir(parent)?;
    }
    let scratch =
        target.with_file_name(format!("{}.building", target.file_name().unwrap_or_default().to_string_lossy()));
    let _ = std::fs::remove_file(&scratch);
    let outcome = Connection::open(&scratch)
        .map_err(IndexError::from)
        .and_then(|mut connection| fill(&mut connection, captured, &digest));
    let (counts, dangling) = match outcome {
        Ok(done) => done,
        Err(error) => {
            let _ = std::fs::remove_file(&scratch);
            return Err(error);
        }
    };
    // La caché de embeddings sobrevive a la reconstrucción; si no se puede copiar, sólo se pierde
    // la caché (los vectores se volverán a pedir), nunca el índice.
    let _ = carry_embedding_cache(&scratch, &target);
    restrict(&scratch, 0o600);
    std::fs::rename(&scratch, &target).map_err(|source| IndexError::Io { path: target.clone(), source })?;
    Ok(IndexReport {
        path: target,
        counts,
        source_hash: digest,
        warnings: captured.warnings.clone(),
        dangling_dependencies: dangling,
    })
}

/// Copia la caché de embeddings del índice anterior (si lo hay y la tiene) al recién construido.
fn carry_embedding_cache(scratch: &Path, previous: &Path) -> Result<usize, rusqlite::Error> {
    if !previous.exists() {
        return Ok(0);
    }
    let connection = Connection::open(scratch)?;
    connection.execute("ATTACH DATABASE ? AS previous", [previous.to_string_lossy()])?;
    let has_cache: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM previous.sqlite_master WHERE type = 'table' AND name = 'embeddings')",
        [],
        |row| row.get(0),
    )?;
    let copied = if has_cache {
        connection.execute(
            "INSERT OR IGNORE INTO embeddings (text_hash, fingerprint, dimension, vector) \
             SELECT text_hash, fingerprint, dimension, vector FROM previous.embeddings",
            [],
        )?
    } else {
        0
    };
    connection.execute("DETACH DATABASE previous", [])?;
    Ok(copied)
}

/// Lo que el índice guardado dice de sí mismo.
#[derive(Debug, PartialEq, Eq)]
pub enum Stored {
    Missing,
    Unreadable,
    Built { source_hash: Option<String>, built_at: Option<String> },
}

pub fn stored(repo: &Path) -> Stored {
    let target = index_path(repo);
    if !target.exists() {
        return Stored::Missing;
    }
    let read = |connection: &Connection, key: &str| {
        connection.query_row("SELECT value FROM meta WHERE key = ?", [key], |row| row.get::<_, String>(0)).ok()
    };
    match Connection::open_with_flags(&target, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY) {
        Ok(connection) if connection.query_row("SELECT COUNT(*) FROM meta", [], |row| row.get::<_, i64>(0)).is_ok() => {
            Stored::Built { source_hash: read(&connection, "source_hash"), built_at: read(&connection, "built_at") }
        }
        _ => Stored::Unreadable,
    }
}

/// `(al día, motivo)`: compara el hash guardado con el del export actual.
pub fn is_current(stored: &Stored, current: Option<&Snapshot>) -> (bool, String) {
    match stored {
        Stored::Missing => (false, "no existe: ejecuta `asn index build`".into()),
        Stored::Unreadable => (false, "no se puede leer: ejecuta `asn index build`".into()),
        Stored::Built { source_hash, built_at } => match (source_hash, current) {
            (Some(hash), Some(snapshot)) if *hash == snapshot.digest() => {
                (true, format!("al día (construido {})", built_at.as_deref().unwrap_or("?")))
            }
            _ => (false, "desactualizado: ejecuta `asn index build`".into()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn python_json_matches_python_dumps_with_sorted_keys() {
        let value = json!({"b": [1, 2.5, null, true], "a": "ñ\"\n\u{1}\\", "c": {}, "d": []});
        assert_eq!(
            python_json(&value, true),
            "{\"a\": \"ñ\\\"\\n\\u0001\\\\\", \"b\": [1, 2.5, null, true], \"c\": {}, \"d\": []}"
        );
        assert_eq!(python_json(&json!({"z": 1, "a": 2}), false), "{\"z\": 1, \"a\": 2}");
    }

    #[test]
    fn a_path_outside_the_repository_is_ignored_even_if_it_does_not_exist() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("repo");
        std::fs::create_dir_all(repo.join("spec-native")).unwrap();
        std::fs::write(repo.join("spec-native/SPEC.md"), "# S\n\ntexto\n").unwrap();
        std::fs::write(tmp.path().join("secreto.md"), "# no\n").unwrap();
        let data = json!({"specs": [
            {"id": "SPEC-1", "_path": "spec-native/SPEC.md"},
            {"id": "SPEC-2", "_path": "../secreto.md"},
            {"id": "SPEC-3", "_path": "../noexiste.md"},
            {"id": "SPEC-4", "_path": "spec-native/falta.md"},
            {"id": "SPEC-5", "_path": "spec-native/SPEC.md"}
        ]});
        let (documents, warnings) = read_documents(&repo, &data).unwrap();
        assert_eq!(documents.iter().map(|d| d.path.as_str()).collect::<Vec<_>>(), vec!["spec-native/SPEC.md"]);
        assert_eq!(
            warnings,
            vec![
                "Se ignoró ../secreto.md: queda fuera del repositorio.",
                "Se ignoró ../noexiste.md: queda fuera del repositorio.",
                "No se encontró spec-native/falta.md, declarado por el MCP.",
            ]
        );
    }

    #[test]
    fn a_symlink_that_leaves_the_repository_is_ignored() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::write(tmp.path().join("fuera.md"), "# fuera\n").unwrap();
        std::os::unix::fs::symlink(tmp.path().join("fuera.md"), repo.join("enlace.md")).unwrap();
        let (documents, warnings) =
            read_documents(&repo, &json!({"specs": [{"id": "S", "_path": "enlace.md"}]})).unwrap();
        assert!(documents.is_empty());
        assert_eq!(warnings, vec!["Se ignoró enlace.md: queda fuera del repositorio."]);
    }
}
