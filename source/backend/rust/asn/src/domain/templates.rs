use std::collections::BTreeSet;

use regex::Regex;

const DECISION_MARKER: &str = "── Decision snippets";

/// Nombres de las plantillas de spec del catálogo del MCP; ignora los snippets de decisión.
pub fn spec_template_names(text: &str) -> BTreeSet<String> {
    let section = text.split(DECISION_MARKER).next().unwrap_or(text);
    let Ok(pattern) = Regex::new(r"(?m)^\s{5,}([a-z0-9][a-z0-9-]*)\s{2,}") else {
        return BTreeSet::new();
    };
    pattern
        .captures_iter(section)
        .filter_map(|c| c.get(1).map(|m| m.as_str().to_string()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_catalog_only_returns_spec_templates() {
        let text = "── Spec templates ─────────\n     feature-rest-endpoint          Nueva ruta\n       tags: rest\n── Decision snippets ─────────\n     jwt-authentication             JWT\n";
        let names = spec_template_names(text);
        assert_eq!(names.len(), 1);
        assert!(names.contains("feature-rest-endpoint"));
    }
}
