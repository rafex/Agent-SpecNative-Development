//! Primitivas compartidas por las bases SQLite que guardan embeddings con sqlite-vec (DEC-0004).
//! Port de `vectors.py`: cómo se identifica un perfil de embeddings, cómo se nombra su tabla,
//! cómo se serializa un vector y cómo se escribe una consulta de vecinos. Lo que cada base hace
//! con ellas (la reindexación de la memoria) se queda con esa base.

use rusqlite::Connection;
use sha2::{Digest, Sha256};

/// Identifica un perfil de embeddings: otra URL u otro modelo producen vectores incompatibles.
pub fn profile_fingerprint(model: &str, base_url: Option<&str>) -> String {
    let raw = format!("{}\0{model}", base_url.unwrap_or_default());
    let digest = Sha256::digest(raw.as_bytes());
    let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    hex[..20].to_string()
}

/// Nombre de la tabla `vec0` de un perfil.
pub fn table_name(prefix: &str, fingerprint: &str) -> String {
    let hex: String = fingerprint.chars().filter(|c| matches!(c, 'a'..='f' | '0'..='9')).collect();
    format!("{prefix}{hex}")
}

/// Valores `f32` en orden little-endian, como los espera sqlite-vec y como los escribe el piloto.
pub fn serialize(vector: &[f32]) -> Vec<u8> {
    vector.iter().flat_map(|value| value.to_le_bytes()).collect()
}

pub fn table_exists(connection: &Connection, table: &str) -> rusqlite::Result<bool> {
    connection
        .query_row("SELECT 1 FROM sqlite_master WHERE type='table' AND name=?", [table], |_| Ok(()))
        .map(|()| true)
        .or_else(|error| match error {
            rusqlite::Error::QueryReturnedNoRows => Ok(false),
            other => Err(other),
        })
}

/// Crea una tabla `vec0` de `dimension` floats; `auxiliary` añade columnas como `+initiative TEXT`.
/// El nombre sale de [`table_name`] (sólo hexadecimal) y no de la entrada del usuario.
pub fn create_table(connection: &Connection, table: &str, dimension: usize, auxiliary: &str) -> rusqlite::Result<()> {
    let extra = if auxiliary.is_empty() { String::new() } else { format!(", {auxiliary}") };
    connection.execute_batch(&format!("CREATE VIRTUAL TABLE {table} USING vec0(embedding float[{dimension}]{extra})"))
}

/// Hasta `k` pares `(rowid, distancia)`, del más cercano al más lejano.
pub fn nearest(connection: &Connection, table: &str, vector: &[f32], k: usize) -> rusqlite::Result<Vec<(i64, f64)>> {
    let mut statement = connection
        .prepare(&format!("SELECT rowid, distance FROM {table} WHERE embedding MATCH ? AND k = ? ORDER BY distance"))?;
    statement
        .query_map(rusqlite::params![serialize(vector), k as i64], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_and_table_name_follow_the_pilot() {
        // Valores calculados con specnative_pilot.vectors.profile_fingerprint.
        assert_eq!(profile_fingerprint("text-embedding-x", Some("https://e.example/v1")), "0ece988842b19b76a254");
        assert_eq!(profile_fingerprint("m", None), "8c941a526a0adc761666");
        assert_ne!(
            profile_fingerprint("m", Some("https://a/v1")),
            profile_fingerprint("m", Some("https://b/v1"))
        );
        assert_eq!(profile_fingerprint("m", None), profile_fingerprint("m", Some("")));
        assert_eq!(table_name("memory_vectors_", "ab12-XY"), "memory_vectors_ab12");
    }

    #[test]
    fn vectors_are_little_endian_f32() {
        assert_eq!(serialize(&[1.0, 0.0]), vec![0, 0, 0x80, 0x3f, 0, 0, 0, 0]);
    }

    #[test]
    fn sqlite_vec_finds_the_nearest_vectors_with_an_auxiliary_column() {
        crate::sqlite_ext::register_vec();
        let connection = Connection::open_in_memory().unwrap();
        assert!(!table_exists(&connection, "v").unwrap());
        create_table(&connection, "v", 3, "+initiative TEXT").unwrap();
        assert!(table_exists(&connection, "v").unwrap());
        for (id, vector, initiative) in [(1, [1.0f32, 0.0, 0.0], "a"), (2, [0.0, 1.0, 0.0], "b"), (3, [0.9, 0.1, 0.0], "a")] {
            connection
                .execute(
                    "INSERT INTO v(rowid, embedding, initiative) VALUES (?, ?, ?)",
                    rusqlite::params![id, serialize(&vector), initiative],
                )
                .unwrap();
        }
        let hits = nearest(&connection, "v", &[1.0, 0.0, 0.0], 2).unwrap();
        assert_eq!(hits.iter().map(|(id, _)| *id).collect::<Vec<_>>(), vec![1, 3]);
        assert!(hits[0].1 <= hits[1].1);
    }
}
