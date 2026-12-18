//! Sesión ASN contra un MCP falso en memoria y un modelo simulado: turnos, aprobación por token,
//! escritura sólo tras aprobar y propuestas que sobreviven a un fallo de escritura.

#![allow(clippy::unwrap_used, clippy::expect_used)] // en pruebas, un fallo es el mensaje

mod support;

use std::sync::Arc;

use asn::agent::Memory;
use asn::domain::Document;
use asn::mcp::SpecNativeMcp;
use asn::model::{BuiltModel, ModelProfile};
use asn::session::{Action, AgentSession, SessionError, Status};
use rig_core::test_utils::{MockCompletionModel, MockTurn};
use serde_json::{Value, json};
use support::*;

struct Fixture {
    session: AgentSession<FakeConnector>,
    connector: FakeConnector,
    history: Arc<RecordingHistory>,
    model: MockCompletionModel,
    _repo: tempfile::TempDir,
}

impl Fixture {
    fn calls(&self) -> Vec<(String, Value)> {
        self.connector.calls.lock().unwrap().clone()
    }

    fn writes(&self) -> Vec<String> {
        self.calls()
            .into_iter()
            .map(|(n, _)| n)
            .filter(|n| n.starts_with("write_") || n == "apply_spec_template")
            .collect()
    }
}

async fn fixture(turns: Vec<MockTurn>, model_name: &str, with_spec: bool) -> Fixture {
    let repo = repo_with_initiatives(if with_spec { &["demo"] } else { &[] });
    let config = config_for(repo.path());
    let connector = FakeConnector::default();
    let mcp = Arc::new(SpecNativeMcp::connect(connector.clone()).await.unwrap());
    let (built, model) = built_model(turns, model_name);
    let history = Arc::new(RecordingHistory {
        memories: vec![Memory { initiative: "otra".into(), user: "antes".into(), assistant: "recuerdo-previo".into() }],
        ..RecordingHistory::default()
    });
    let session = AgentSession::from_mcp(config, "demo", mcp, built, history.clone(), Some("sesion-1".into()), true)
        .await
        .unwrap();
    Fixture { session, connector, history, model, _repo: repo }
}

#[tokio::test]
async fn a_question_turn_records_history_and_recalls_memories() {
    let f = fixture(vec![MockTurn::text("¿Quién usará esto?")], "gpt-x", false).await;
    let response = f.session.message("Quiero un portal").await.unwrap();

    assert_eq!(response.status, Status::Question);
    assert_eq!(response.text, "¿Quién usará esto?");
    assert_eq!(response.proposals, Some(vec![]));
    assert_eq!(response.session_id, "sesion-1");
    assert_eq!(
        f.history.turns.lock().unwrap().clone(),
        [("Quiero un portal".to_owned(), "¿Quién usará esto?".to_owned())]
    );
    let sent = format!("{:?}", f.model.requests()[0].chat_history);
    assert!(sent.contains("recuerdo-previo") && sent.contains("CONTEXTO"), "{sent}");
    assert!(f.writes().is_empty());
}

#[tokio::test]
async fn nothing_is_written_until_the_matching_token_approves() {
    let f = fixture(two_proposals(), "gpt-x", false).await;
    let response = f.session.message("define todo").await.unwrap();

    assert_eq!(response.status, Status::ApprovalRequired);
    assert_eq!(response.action, Some(Action::Proposals));
    let token = response.approval_token.clone().unwrap();
    assert_eq!(token.len(), 64);
    let proposals = response.proposals.unwrap();
    assert_eq!(proposals.iter().map(|p| p.document).collect::<Vec<_>>(), [Document::Spec, Document::Tasks]);
    assert!(f.writes().is_empty(), "proponer no debe escribir");

    // Con una propuesta pendiente no se aceptan más mensajes ni tokens ajenos.
    assert!(matches!(f.session.message("otra cosa").await, Err(SessionError::Session(m)) if m.contains("pendiente")));
    assert!(matches!(f.session.approve("token-falso").await, Err(SessionError::Session(m)) if m.contains("inválido")));
    assert!(matches!(f.session.reject("token-falso"), Err(SessionError::Session(_))));
    assert!(f.writes().is_empty());
    assert_eq!(f.session.status().unwrap().approval_token.as_deref(), Some(token.as_str()));

    let applied = f.session.approve(&token).await.unwrap();
    assert_eq!(applied.status, Status::Applied);
    assert_eq!(applied.validation.as_deref(), Some("Validation passed"));
    assert_eq!(applied.health_check.as_deref(), Some("Health OK"));
    assert_eq!(applied.approval_backend.as_deref(), Some("MCP del proyecto"));
    let calls = f.calls();
    let write_spec = calls.iter().find(|(n, _)| n == "write_spec").unwrap();
    assert_eq!(write_spec.1, json!({"initiative": "demo", "content": "# SPEC nuevo"}));
    let order: Vec<_> = calls
        .iter()
        .map(|(n, _)| n.as_str())
        .filter(|n| n.starts_with("write_") || ["validate", "health_check"].contains(n))
        .collect();
    assert_eq!(order, ["write_spec", "write_tasks", "validate", "health_check"]);

    // El token no se puede reutilizar y la sesión vuelve a aceptar mensajes.
    assert!(f.session.approve(&token).await.is_err());
    assert_eq!(f.session.status().unwrap().status, Status::Ready);
}

#[tokio::test]
async fn rejecting_discards_the_proposal_without_writing() {
    let f = fixture(two_proposals(), "gpt-x", false).await;
    let token = f.session.message("define todo").await.unwrap().approval_token.unwrap();
    let rejected = f.session.reject(&token).unwrap();
    assert_eq!(rejected.status, Status::Rejected);
    assert!(f.writes().is_empty());
    assert!(f.session.approve(&token).await.is_err());
}

#[tokio::test]
async fn a_failed_write_keeps_the_proposal_pending_for_a_retry() {
    let f = fixture(two_proposals(), "gpt-x", false).await;
    *f.connector.fail_write_spec_once.lock().unwrap() = true;
    let token = f.session.message("define todo").await.unwrap().approval_token.unwrap();

    let error = f.session.approve(&token).await.unwrap_err();
    assert!(error.to_string().contains("disco lleno"), "{error}");
    assert_eq!(f.session.status().unwrap().approval_token.as_deref(), Some(token.as_str()));

    assert_eq!(f.session.approve(&token).await.unwrap().status, Status::Applied);
}

#[tokio::test]
async fn template_commands_list_validate_and_require_approval() {
    let f = fixture(vec![], "gpt-x", false).await;

    let list = f.session.message("/template").await.unwrap();
    assert_eq!((list.status, list.text.as_str()), (Status::TemplateList, TEMPLATES));
    let invalid = f.session.message("/template no-existe").await.unwrap();
    assert_eq!(invalid.status, Status::TemplateInvalid);
    assert!(invalid.text.starts_with("Plantilla inexistente: no-existe"));
    assert!(f.writes().is_empty());
    assert!(f.model.requests().is_empty(), "/template no pasa por el modelo");

    let pending = f.session.message("/template bug-fix").await.unwrap();
    assert_eq!((pending.status, pending.action), (Status::ApprovalRequired, Some(Action::Template)));
    assert_eq!(pending.template.as_deref(), Some("bug-fix"));
    assert!(f.writes().is_empty());

    let applied = f.session.approve(&pending.approval_token.unwrap()).await.unwrap();
    assert_eq!(applied.status, Status::Applied);
    let call = f.calls().into_iter().find(|(n, _)| n == "apply_spec_template").unwrap();
    assert_eq!(call.1, json!({"template_name": "bug-fix", "initiative": "demo"}));
}

#[tokio::test]
async fn a_rejected_template_or_one_only_mentioned_in_conversation_changes_nothing() {
    let f = fixture(vec![MockTurn::text("¿Qué fallo quieres corregir?")], "gpt-x", false).await;

    let pending = f.session.message("/template bug-fix").await.unwrap();
    let rejected = f.session.reject(&pending.approval_token.unwrap()).unwrap();
    assert_eq!(rejected.status, Status::Rejected);

    // Nombrar una plantilla sin el comando es conversación normal: va al modelo y no propone nada.
    let talk = f.session.message("Usa la plantilla bug-fix para esto").await.unwrap();
    assert_eq!(talk.status, Status::Question);
    assert_eq!(f.model.requests().len(), 1);
    assert!(f.writes().is_empty(), "ni el rechazo ni la mención aplican la plantilla");
}

#[tokio::test]
async fn the_context_depends_on_the_spec_and_the_model_family() {
    let existing = fixture(vec![MockTurn::text("ok")], "gpt-x", true).await;
    let snapshot = existing.calls().into_iter().find(|(n, _)| n == "context_snapshot").unwrap();
    assert_eq!(
        snapshot.1,
        json!({"initiative": "demo", "full": true}),
        "con SPEC el modelo debe ver el documento completo"
    );

    let fresh = fixture(vec![MockTurn::text("ok")], "gpt-x", false).await;
    let snapshot = fresh.calls().into_iter().find(|(n, _)| n == "context_snapshot").unwrap();
    assert_eq!(snapshot.1, json!({"initiative": ""}));

    let oss = fixture(vec![MockTurn::text("ok")], "openai/gpt-oss-120b", true).await;
    let names: Vec<_> = oss.calls().into_iter().map(|(n, _)| n).collect();
    assert_eq!(names, ["status", "read_spec"]);
    oss.session.message("hola").await.unwrap();
    assert!(format!("{:?}", oss.model.requests()[0].chat_history).contains("SPEC VIGENTE"));
}

#[tokio::test]
async fn closed_sessions_and_empty_messages_are_refused() {
    let f = fixture(vec![MockTurn::text("ok")], "gpt-x", false).await;
    assert!(matches!(f.session.message("   ").await, Err(SessionError::Session(m)) if m.contains("vacío")));
    f.session.close().await;
    assert!(matches!(f.session.message("hola").await, Err(SessionError::Session(m)) if m.contains("cerrada")));
    assert!(f.session.status().is_err());
}

#[tokio::test]
async fn initiatives_with_path_separators_are_rejected() {
    let repo = repo_with_initiatives(&[]);
    let config = config_for(repo.path());
    for bad in ["", "  ", "../x", "a/b", ".."] {
        let mcp = Arc::new(SpecNativeMcp::connect(FakeConnector::default()).await.unwrap());
        let model = MockCompletionModel::text("x");
        let built =
            BuiltModel { model: model.into(), profile: ModelProfile::new("m".into(), None, None, None), eval: None };
        let result =
            AgentSession::from_mcp(config.clone(), bad, mcp, built, Arc::new(asn::history::NullHistory), None, true)
                .await;
        assert!(matches!(result, Err(SessionError::Session(_))), "{bad:?}");
    }
}

fn write_spec_args(f: &Fixture) -> Vec<Value> {
    f.calls().into_iter().filter(|(name, _)| name == "write_spec").map(|(_, args)| args).collect()
}

#[tokio::test]
async fn a_section_proposal_writes_the_current_document_with_only_that_section_changed() {
    let f = fixture(
        vec![propose_section("c1", "spec", "Riesgos", "- tres\n- cuatro"), MockTurn::text("Revisa.")],
        "gpt-x",
        true,
    )
    .await;
    std::fs::write(f._repo.path().join("spec-native/specs/demo/SPEC.md"), SECTIONED_SPEC).unwrap();

    let proposed = f.session.message("añade un riesgo").await.unwrap();
    let proposal = &proposed.proposals.as_ref().unwrap()[0];
    assert_eq!((proposal.section.as_str(), proposal.change.as_deref()), ("Riesgos", Some("- tres\n- cuatro")));
    assert!(proposal.removed_sections.is_empty());

    f.session.approve(proposed.approval_token.as_deref().unwrap()).await.unwrap();
    let written = write_spec_args(&f)[0]["content"].as_str().unwrap().to_owned();
    assert_eq!(written, SECTIONED_SPEC.replace("- tres\n", "- tres\n- cuatro\n"));
}

#[tokio::test]
async fn removing_sections_is_not_applied_without_an_explicit_confirmation() {
    let shorter = "# SPEC.md\n\n## Resumen\n\nTexto.\n";
    let f = fixture(vec![propose("c1", "spec", shorter), MockTurn::text("Revisa.")], "gpt-x", true).await;
    std::fs::write(f._repo.path().join("spec-native/specs/demo/SPEC.md"), SECTIONED_SPEC).unwrap();

    let proposed = f.session.message("resume el SPEC").await.unwrap();
    assert_eq!(proposed.proposals.as_ref().unwrap()[0].removed_sections, ["Alcance", "Riesgos", "Validación"]);
    let token = proposed.approval_token.unwrap();

    let refused = f.session.approve(&token).await.unwrap_err();
    let text = refused.to_string();
    assert!(matches!(refused, SessionError::Session(_)), "{refused:?}");
    assert!(
        text.contains("SPEC.md: «Alcance», «Riesgos», «Validación»") && text.contains("confirm_deletions"),
        "{text}"
    );
    assert!(f.writes().is_empty(), "sin confirmar no se escribe nada");
    assert_eq!(f.session.status().unwrap().approval_token.as_deref(), Some(token.as_str()), "sigue pendiente");

    f.session.approve_with(&token, true).await.unwrap();
    assert_eq!(write_spec_args(&f)[0]["content"], shorter);
}

#[tokio::test]
async fn an_ambiguous_section_goes_back_to_the_model_as_a_tool_error_and_proposes_nothing() {
    let f = fixture(
        vec![propose_section("c1", "spec", "Notas", "nuevo"), MockTurn::text("¿Cuál de las dos secciones Notas?")],
        "gpt-x",
        true,
    )
    .await;
    std::fs::write(f._repo.path().join("spec-native/specs/demo/SPEC.md"), "## Notas\n\na\n\n## Notas\n\nb\n").unwrap();
    let answer = f.session.message("cambia las notas").await.unwrap();
    assert_eq!(answer.status, Status::Question, "{answer:?}");
    assert!(answer.proposals.unwrap().is_empty());
    let second = format!("{:?}", f.model.requests()[1].chat_history);
    assert!(second.contains("título exacto"), "el modelo recibe el error: {second}");
}
