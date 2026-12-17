//! Controlador interactivo con terminal guionado, MCP falso y modelo simulado.

#![allow(clippy::unwrap_used, clippy::expect_used)] // en pruebas, un fallo es el mensaje

mod support;

use std::sync::Arc;

use asn::controller::{Controller, ControllerError};
use asn::failure_log::{FailureLog, read_events};
use asn::history::NullHistory;
use asn::mcp::SpecNativeMcp;
use rig_core::test_utils::MockTurn;
use support::*;

struct Harness {
    controller: Controller<ScriptedTerminal>,
    mcp: Arc<SpecNativeMcp<FakeConnector>>,
    connector: FakeConnector,
    log_dir: tempfile::TempDir,
    _repo: tempfile::TempDir,
}

impl Harness {
    async fn new(inputs: &[&str], initiatives: &[&str]) -> Self {
        let repo = repo_with_initiatives(initiatives);
        let log_dir = tempfile::tempdir().unwrap();
        let connector = FakeConnector::default();
        let mcp = Arc::new(SpecNativeMcp::connect(connector.clone()).await.unwrap());
        let failures = Arc::new(FailureLog::new(vec![log_dir.path().to_path_buf()]));
        let controller =
            Controller::new(config_for(repo.path()), ScriptedTerminal::new(inputs), failures, Arc::new(NullHistory))
                .with_api_key(Some("sk-proj-SECRETSECRET".into()));
        Self { controller, mcp, connector, log_dir, _repo: repo }
    }

    async fn run(
        &mut self,
        turns: Vec<MockTurn>,
        initiative: Option<&str>,
        preflight: bool,
    ) -> Result<i32, ControllerError> {
        let (model, _) = built_model(turns, "gpt-x");
        self.controller.run(self.mcp.clone(), || Ok(model), initiative, preflight).await
    }

    fn output(&self) -> String {
        self.controller.terminal().text()
    }

    fn writes(&self) -> Vec<String> {
        self.connector
            .calls
            .lock()
            .unwrap()
            .iter()
            .map(|(n, _)| n.clone())
            .filter(|n| n.starts_with("write_"))
            .collect()
    }

    fn failures(&self) -> Vec<serde_json::Value> {
        read_events(&self.log_dir.path().join("asn-failures.jsonl"))
    }
}

#[tokio::test]
async fn a_question_turn_prints_the_answer_and_quit_closes() {
    let mut h = Harness::new(&["Quiero un portal", "/quit"], &[]).await;
    let code = h.run(vec![MockTurn::text("¿Quién lo usará?")], Some("demo"), false).await.unwrap();
    assert_eq!(code, 0);
    let out = h.output();
    assert!(out.contains("Modelo activo: gpt-x") && out.contains("¿Quién lo usará?"), "{out}");
}

#[tokio::test]
async fn end_of_input_closes_the_session_cleanly() {
    let mut h = Harness::new(&[], &[]).await;
    assert_eq!(h.run(vec![], Some("demo"), false).await.unwrap(), 0);
}

#[tokio::test]
async fn confirming_a_proposal_writes_it_and_declining_does_not() {
    let mut yes = Harness::new(&["define todo", "s", "/quit"], &[]).await;
    yes.run(two_proposals(), Some("demo"), false).await.unwrap();
    assert_eq!(yes.writes(), ["write_spec", "write_tasks"]);
    let out = yes.output();
    assert!(out.contains("[spec/complete] porque sí") && out.contains("# SPEC nuevo"), "{out}");
    assert!(out.contains("Al aprobar, ASN usará: MCP del proyecto"), "{out}");
    assert!(out.contains("Escritura realizada mediante: MCP del proyecto"), "{out}");

    let mut no = Harness::new(&["define todo", "", "/quit"], &[]).await;
    no.run(two_proposals(), Some("demo"), false).await.unwrap();
    assert!(no.writes().is_empty());
    assert!(no.output().contains("Propuesta rechazada; no se modificó ningún archivo."));
}

#[tokio::test]
async fn a_failed_write_leaves_the_proposal_pending_until_approve_or_reject() {
    let mut h = Harness::new(&["define todo", "s", "otra cosa", "/approve", "/quit"], &[]).await;
    *h.connector.fail_write_spec_once.lock().unwrap() = true;
    h.run(two_proposals(), Some("demo"), false).await.unwrap();

    let out = h.output();
    assert!(out.contains("No se pudo aplicar la propuesta") && out.contains("disco lleno"), "{out}");
    assert!(out.contains("Hay una propuesta aprobada cuya escritura falló"), "{out}");
    assert!(out.contains("Escritura realizada mediante"), "el reintento con /approve debe escribir: {out}");
    assert!(h.failures().iter().any(|e| e["operation"] == "approval"));
}

#[tokio::test]
async fn a_failed_turn_can_be_retried_edited_or_skipped() {
    let turns = vec![MockTurn::error("HTTP 500"), MockTurn::text("respuesta tras reintento")];
    let mut retry = Harness::new(&["hola", "mensaje nuevo", "/retry", "/quit"], &[]).await;
    retry.run(turns, Some("demo"), false).await.unwrap();
    let out = retry.output();
    assert!(out.contains("Error del modelo (gpt-x)") && out.contains("/retry para repetir"), "{out}");
    assert!(out.contains("Hay un turno fallido pendiente"), "{out}");
    assert!(out.contains("respuesta tras reintento"), "{out}");

    let mut skip = Harness::new(&["hola", "/skip", "/quit"], &[]).await;
    skip.run(vec![MockTurn::error("HTTP 500")], Some("demo"), false).await.unwrap();
    assert!(skip.output().contains("Turno fallido descartado"));

    let turns = vec![MockTurn::error("HTTP 500"), MockTurn::text("ok")];
    let mut edit = Harness::new(&["hola", "/edit", "texto corregido", "/retry", "/quit"], &[]).await;
    edit.run(turns, Some("demo"), false).await.unwrap();
    assert!(edit.output().contains("Mensaje pendiente actualizado"));
}

#[tokio::test]
async fn model_failures_are_logged_without_the_credential() {
    let mut h = Harness::new(&["hola", "/quit"], &[]).await;
    h.run(vec![MockTurn::error("falló con sk-proj-SECRETSECRET en https://x.example/v1?key=Z")], Some("demo"), false)
        .await
        .unwrap();
    let events = h.failures();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["operation"], "agent_generation");
    assert_eq!(events[0]["model"], "gpt-x");
    let text = events[0].to_string();
    assert!(!text.contains("SECRETSECRET") && !text.contains("key=Z"), "{text}");
}

#[tokio::test]
async fn a_failing_preflight_stops_before_building_the_model() {
    let mut h = Harness::new(&["/quit"], &[]).await;
    *h.connector.validation.lock().unwrap() = "Validation failed: falta PRODUCT.md".into();
    let (model, _) = built_model(vec![], "gpt-x");
    let mut built = Some(model);
    let code = h.controller.run(h.mcp.clone(), || Ok(built.take().unwrap()), Some("demo"), true).await.unwrap();
    assert_eq!(code, 2);
    assert!(built.is_some(), "no debe construir el modelo");
    assert!(h.output().contains("Preflight SpecNative falló"));
    assert_eq!(h.failures()[0]["operation"], "preflight");
}

#[tokio::test]
async fn choosing_an_initiative_handles_new_existing_and_similar_names() {
    let existing = ["portal-wifi", "api-pagos"];

    let mut exact = Harness::new(&["PORTAL-WIFI"], &existing).await;
    assert_eq!(exact.controller.choose_initiative().unwrap(), "portal-wifi");

    let mut new = Harness::new(&["otra-cosa"], &existing).await;
    assert_eq!(new.controller.choose_initiative().unwrap(), "otra-cosa");

    let mut similar_declined = Harness::new(&["portal-wifii", "n"], &existing).await;
    assert_eq!(similar_declined.controller.choose_initiative().unwrap(), "portal-wifi");
    assert!(similar_declined.output().contains("con nombre parecido: portal-wifi"));

    let mut similar_accepted = Harness::new(&["portal-wifii", "s"], &existing).await;
    assert_eq!(similar_accepted.controller.choose_initiative().unwrap(), "portal-wifii");

    let mut empty = Harness::new(&["  "], &existing).await;
    assert!(matches!(empty.controller.choose_initiative(), Err(ControllerError::InitiativeRequired)));
}

#[tokio::test]
async fn existing_initiatives_are_offered_for_completion_and_help_is_markdown() {
    let mut h = Harness::new(&["api", "/help", "/quit"], &["portal-wifi", "api-pagos"]).await;
    let chosen = h.controller.choose_initiative().unwrap();
    assert_eq!(chosen, "api");
    assert_eq!(h.controller.terminal().offered[0], ["api-pagos", "portal-wifi"]);

    let mut h = Harness::new(&["/help", "/quit"], &[]).await;
    assert_eq!(h.run(vec![], Some("demo"), false).await.unwrap(), 0);
    let terminal = h.controller.terminal();
    assert_eq!(terminal.markdown, [asn::project_setup::HELP_TEXT]);
    assert!(terminal.offered.iter().all(Vec::is_empty), "la línea de conversación sólo completa comandos /");
}

#[tokio::test]
async fn the_initiative_prompt_is_used_when_none_is_given() {
    let mut h = Harness::new(&["demo", "/quit"], &[]).await;
    assert_eq!(h.run(vec![], None, false).await.unwrap(), 0);
    assert!(h.controller.terminal().prompts[0].starts_with("Iniciativa"));
}

#[tokio::test]
async fn an_abbreviated_replacement_is_flagged_before_the_confirmation() {
    let mut h = Harness::new(&["añade un riesgo", "", "/quit"], &["demo"]).await;
    let spec = h._repo.path().join("spec-native/specs/demo/SPEC.md");
    let original: String = (1..=9).map(|n| format!("## Sección {n}\n{}\n", "contenido ".repeat(60))).collect();
    std::fs::write(&spec, &original).unwrap();

    let abbreviated = "# SPEC\n\n## Resumen\ntexto\n\n... (rest of SPEC omitted for brevity) ...\n";
    h.run(vec![propose("c1", "spec", abbreviated), MockTurn::text("Revisa la propuesta.")], Some("demo"), false)
        .await
        .unwrap();

    let out = h.output();
    let (marker, shrink) = (out.find("parece abreviado").expect(&out), out.find("lo reduce de").expect(&out));
    let confirm = out.find("Al aprobar, ASN usará").expect(&out);
    assert!(marker < confirm && shrink < confirm, "los avisos deben salir antes de pedir confirmación: {out}");
    assert!(out.contains("incluye «... (rest of SPEC omitted for brevity) ...»"), "{out}");
    assert!(
        out.contains(&format!("de {} a {} bytes", original.len(), abbreviated.len()))
            && out.contains("de 9 a 1 secciones"),
        "{out}"
    );
    assert!(h.writes().is_empty(), "el aviso informa; sin confirmar no se escribe nada");
    assert_eq!(std::fs::read_to_string(&spec).unwrap(), original);
}

#[tokio::test]
async fn a_long_proposal_says_that_the_preview_is_cut() {
    let mut h = Harness::new(&["define", "", "/quit"], &[]).await;
    let long = format!("# SPEC\n{}", "línea\n".repeat(1000));
    h.run(vec![propose("c1", "spec", &long), MockTurn::text("Revisa.")], Some("demo"), false).await.unwrap();
    assert!(h.output().contains("vista previa: se muestran 3000 de "), "{}", h.output());
}

#[tokio::test]
async fn a_section_proposal_shows_only_the_change_and_keeps_the_rest_on_approval() {
    let mut h = Harness::new(&["añade un riesgo", "s", "/quit"], &["demo"]).await;
    std::fs::write(h._repo.path().join("spec-native/specs/demo/SPEC.md"), SECTIONED_SPEC).unwrap();
    h.run(
        vec![propose_section("c1", "spec", "Riesgos", "- tres\n- cuatro"), MockTurn::text("Revisa.")],
        Some("demo"),
        false,
    )
    .await
    .unwrap();
    let out = h.output();
    assert!(out.contains("Reemplaza sólo la sección «Riesgos». El resto del documento se conserva."), "{out}");
    assert!(!out.contains("## Alcance"), "la vista previa es sólo la sección: {out}");
    assert!(!out.contains("eliminar"), "no elimina nada: {out}");
    assert_eq!(h.writes(), ["write_spec"]);
}

#[tokio::test]
async fn deleting_sections_needs_the_word_and_a_plain_yes_is_not_enough() {
    let shorter = "# SPEC.md\n\n## Resumen\n\nTexto.\n";
    for (answer, written) in [("s", false), ("eliminar", true)] {
        let mut h = Harness::new(&["resume el SPEC", "s", answer, "/quit"], &["demo"]).await;
        std::fs::write(h._repo.path().join("spec-native/specs/demo/SPEC.md"), SECTIONED_SPEC).unwrap();
        h.run(vec![propose("c1", "spec", shorter), MockTurn::text("Revisa.")], Some("demo"), false).await.unwrap();
        let out = h.output();
        assert!(
            out.contains("eliminaría secciones del documento actual (SPEC.md: «Alcance», «Riesgos», «Validación»)"),
            "{out}"
        );
        assert_eq!(h.writes().len(), usize::from(written), "respuesta {answer:?}: {out}");
    }
}
