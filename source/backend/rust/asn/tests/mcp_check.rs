//! `--test-mcp`: el ciclo modelo → status → modelo contra un MCP falso y un modelo simulado.

#![allow(clippy::unwrap_used, clippy::expect_used)] // en pruebas, un fallo es el mensaje

mod support;

use asn::mcp::SpecNativeMcp;
use asn::mcp_check::check_agent_mcp;
use rig_core::test_utils::MockTurn;
use serde_json::json;
use support::*;

fn call_status() -> MockTurn {
    MockTurn::tool_call("s1", "status", json!({}))
}

#[tokio::test]
async fn a_model_that_calls_status_and_then_answers_the_marker_passes() {
    let mcp = SpecNativeMcp::connect(FakeConnector::default()).await.unwrap();
    let (model, mock) = built_model(vec![call_status(), MockTurn::text("ASN_MCP_OK")], "gpt-x");

    let result = check_agent_mcp(&mcp, model).await.unwrap();

    assert_eq!(result.model, "gpt-x");
    assert_eq!(result.request_count, 2);
    assert_eq!(mock.request_count(), 2);
}

#[tokio::test]
async fn answering_without_calling_status_fails_at_the_mcp_stage() {
    let mcp = SpecNativeMcp::connect(FakeConnector::default()).await.unwrap();
    let (model, _) = built_model(vec![MockTurn::text("ASN_MCP_OK")], "gpt-x");
    let error = check_agent_mcp(&mcp, model).await.unwrap_err();
    assert_eq!(error.stage, "ejecución de MCP");
    assert_eq!(error.request_count, 1);
}

#[tokio::test]
async fn a_wrong_final_answer_fails_after_the_mcp_call() {
    let mcp = SpecNativeMcp::connect(FakeConnector::default()).await.unwrap();
    let (model, _) = built_model(vec![call_status(), MockTurn::text("El estado es ok")], "gpt-x");
    let error = check_agent_mcp(&mcp, model).await.unwrap_err();
    assert_eq!(error.stage, "continuación tras MCP");
    assert!(error.to_string().contains("no completó la respuesta de control"));
    assert!(error.to_string().contains("Respuesta recibida: «El estado es ok»"), "{error}");
}

#[tokio::test]
async fn the_received_answer_is_shown_on_one_line_truncated_and_without_credentials() {
    let mcp = SpecNativeMcp::connect(FakeConnector::default()).await.unwrap();
    let long = format!("Usé la clave gsk_ABCDEFGHIJKLMNOPQRSTUV\ny luego {}", "x".repeat(400));
    let (model, _) = built_model(vec![call_status(), MockTurn::text(&long)], "gpt-x");
    let message = check_agent_mcp(&mcp, model).await.unwrap_err().to_string();
    assert!(!message.contains("gsk_ABCDEFGH"), "{message}");
    assert!(message.contains("[CREDENCIAL OCULTA] y luego xxx"), "{message}");
    assert!(message.contains("…» (") && message.contains(" caracteres)"), "{message}");
    assert!(!message.contains('\n'), "{message}");

    let mcp = SpecNativeMcp::connect(FakeConnector::default()).await.unwrap();
    let (model, _) = built_model(vec![MockTurn::text("No necesito herramientas")], "gpt-x");
    let message = check_agent_mcp(&mcp, model).await.unwrap_err().to_string();
    assert!(message.contains("Respuesta recibida: «No necesito herramientas»"), "{message}");
}

#[tokio::test]
async fn a_provider_failure_is_reported_as_a_tool_calling_problem() {
    let mcp = SpecNativeMcp::connect(FakeConnector::default()).await.unwrap();
    let (model, _) = built_model(vec![MockTurn::error("HTTP 400 sin herramientas")], "gpt-x");
    let error = check_agent_mcp(&mcp, model).await.unwrap_err();
    assert_eq!(error.stage, "tool calling del modelo");
}
