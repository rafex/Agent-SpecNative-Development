//! Vectores del índice del proyecto en tres niveles (DEC-0005) y búsqueda por significado
//! (TASK-BUSQUEDA-SEMANT-0004).
//!
//! Tras reconstruir el índice, cada fragmento (documento, título y párrafo) se convierte en un
//! vector con el perfil de embeddings probado. Los vectores se guardan en la caché `embeddings`
//! por `text_hash` y huella del perfil, que sobrevive a las reconstrucciones: un fragmento sin
//! cambios no se vuelve a enviar al endpoint. Desde la caché se rellenan tres tablas `vec0`, una
//! por nivel, con el `parent_id` del fragmento como metadato. La búsqueda recorre los niveles:
//! los documentos más cercanos, luego los títulos de esos documentos y luego los párrafos de esos
//! títulos; o sólo los párrafos (plano); o, por omisión (TASK-BUSQUEDA-SEMANT-0005, ver
//! docs/semantic-search.md), la fusión por rangos recíprocos de los párrafos por palabras y por
//! significado.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use rusqlite::{Connection, OpenFlags, params};

use crate::embeddings::{EmbedError, Embedder};
use crate::project_index::index_path;
use crate::project_search::{Hit, IndexNotReady};
use crate::sqlite_ext;
use crate::vectors::{create_table, profile_fingerprint, serialize, table_exists, table_name};

/// Niveles del índice, en el orden en que se recorren.
pub const LEVELS: [&str; 3] = ["document", "heading", "paragraph"];
/// Documentos que pasan al segundo paso del recorrido jerárquico.
pub const DOCUMENTS_K: usize = 4;
/// Títulos que pasan al tercer paso.
pub const HEADINGS_K: usize = 8;
const SNIPPET_CHARS: usize = 240;
/// Constante de la fusión por rangos recíprocos (el valor habitual en la literatura).
pub const RRF_K: f64 = 60.0;
/// Candidatos que aporta cada lista a la fusión.
pub const HYBRID_DEPTH: usize = 50;

#[derive(Debug, thiserror::Error)]
pub enum VectorError {
    #[error("SQLite: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("el endpoint de embeddings falló ({kind}); el índice sigue disponible para buscar por palabras")]
    Embed { kind: &'static str, requests: usize },
    #[error("el endpoint devolvió vectores de dimensiones distintas ({0} y {1})")]
    Dimension(usize, usize),
    #[error("{0}")]
    NotReady(String),
}

/// Lo que hizo [`vectorize`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VectorReport {
    pub fingerprint: String,
    pub dimension: usize,
    /// Fragmentos con vector, sumando los tres niveles.
    pub vectors: usize,
    /// Peticiones al endpoint (textos que no estaban en la caché).
    pub requests: usize,
    /// Textos que salieron de la caché.
    pub cached: usize,
}

/// Cómo se recorre el índice al buscar por significado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Strategy {
    /// Documento → títulos de esos documentos → párrafos de esos títulos (DEC-0005).
    Hierarchical,
    /// Sólo los párrafos, sin restringir.
    Flat,
}

fn level_table(level: &str, fingerprint: &str) -> String {
    table_name(&format!("chunk_vectors_{level}_"), fingerprint)
}

struct Row {
    id: i64,
    level: String,
    parent_id: Option<i64>,
    heading: String,
    text: String,
    text_hash: String,
}

fn open(repo: &Path, flags: OpenFlags) -> Result<Connection, VectorError> {
    let path = index_path(repo);
    if !path.exists() {
        return Err(VectorError::NotReady("el índice no existe: ejecuta `asn index build`".into()));
    }
    sqlite_ext::register_vec();
    Ok(Connection::open_with_flags(path, flags)?)
}

/// Texto que se vectoriza para un fragmento: su título y su texto, lo mismo que cubre `text_hash`.
pub fn embedding_input(heading: &str, text: &str) -> String {
    format!("{heading}\n{text}")
}

fn decode(bytes: &[u8]) -> Vec<f32> {
    bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect()
}

/// Vectoriza el índice ya construido de `repo` con `embedder`, usando y ampliando la caché.
///
/// Si el endpoint falla, lo obtenido hasta entonces queda en la caché (el siguiente intento
/// continúa desde ahí), las tablas de vectores de ese perfil se quitan y el índice sigue
/// sirviendo para buscar por palabras.
pub fn vectorize(repo: &Path, embedder: &dyn Embedder) -> Result<VectorReport, VectorError> {
    let mut connection = open(repo, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let fingerprint = profile_fingerprint(embedder.model(), embedder.base_url());
    let rows: Vec<Row> = connection
        .prepare("SELECT id, level, parent_id, heading, text, text_hash FROM chunks ORDER BY id")?
        .query_map([], |row| {
            Ok(Row {
                id: row.get(0)?,
                level: row.get(1)?,
                parent_id: row.get(2)?,
                heading: row.get(3)?,
                text: row.get(4)?,
                text_hash: row.get(5)?,
            })
        })?
        .collect::<Result<_, _>>()?;

    let mut vectors: HashMap<String, Vec<f32>> = connection
        .prepare("SELECT text_hash, vector FROM embeddings WHERE fingerprint = ?")?
        .query_map([&fingerprint], |row| Ok((row.get::<_, String>(0)?, decode(&row.get::<_, Vec<u8>>(1)?))))?
        .collect::<Result<_, _>>()?;
    let needed: HashSet<&str> = rows.iter().map(|row| row.text_hash.as_str()).collect();
    let cached = needed.iter().filter(|hash| vectors.contains_key(**hash)).count();

    let mut requests = 0;
    let mut failure: Option<VectorError> = None;
    let mut fresh: Vec<(String, Vec<f32>)> = Vec::new();
    let mut seen = HashSet::new();
    for row in &rows {
        if vectors.contains_key(&row.text_hash) || !seen.insert(row.text_hash.as_str()) {
            continue;
        }
        requests += 1;
        match embedder.embed(&embedding_input(&row.heading, &row.text)) {
            Ok(vector) => fresh.push((row.text_hash.clone(), vector)),
            Err(error) => {
                failure = Some(VectorError::Embed { kind: embed_kind(&error), requests });
                break;
            }
        }
    }

    let dimension = vectors.values().chain(fresh.iter().map(|(_, v)| v)).map(Vec::len).next().unwrap_or(0);
    if let Some((_, odd)) = fresh.iter().find(|(_, v)| v.len() != dimension) {
        return Err(VectorError::Dimension(dimension, odd.len()));
    }
    let transaction = connection.transaction()?;
    for (hash, vector) in &fresh {
        transaction.execute(
            "INSERT OR REPLACE INTO embeddings (text_hash, fingerprint, dimension, vector) VALUES (?, ?, ?, ?)",
            params![hash, fingerprint, dimension as i64, serialize(vector)],
        )?;
    }
    vectors.extend(fresh);
    for level in LEVELS {
        transaction.execute_batch(&format!("DROP TABLE IF EXISTS {}", level_table(level, &fingerprint)))?;
    }
    if let Some(error) = failure {
        // Lo ya obtenido se guarda; sin vectores completos no se publica ninguna tabla.
        transaction.commit()?;
        return Err(error);
    }
    // La caché del perfil sólo conserva lo que usa el índice actual; otros perfiles no se tocan.
    transaction.execute(
        "DELETE FROM embeddings WHERE fingerprint = ? AND text_hash NOT IN (SELECT text_hash FROM chunks)",
        [&fingerprint],
    )?;
    let mut count = 0;
    if dimension > 0 {
        for level in LEVELS {
            create_table(&transaction, &level_table(level, &fingerprint), dimension, "parent_id integer")?;
        }
        for row in &rows {
            let Some(vector) = vectors.get(&row.text_hash) else { continue };
            transaction.execute(
                &format!(
                    "INSERT INTO {} (rowid, embedding, parent_id) VALUES (?, ?, ?)",
                    level_table(&row.level, &fingerprint)
                ),
                params![row.id, serialize(vector), row.parent_id.unwrap_or(0)],
            )?;
            count += 1;
        }
    }
    for (key, value) in [
        ("vector_fingerprint", fingerprint.clone()),
        ("vector_model", embedder.model().to_string()),
        ("vector_dimension", dimension.to_string()),
        ("vector_count", count.to_string()),
    ] {
        transaction.execute("INSERT OR REPLACE INTO meta (key, value) VALUES (?, ?)", params![key, value])?;
    }
    transaction.commit()?;
    Ok(VectorReport { fingerprint, dimension, vectors: count, requests, cached })
}

fn embed_kind(error: &EmbedError) -> &'static str {
    error.kind()
}

fn snippet(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= SNIPPET_CHARS {
        flat
    } else {
        format!("{}…", flat.chars().take(SNIPPET_CHARS).collect::<String>())
    }
}

/// KNN en la tabla de un nivel, restringido a `parents` si se indican. Los ids vienen del índice.
fn knn(
    connection: &Connection,
    table: &str,
    query: &[f32],
    k: usize,
    parents: Option<&[i64]>,
) -> rusqlite::Result<Vec<(i64, f64)>> {
    let filter = match parents {
        None => String::new(),
        Some([]) => return Ok(Vec::new()),
        Some(ids) => format!(" AND parent_id IN ({})", ids.iter().map(i64::to_string).collect::<Vec<_>>().join(", ")),
    };
    let mut statement = connection.prepare(&format!(
        "SELECT rowid, distance FROM {table} WHERE embedding MATCH ? AND k = ?{filter} ORDER BY distance"
    ))?;
    statement.query_map(params![serialize(query), k as i64], |row| Ok((row.get(0)?, row.get(1)?)))?.collect()
}

/// Fusión por rangos recíprocos: cada lista suma `1 / (RRF_K + rango)` a sus elementos. Los
/// empates conservan el orden de la primera aparición.
pub fn fuse(lists: &[&[i64]], limit: usize) -> Vec<(i64, f64)> {
    let mut scores: Vec<(i64, f64)> = Vec::new();
    for list in lists {
        for (rank, id) in list.iter().enumerate() {
            let gain = 1.0 / (RRF_K + rank as f64 + 1.0);
            match scores.iter_mut().find(|(known, _)| known == id) {
                Some((_, score)) => *score += gain,
                None => scores.push((*id, gain)),
            }
        }
    }
    scores.sort_by(|a, b| b.1.total_cmp(&a.1));
    scores.truncate(limit);
    scores
}

/// Abre el índice y comprueba que tiene los vectores de párrafo del perfil.
fn open_with_vectors(repo: &Path, fingerprint: &str) -> Result<(Connection, String), IndexNotReady> {
    let connection = open(repo, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|e| IndexNotReady(e.to_string()))?;
    let paragraphs = level_table("paragraph", fingerprint);
    if !table_exists(&connection, &paragraphs).unwrap_or(false) {
        return Err(IndexNotReady(
            "el índice no tiene vectores de este perfil: ejecuta `asn index build` con un perfil de embeddings probado"
                .into(),
        ));
    }
    Ok((connection, paragraphs))
}

/// `true` si el índice tiene los vectores de párrafo del perfil `fingerprint`.
pub fn has_vectors(repo: &Path, fingerprint: &str) -> bool {
    open_with_vectors(repo, fingerprint).is_ok()
}

fn search_failed(error: rusqlite::Error) -> IndexNotReady {
    IndexNotReady(format!("no se pudo buscar por significado: {error}"))
}

/// Búsqueda híbrida: los párrafos por palabras (FTS5) y por significado, fusionados por rangos
/// recíprocos. `score` es la puntuación de la fusión (mayor es mejor).
pub fn search_hybrid(
    repo: &Path,
    text: &str,
    query: &[f32],
    fingerprint: &str,
    limit: usize,
) -> Result<Vec<Hit>, IndexNotReady> {
    let (connection, paragraphs) = open_with_vectors(repo, fingerprint)?;
    let words = crate::project_search::search_ids(&connection, text, HYBRID_DEPTH).map_err(search_failed)?;
    let meaning: Vec<i64> = knn(&connection, &paragraphs, query, HYBRID_DEPTH, None)
        .map_err(search_failed)?
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    hits(&connection, fuse(&[&words, &meaning], limit))
}

/// Los `limit` párrafos más cercanos a `query` (un vector del mismo perfil que el índice).
pub fn search_vectors(
    repo: &Path,
    query: &[f32],
    fingerprint: &str,
    strategy: Strategy,
    limit: usize,
) -> Result<Vec<Hit>, IndexNotReady> {
    let (connection, paragraphs) = open_with_vectors(repo, fingerprint)?;
    let failed = search_failed;
    let found = match strategy {
        Strategy::Flat => knn(&connection, &paragraphs, query, limit, None).map_err(failed)?,
        Strategy::Hierarchical => {
            let documents =
                knn(&connection, &level_table("document", fingerprint), query, DOCUMENTS_K, None).map_err(failed)?;
            let ids: Vec<i64> = documents.iter().map(|(id, _)| *id).collect();
            let headings = knn(&connection, &level_table("heading", fingerprint), query, HEADINGS_K, Some(&ids))
                .map_err(failed)?;
            let ids: Vec<i64> = headings.iter().map(|(id, _)| *id).collect();
            knn(&connection, &paragraphs, query, limit, Some(&ids)).map_err(failed)?
        }
    };
    hits(&connection, found)
}

/// Resultados con su procedencia para `(id, puntuación)`, en el mismo orden.
fn hits(connection: &Connection, found: Vec<(i64, f64)>) -> Result<Vec<Hit>, IndexNotReady> {
    let failed = search_failed;
    let mut statement =
        connection.prepare("SELECT doc_path, heading, text, kind, doc_id FROM chunks WHERE id = ?").map_err(failed)?;
    found
        .into_iter()
        .map(|(id, distance)| {
            statement.query_row([id], |row| {
                Ok(Hit {
                    path: row.get(0)?,
                    heading: row.get(1)?,
                    snippet: snippet(&row.get::<_, String>(2)?),
                    score: distance,
                    kind: row.get(3)?,
                    doc_id: row.get(4)?,
                })
            })
        })
        .collect::<Result<_, _>>()
        .map_err(failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fusion_favours_what_both_lists_rank_well() {
        let words = [1, 2, 3];
        let meaning = [3, 4, 1];
        let fused = fuse(&[&words, &meaning], 10);
        let ids: Vec<i64> = fused.iter().map(|(id, _)| *id).collect();
        // 1: 1/61 + 1/63; 3: 1/63 + 1/61 (empate, gana el primero visto); luego 2 y 4 (1/62).
        assert_eq!(ids, vec![1, 3, 2, 4]);
        assert!((fused[0].1 - (1.0 / 61.0 + 1.0 / 63.0)).abs() < 1e-12);
        assert_eq!(fuse(&[&words, &meaning], 2).len(), 2);
        assert!(fuse(&[&[], &[]], 5).is_empty());
    }
}
