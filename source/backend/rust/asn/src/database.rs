//! Esquemas SQLite versionados y compartidos con el piloto (DEC-0003, `docs/sqlite-contract.md`).
//!
//! Cada base guarda su esquema en archivos `.sql` numerados y anota el último aplicado en
//! `PRAGMA user_version`. Los archivos son los del piloto: se embeben con `include_str!` y no se
//! copian, porque el contrato prohíbe mantener una segunda definición del esquema.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use rusqlite::Connection;

/// Un conjunto de migraciones de una base, en orden.
#[derive(Debug, Clone, Copy)]
pub struct Schema {
    pub name: &'static str,
    /// `(nombre del archivo, contenido)`; el nombre cumple `NNNN_nombre.sql`.
    pub files: &'static [(&'static str, &'static str)],
}

macro_rules! sql {
    ($base:literal, $file:literal) => {
        ($file, include_str!(concat!("../../../../../pilot/src/specnative_pilot/resources/sql/", $base, "/", $file)))
    };
}

pub const MEMORY: Schema = Schema { name: "memory", files: &[sql!("memory", "0001_memory.sql")] };

pub const INDEX: Schema =
    Schema { name: "index", files: &[sql!("index", "0001_index.sql"), sql!("index", "0002_search.sql")] };

#[derive(Debug, thiserror::Error)]
pub enum DatabaseError {
    #[error("{0}")]
    Migration(String),
    #[error("SQLite: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

fn migration_error<T>(message: impl Into<String>) -> Result<T, DatabaseError> {
    Err(DatabaseError::Migration(message.into()))
}

/// `NNNN_nombre.sql`: cuatro dígitos, un nombre en minúsculas, dígitos o `_`, y la extensión.
fn migration_number(file_name: &str) -> Option<u32> {
    let stem = file_name.strip_suffix(".sql")?;
    let (digits, name) = stem.split_once('_')?;
    let valid_name = !name.is_empty() && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    (digits.len() == 4 && digits.chars().all(|c| c.is_ascii_digit()) && valid_name).then(|| digits.parse().ok())?
}

impl Schema {
    /// `(número, contenido)` de cada migración, en orden y sin huecos.
    fn migrations(&self) -> Result<Vec<(u32, &'static str)>, DatabaseError> {
        let mut found = Vec::new();
        for (file_name, script) in self.files {
            match migration_number(file_name) {
                Some(number) => found.push((number, *script)),
                None => return migration_error(format!("Nombre de migración no válido: {file_name}")),
            }
        }
        found.sort_by_key(|(number, _)| *number);
        if found.iter().enumerate().any(|(position, (number, _))| *number as usize != position + 1) {
            return migration_error(format!(
                "Las migraciones de {} deben numerarse 0001, 0002… sin huecos",
                self.name
            ));
        }
        Ok(found)
    }
}

pub fn user_version(connection: &Connection) -> Result<u32, DatabaseError> {
    Ok(connection.query_row("PRAGMA user_version", [], |row| row.get(0))?)
}

fn user_tables(connection: &Connection) -> Result<Vec<String>, DatabaseError> {
    let mut statement =
        connection.prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name")?;
    let names = statement.query_map([], |row| row.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
    Ok(names)
}

/// Una columna tal como la describe `PRAGMA table_info`.
struct Column {
    name: String,
    kind: String,
    not_null: bool,
    default: Option<String>,
    primary_key: bool,
}

fn columns_of(connection: &Connection, table: &str) -> Result<Vec<Column>, DatabaseError> {
    let mut statement = connection.prepare(&format!("PRAGMA table_info(\"{table}\")"))?;
    let columns = statement
        .query_map([], |row| {
            Ok(Column {
                name: row.get(1)?,
                kind: row.get(2)?,
                not_null: row.get::<_, i64>(3)? != 0,
                default: row.get(4)?,
                primary_key: row.get::<_, i64>(5)? != 0,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(columns)
}

/// Añade a una base anterior al versionado las columnas que el baseline declara y le faltan.
///
/// Las columnas esperadas salen del propio baseline aplicado a una base temporal en memoria:
/// no existe una segunda lista que mantener.
fn adopt_legacy(connection: &Connection, baseline: &str) -> Result<(), DatabaseError> {
    let reference = Connection::open_in_memory()?;
    reference.execute_batch(baseline)?;
    let existing = user_tables(connection)?;
    for table in user_tables(&reference)?.into_iter().filter(|table| existing.contains(table)) {
        let have: Vec<String> = columns_of(connection, &table)?.into_iter().map(|c| c.name).collect();
        for column in columns_of(&reference, &table)? {
            if have.contains(&column.name) {
                continue;
            }
            if column.primary_key || (column.not_null && column.default.is_none()) {
                return migration_error(format!(
                    "No se puede adoptar {table}.{}: falta y no admite valor por defecto",
                    column.name
                ));
            }
            let mut declaration = format!("\"{}\" {}", column.name, column.kind);
            if column.not_null {
                declaration.push_str(" NOT NULL");
            }
            if let Some(default) = &column.default {
                let _ = write!(declaration, " DEFAULT {default}");
            }
            connection.execute_batch(&format!("ALTER TABLE \"{table}\" ADD COLUMN {declaration}"))?;
        }
    }
    Ok(())
}

/// Lleva `connection` al último esquema de `schema` y devuelve la versión alcanzada.
///
/// - Una base ya al día no se toca.
/// - Una base con una versión mayor que la que este agente conoce se rechaza sin tocarla.
/// - Una base sin versión que ya tiene tablas es anterior al versionado: se adopta añadiendo las
///   columnas que le faltan y luego se migra como cualquier otra.
/// - Cada migración corre en su propia transacción junto con el cambio de versión.
pub fn migrate(connection: &Connection, schema: &Schema) -> Result<u32, DatabaseError> {
    let migrations = schema.migrations()?;
    let Some((latest, _)) = migrations.last().copied() else {
        return migration_error(format!("No hay migraciones en {}", schema.name));
    };
    let current = user_version(connection)?;
    if current > latest {
        return migration_error(format!(
            "La base tiene la versión {current} y este agente sólo conoce hasta la {latest}"
        ));
    }
    if current == 0 && !user_tables(connection)?.is_empty() {
        adopt_legacy(connection, migrations[0].1)?;
    }
    for (number, script) in migrations {
        if number <= current {
            continue;
        }
        if let Err(error) = connection.execute_batch(&format!("BEGIN;\n{script}\nPRAGMA user_version = {number};\nCOMMIT;")) {
            if !connection.is_autocommit() {
                let _ = connection.execute_batch("ROLLBACK");
            }
            return migration_error(format!("Falló {}: {error}", migration_file_name(schema, number)));
        }
    }
    Ok(latest)
}

fn migration_file_name(schema: &Schema, number: u32) -> &'static str {
    schema
        .files
        .iter()
        .map(|(name, _)| *name)
        .find(|name| migration_number(name) == Some(number))
        .unwrap_or("?")
}

/// `<repo>/.specnative/agent/<name>.sqlite3`.
pub fn database_path(repo: &Path, name: &str) -> PathBuf {
    repo.join(".specnative").join("agent").join(format!("{name}.sqlite3"))
}

/// Crea el directorio con permisos 0700 si hace falta.
pub fn ensure_private_dir(directory: &Path) -> Result<(), DatabaseError> {
    let io = |source| DatabaseError::Io { path: directory.to_path_buf(), source };
    std::fs::create_dir_all(directory).map_err(io)?;
    restrict(directory, 0o700);
    Ok(())
}

/// Ajusta los permisos cuando el sistema lo permite; un fallo no es un error (igual que el piloto).
#[cfg(unix)]
pub fn restrict(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode));
}

#[cfg(not(unix))]
pub fn restrict(_path: &Path, _mode: u32) {}

/// Abre la base en `path` (creándola con directorio 0700 y archivo 0600) y la migra.
pub fn open_migrated(path: &Path, schema: &Schema) -> Result<Connection, DatabaseError> {
    if let Some(parent) = path.parent() {
        ensure_private_dir(parent)?;
    }
    crate::sqlite_ext::register_vec();
    let connection = Connection::open(path)?;
    migrate(&connection, schema)?;
    restrict(path, 0o600);
    Ok(connection)
}

/// Listado determinista del esquema que producen las migraciones: lo que publica el contrato.
pub fn describe_schema(schema: &Schema) -> Result<String, DatabaseError> {
    let connection = Connection::open_in_memory()?;
    let version = migrate(&connection, schema)?;
    let mut lines = vec![format!("user_version = {version}")];

    let mut virtual_tables: Vec<(String, String)> = Vec::new();
    {
        let mut statement =
            connection.prepare("SELECT name, sql FROM sqlite_master WHERE sql LIKE 'CREATE VIRTUAL TABLE%'")?;
        for row in statement.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))? {
            virtual_tables.push(row?);
        }
    }
    let objects: Vec<(String, String, String)> = {
        let mut statement = connection.prepare(
            "SELECT type, name, tbl_name FROM sqlite_master \
             WHERE type IN ('table', 'view', 'index') AND name NOT LIKE 'sqlite_%' \
             ORDER BY CASE type WHEN 'table' THEN 0 WHEN 'view' THEN 1 ELSE 2 END, name",
        )?;
        statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
            .collect::<Result<Vec<_>, _>>()?
    };

    for (kind, name, table) in objects {
        if virtual_tables.iter().any(|(owner, _)| name.starts_with(&format!("{owner}_"))) {
            continue; // tablas sombra que SQLite crea para una tabla virtual
        }
        if let Some((_, sql)) = virtual_tables.iter().find(|(owner, _)| *owner == name) {
            lines.push(format!("virtual {}", sql.split_whitespace().collect::<Vec<_>>().join(" ")));
        } else if kind == "table" {
            lines.push(format!("table {name}"));
            for column in columns_of(&connection, &name)? {
                let mut line = format!("  {} {}", column.name, column.kind);
                if column.not_null {
                    line.push_str(" NOT NULL");
                }
                if let Some(default) = &column.default {
                    let _ = write!(line, " DEFAULT {default}");
                }
                if column.primary_key {
                    line.push_str(" PRIMARY KEY");
                }
                lines.push(line);
            }
            let indexes: Vec<(String, bool, String)> = {
                let mut statement = connection.prepare(&format!("PRAGMA index_list(\"{name}\")"))?;
                statement
                    .query_map([], |row| Ok((row.get(1)?, row.get::<_, i64>(2)? != 0, row.get(3)?)))?
                    .collect::<Result<Vec<_>, _>>()?
            };
            for (index, unique, origin) in indexes {
                if unique && origin == "u" {
                    let mut statement = connection.prepare(&format!("PRAGMA index_info(\"{index}\")"))?;
                    let columns = statement
                        .query_map([], |row| row.get::<_, String>(2))?
                        .collect::<Result<Vec<_>, _>>()?;
                    lines.push(format!("  UNIQUE ({})", columns.join(", ")));
                }
            }
        } else if kind == "view" {
            lines.push(format!("view {name}"));
        } else {
            lines.push(format!("index {name} ON {table}"));
        }
    }
    Ok(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn memory() -> Connection {
        Connection::open_in_memory().unwrap()
    }

    #[test]
    fn migration_names_follow_the_contract() {
        assert_eq!(migration_number("0001_memory.sql"), Some(1));
        assert_eq!(migration_number("0012_a_b9.sql"), Some(12));
        for bad in ["001_memory.sql", "0001-memory.sql", "0001_Memory.sql", "0001_.sql", "0001_memory.txt", "x001_a.sql"] {
            assert_eq!(migration_number(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_fresh_database_reaches_the_latest_version_and_a_second_open_changes_nothing() {
        let connection = memory();
        assert_eq!(migrate(&connection, &MEMORY).unwrap(), 1);
        assert_eq!(user_version(&connection).unwrap(), 1);
        connection.execute("INSERT INTO metadata(key,value) VALUES('k','v')", []).unwrap();
        assert_eq!(migrate(&connection, &MEMORY).unwrap(), 1);
        let value: String = connection.query_row("SELECT value FROM metadata WHERE key='k'", [], |r| r.get(0)).unwrap();
        assert_eq!(value, "v");
    }

    #[test]
    fn a_database_from_a_newer_agent_is_refused_untouched() {
        let connection = memory();
        connection.execute_batch("PRAGMA user_version = 9").unwrap();
        let error = migrate(&connection, &MEMORY).unwrap_err().to_string();
        assert!(error.contains("versión 9") && error.contains("hasta la 1"), "{error}");
        assert!(user_tables(&connection).unwrap().is_empty());
    }

    #[test]
    fn a_legacy_database_gets_its_missing_columns_and_keeps_its_rows() {
        let connection = memory();
        connection
            .execute_batch(
                "CREATE TABLE calls (id INTEGER PRIMARY KEY, timestamp TEXT NOT NULL, model TEXT, endpoint TEXT, \
                 elapsed_ms REAL NOT NULL, success INTEGER NOT NULL, error_type TEXT, status_code INTEGER, finish_reason TEXT);\n\
                 INSERT INTO calls(timestamp, model, elapsed_ms, success) VALUES ('t', 'm', 1.5, 1);",
            )
            .unwrap();
        assert_eq!(user_version(&connection).unwrap(), 0);
        assert_eq!(migrate(&connection, &MEMORY).unwrap(), 1);
        let (request_type, cached): (String, Option<i64>) = connection
            .query_row("SELECT request_type, cached_tokens FROM calls", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        assert_eq!((request_type.as_str(), cached), ("chat", None));
        assert!(user_tables(&connection).unwrap().contains(&"turns".to_string()));
    }

    #[test]
    fn a_legacy_column_that_cannot_be_added_is_an_error() {
        let connection = memory();
        // `turns.initiative` es NOT NULL sin valor por defecto: no se puede añadir a una tabla existente.
        connection.execute_batch("CREATE TABLE turns (id INTEGER PRIMARY KEY, timestamp TEXT NOT NULL)").unwrap();
        let error = migrate(&connection, &MEMORY).unwrap_err().to_string();
        assert!(error.contains("turns.") && error.contains("valor por defecto"), "{error}");
    }

    #[test]
    fn every_migration_file_on_disk_is_embedded() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../pilot/src/specnative_pilot/resources/sql");
        for schema in [MEMORY, INDEX] {
            let mut on_disk: Vec<String> = std::fs::read_dir(root.join(schema.name))
                .unwrap()
                .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            on_disk.sort();
            let embedded: Vec<String> = schema.files.iter().map(|(name, _)| name.to_string()).collect();
            assert_eq!(on_disk, embedded, "añade la migración nueva a database.rs ({})", schema.name);
        }
    }

    /// El bloque del contrato entre las marcas `schema:<base>:begin/end`.
    fn published(base: &str) -> String {
        let doc = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../docs/sqlite-contract.md"),
        )
        .unwrap();
        let begin = doc.find(&format!("<!-- schema:{base}:begin -->")).unwrap();
        let end = doc.find(&format!("<!-- schema:{base}:end -->")).unwrap();
        let block = &doc[begin..end];
        let start = block.find("```text\n").unwrap() + "```text\n".len();
        let stop = block.rfind("```").unwrap();
        block[start..stop].trim_end().to_string()
    }

    #[test]
    fn the_schema_matches_what_the_contract_publishes() {
        assert_eq!(describe_schema(&MEMORY).unwrap(), published("memory"));
        assert_eq!(describe_schema(&INDEX).unwrap(), published("index"));
    }
}
