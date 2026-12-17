//! Integración con el MCP real del framework contra un repositorio temporal.
//!
//! Necesita un Python con la librería `mcp` y el script `specnative_mcp.py`. Se buscan en el
//! venv del repositorio y en el checkout hermano del framework; se pueden fijar con
//! `ASN_TEST_MCP_PYTHON` y `ASN_TEST_MCP_SCRIPT`. Si faltan, las pruebas se omiten con un aviso.

#![allow(clippy::unwrap_used, clippy::expect_used)] // en pruebas, un fallo es el mensaje

use std::path::{Path, PathBuf};

use asn::mcp::{Backend, McpRuntime, ProcessConnector, READ_ONLY_TOOLS, SpecNativeMcp};
use asn::ports::McpPort;
use serde_json::json;

fn runtime() -> Option<McpRuntime> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../..");
    let python = std::env::var_os("ASN_TEST_MCP_PYTHON")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join(".specnative/.venv/bin/python"));
    let script = std::env::var_os("ASN_TEST_MCP_SCRIPT")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("../SpecNative-Development/tools/specnative_mcp.py"));
    if python.is_file() && script.is_file() {
        Some(McpRuntime { python, script })
    } else {
        eprintln!("omitida: no hay Python con `mcp` o el script del framework");
        None
    }
}

/// Repositorio mínimo que el framework reconoce (AGENTS.md y spec-native/).
fn temp_repo() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("AGENTS.md"), "# AGENTS.md\n").unwrap();
    std::fs::create_dir_all(tmp.path().join("spec-native/specs")).unwrap();
    tmp
}

#[tokio::test]
async fn lists_the_read_only_catalog_and_runs_status() {
    let Some(runtime) = runtime() else { return };
    let repo = temp_repo();
    let mcp = SpecNativeMcp::connect(ProcessConnector::new(repo.path(), Some(runtime)))
        .await
        .expect("el MCP real inicia y responde al handshake");

    let offered = mcp.tool_names();
    let readable = mcp.read_tools().len();
    assert_eq!(readable, READ_ONLY_TOOLS.len(), "el servidor real ofrece todo el catálogo de lectura");
    for tool in mcp.read_tools() {
        let name = tool.definition().name.to_string();
        assert!(READ_ONLY_TOOLS.contains(&name.as_str()), "{name} no es de lectura");
        assert!(offered.contains(&name));
    }
    assert!(!mcp.read_tools().iter().any(|t| t.definition().name.starts_with("write_")));

    let status = mcp.call("status", json!({})).await.expect("status responde");
    assert!(status.as_str().is_some_and(|text| !text.is_empty()));
    mcp.close().await;
}

#[tokio::test]
async fn an_approved_write_goes_through_the_write_enabled_server() {
    let Some(runtime) = runtime() else { return };
    let repo = temp_repo();
    let mcp = SpecNativeMcp::connect(ProcessConnector::new(repo.path(), Some(runtime))).await.unwrap();
    assert_eq!(mcp.backend_for(&["write_spec", "validate"]), Backend::WriteEnabled);

    let calls = mcp.approved(&["write_spec", "validate"]).await.expect("el servidor ofrece escritura");
    assert_eq!(calls.backend(), Backend::WriteEnabled);
    let spec = "# SPEC.md\n\n```toml\nartifact_type = \"spec\"\nid = \"SPEC-0001\"\nstate = \"draft\"\nowner = \"x\"\ncreated_at = \"2026-12-15\"\nupdated_at = \"2026-12-15\"\nreplaces = \"none\"\nrelated_tasks = []\nartifacts = []\nvalidation = [\"cargo test\"]\n```\n";
    let reply = calls.call("write_spec", json!({"initiative": "demo", "content": spec})).await.unwrap();
    eprintln!("write_spec -> {reply}");
    assert!(repo.path().join("spec-native/specs/demo/SPEC.md").is_file());
    mcp.close().await;
}
