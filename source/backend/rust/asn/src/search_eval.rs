//! Evaluación de la búsqueda del índice del proyecto (TASK-BUSQUEDA-SEMANT-0003).
//!
//! Un conjunto de consultas, cada una con los fragmentos que deberían salir, y el porcentaje de
//! aciertos en el primer resultado y entre los cinco primeros. Sirve de línea base: la búsqueda
//! por vectores sólo merece la pena si mejora estas cifras (DEC-0004).

use serde::Deserialize;

use crate::project_search::Hit;

/// Resultados que cuentan para el acierto «entre los primeros».
pub const TOP_K: usize = 5;

#[derive(Debug, Clone, Deserialize)]
pub struct EvalSet {
    #[serde(default)]
    pub description: String,
    pub queries: Vec<EvalQuery>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct EvalQuery {
    pub query: String,
    /// Cualquiera de estos fragmentos es una respuesta correcta.
    pub expected: Vec<Expected>,
}

/// Un fragmento válido: su documento y, si se indica, el comienzo de su ruta de títulos.
#[derive(Debug, Clone, Deserialize)]
pub struct Expected {
    pub path: String,
    #[serde(default)]
    pub heading: Option<String>,
}

impl Expected {
    pub fn matches(&self, hit: &Hit) -> bool {
        hit.path == self.path && self.heading.as_deref().is_none_or(|prefix| hit.heading.starts_with(prefix))
    }
}

/// Posición (desde 1) del primer acierto de una consulta, o `None` si no aparece.
#[derive(Debug, Clone, PartialEq)]
pub struct QueryOutcome {
    pub query: String,
    pub rank: Option<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EvalReport {
    pub outcomes: Vec<QueryOutcome>,
}

impl EvalReport {
    pub fn total(&self) -> usize {
        self.outcomes.len()
    }

    pub fn hits_at(&self, k: usize) -> usize {
        self.outcomes.iter().filter(|o| o.rank.is_some_and(|rank| rank <= k)).count()
    }

    /// Media del inverso de la posición (0 si no aparece): premia acertar arriba.
    pub fn mean_reciprocal_rank(&self) -> f64 {
        if self.outcomes.is_empty() {
            return 0.0;
        }
        let sum: f64 = self.outcomes.iter().filter_map(|o| o.rank).map(|rank| 1.0 / rank as f64).sum();
        sum / self.outcomes.len() as f64
    }

    fn percent(&self, hits: usize) -> f64 {
        if self.outcomes.is_empty() { 0.0 } else { 100.0 * hits as f64 / self.outcomes.len() as f64 }
    }

    /// Resumen para la terminal: cifras y las consultas que no acertaron en el primer puesto.
    pub fn render(&self) -> String {
        let (top1, topk) = (self.hits_at(1), self.hits_at(TOP_K));
        let mut lines = vec![
            format!("Consultas: {}", self.total()),
            format!("Acierto en el primer resultado: {top1}/{} ({:.0} %)", self.total(), self.percent(top1)),
            format!("Acierto entre los {TOP_K} primeros: {topk}/{} ({:.0} %)", self.total(), self.percent(topk)),
            format!("MRR@{TOP_K}: {:.3}", self.mean_reciprocal_rank()),
        ];
        let misses: Vec<&QueryOutcome> = self.outcomes.iter().filter(|o| o.rank != Some(1)).collect();
        if !misses.is_empty() {
            lines.push("Sin acierto en el primer resultado:".into());
            for outcome in misses {
                let rank =
                    outcome.rank.map_or_else(|| format!("fuera de los {TOP_K}"), |rank| format!("puesto {rank}"));
                lines.push(format!("  - [{rank}] {}", outcome.query));
            }
        }
        lines.join("\n")
    }
}

/// Ejecuta cada consulta con `search` (los [`TOP_K`] primeros) y anota dónde aparece la respuesta.
pub fn evaluate<E>(set: &EvalSet, mut search: impl FnMut(&str, usize) -> Result<Vec<Hit>, E>) -> Result<EvalReport, E> {
    let mut outcomes = Vec::with_capacity(set.queries.len());
    for query in &set.queries {
        let hits = search(&query.query, TOP_K)?;
        let rank = hits.iter().position(|hit| query.expected.iter().any(|e| e.matches(hit))).map(|i| i + 1);
        outcomes.push(QueryOutcome { query: query.query.clone(), rank });
    }
    Ok(EvalReport { outcomes })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(path: &str, heading: &str) -> Hit {
        Hit {
            path: path.into(),
            heading: heading.into(),
            snippet: String::new(),
            score: 0.0,
            kind: "tasks".into(),
            doc_id: None,
        }
    }

    fn set() -> EvalSet {
        serde_json::from_str(
            r#"{"queries": [
                {"query": "primera", "expected": [{"path": "a.md", "heading": "A > Uno"}]},
                {"query": "tercera", "expected": [{"path": "b.md"}]},
                {"query": "ninguna", "expected": [{"path": "c.md"}]},
                {"query": "otra válida", "expected": [{"path": "x.md"}, {"path": "a.md", "heading": "A > Dos"}]}
            ]}"#,
        )
        .unwrap()
    }

    #[test]
    fn the_rank_is_the_first_hit_that_matches_any_expected_fragment() {
        let report = evaluate(&set(), |query, k| {
            assert_eq!(k, TOP_K);
            Ok::<_, ()>(match query {
                "primera" => vec![hit("a.md", "A > Uno > detalle"), hit("b.md", "B")],
                "tercera" => vec![hit("a.md", "A > Uno"), hit("a.md", "A > Dos"), hit("b.md", "B")],
                "otra válida" => vec![hit("a.md", "A > Dos")],
                _ => vec![hit("a.md", "A > Uno")],
            })
        })
        .unwrap();
        let ranks: Vec<_> = report.outcomes.iter().map(|o| o.rank).collect();
        assert_eq!(ranks, [Some(1), Some(3), None, Some(1)]);
        assert_eq!((report.hits_at(1), report.hits_at(TOP_K)), (2, 3));
        assert!((report.mean_reciprocal_rank() - (1.0 + 1.0 / 3.0 + 1.0) / 4.0).abs() < 1e-9);
    }

    #[test]
    fn the_heading_is_a_prefix_and_the_path_must_be_exact() {
        let expected = Expected { path: "a.md".into(), heading: Some("A > Uno".into()) };
        assert!(expected.matches(&hit("a.md", "A > Uno > sub")));
        assert!(!expected.matches(&hit("a.md", "A > Dos")));
        assert!(!expected.matches(&hit("aa.md", "A > Uno")));
    }

    #[test]
    fn the_summary_lists_the_queries_that_missed_the_first_place() {
        let report = EvalReport {
            outcomes: vec![
                QueryOutcome { query: "bien".into(), rank: Some(1) },
                QueryOutcome { query: "cerca".into(), rank: Some(2) },
                QueryOutcome { query: "nada".into(), rank: None },
            ],
        };
        let text = report.render();
        assert!(text.contains("Acierto en el primer resultado: 1/3 (33 %)"), "{text}");
        assert!(text.contains("Acierto entre los 5 primeros: 2/3 (67 %)"), "{text}");
        assert!(text.contains("[puesto 2] cerca") && text.contains("[fuera de los 5] nada"), "{text}");
        assert!(!text.contains("] bien"), "{text}");
    }

    #[test]
    fn a_search_error_stops_the_evaluation() {
        assert_eq!(evaluate(&set(), |_, _| Err::<Vec<Hit>, _>("sin índice")), Err("sin índice"));
    }
}
