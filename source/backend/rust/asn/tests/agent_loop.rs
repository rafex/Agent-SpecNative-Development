//! Ciclo del agente de Rig con un modelo simulado: el modelo llama a `propose_change`,
//! la herramienta registra la propuesta y el modelo cierra con texto. Sin red ni archivos.

#![allow(clippy::unwrap_used, clippy::expect_used)] // en pruebas, un fallo es el mensaje

use asn::agent::{ProposalCollector, ProposeChangeTool};
use asn::domain::Document;
use rig_agent::AgentBuilder;
use rig_core::test_utils::{MockCompletionModel, MockTurn};
use serde_json::json;

#[tokio::test]
async fn agent_collects_a_proposal_through_the_rig_tool_loop() {
    let model = MockCompletionModel::from_turns([
        MockTurn::tool_call(
            "call-1",
            "propose_change",
            json!({
                "document": "spec",
                "section": "complete",
                "content": "# SPEC.md",
                "rationale": "primera versión",
                "files": ["spec-native/specs/demo/SPEC.md"]
            }),
        ),
        MockTurn::text("Propuesta lista para revisar."),
    ]);
    let collector = ProposalCollector::default();
    let agent = AgentBuilder::new(model)
        .preamble("Eres el agente ASN.")
        .default_max_turns(4)
        .tool(ProposeChangeTool::new("demo", collector.clone()))
        .build();

    let answer = agent.prompt("Define la iniciativa demo").await.expect("el ciclo del agente termina");

    assert_eq!(answer.to_string(), "Propuesta lista para revisar.");
    let proposals = collector.take();
    assert_eq!(proposals.len(), 1);
    assert_eq!(proposals[0].initiative, "demo");
    assert_eq!(proposals[0].document, Document::Spec);
    assert_eq!(proposals[0].files, ["spec-native/specs/demo/SPEC.md"]);
}
