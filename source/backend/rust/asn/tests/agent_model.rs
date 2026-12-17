//! El agente ASN contra un modelo simulado: perfil de Groq/GPT-OSS, reintentos por respuesta vacía,
//! crecimiento del tope de tokens, descarte de turnos fallidos y propuestas. Sin red.

#![allow(clippy::unwrap_used, clippy::expect_used)] // en pruebas, un fallo es el mensaje

use asn::agent::{AgentError, Memory, SpecNativeAgent};
use asn::config::ServiceTier;
use std::sync::{Arc, Mutex};

use asn::domain::Document;
use asn::history::History;
use asn::history_store::CallRecord;
use asn::model::ModelProfile;
use rig_core::completion::FinishReason;
use rig_core::test_utils::{MockCompletionModel, MockTurn};
use serde_json::json;

const GROQ: &str = "https://api.groq.com/openai/v1";

fn groq_gpt_oss() -> ModelProfile {
    ModelProfile::new("openai/gpt-oss-120b".into(), Some(GROQ.into()), Some("low".into()), Some(ServiceTier::Auto))
}

fn generic() -> ModelProfile {
    ModelProfile::new("gpt-x".into(), Some("https://example.com/v1".into()), None, None)
}

fn agent(model: &MockCompletionModel, profile: ModelProfile) -> SpecNativeAgent {
    SpecNativeAgent::new(model.clone(), profile, Vec::new(), "demo", "una pregunta", 12).with_backoff_scale(1000)
}

fn empty(reason: FinishReason) -> MockTurn {
    MockTurn::text("").with_finish_reason(reason)
}

#[tokio::test]
async fn a_text_answer_ends_the_turn_and_sends_the_provider_params() {
    let model = MockCompletionModel::text("¿Cuál es el problema que resuelve?");
    let result = agent(&model, groq_gpt_oss()).run_turn("Quiero un portal", "ctx", &[]).await.unwrap();

    assert_eq!(result.answer, "¿Cuál es el problema que resuelve?");
    assert_eq!(result.model_calls, 1);
    let requests = model.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].max_tokens, Some(1024));
    assert_eq!(
        requests[0].additional_params.as_ref().unwrap(),
        &json!({"reasoning_effort": "low", "service_tier": "auto", "include_reasoning": false})
    );
}

#[tokio::test]
async fn a_generic_endpoint_sends_no_token_cap_or_groq_params() {
    let model = MockCompletionModel::text("hola");
    agent(&model, generic()).run_turn("hola", "ctx", &[]).await.unwrap();
    let request = &model.requests()[0];
    assert_eq!(request.max_tokens, None);
    assert_eq!(request.additional_params, None);
}

#[tokio::test]
async fn enable_thinking_reaches_every_agent_request_as_chat_template_kwargs() {
    let model = MockCompletionModel::text("hola");
    let profile = generic().with_enable_thinking(Some(false));
    agent(&model, profile).run_turn("hola", "ctx", &[]).await.unwrap();
    let request = &model.requests()[0];
    assert_eq!(
        request.additional_params.as_ref().unwrap(),
        &json!({"chat_template_kwargs": {"enable_thinking": false}})
    );
}

#[tokio::test]
async fn empty_responses_are_retried_with_low_reasoning_and_a_grown_cap() {
    let model = MockCompletionModel::from_turns([
        empty(FinishReason::Length),
        empty(FinishReason::Length),
        MockTurn::text("listo"),
    ]);
    let profile = ModelProfile::new("openai/gpt-oss-120b".into(), Some(GROQ.into()), Some("high".into()), None);
    let result = agent(&model, profile).run_turn("hola", "ctx", &[]).await.unwrap();

    assert_eq!(result.answer, "listo");
    assert_eq!(result.model_calls, 3);
    let requests = model.requests();
    let caps: Vec<_> = requests.iter().map(|r| r.max_tokens).collect();
    assert_eq!(caps, [Some(1024), Some(2048), Some(4096)]);
    // La primera llamada usa el esfuerzo configurado; los reintentos fuerzan `low`.
    let effort = |i: usize| requests[i].additional_params.as_ref().unwrap()["reasoning_effort"].clone();
    assert_eq!([effort(0), effort(1), effort(2)], [json!("high"), json!("low"), json!("low")]);
    // El reintento lleva la instrucción de corrección.
    let sent = |i: usize| format!("{:?}", requests[i].chat_history);
    assert!(sent(1).contains("llegó vacía"));
    assert!(!sent(0).contains("llegó vacía"));
}

#[tokio::test]
async fn the_token_cap_stops_growing_at_the_ceiling() {
    let mut turns: Vec<_> = (0..8).map(|_| empty(FinishReason::Length)).collect();
    turns.push(MockTurn::text("listo"));
    let model = MockCompletionModel::from_turns(turns);
    agent(&model, groq_gpt_oss()).run_turn("hola", "ctx", &[]).await.unwrap();
    let caps: Vec<_> = model.requests().iter().map(|r| r.max_tokens.unwrap()).collect();
    assert_eq!(caps, [1024, 2048, 4096, 8192, 16384, 32768, 65536, 65536, 65536]);
}

#[tokio::test]
async fn an_empty_stop_does_not_grow_the_cap() {
    let model = MockCompletionModel::from_turns([empty(FinishReason::Stop), MockTurn::text("listo")]);
    agent(&model, groq_gpt_oss()).run_turn("hola", "ctx", &[]).await.unwrap();
    let caps: Vec<_> = model.requests().iter().map(|r| r.max_tokens).collect();
    assert_eq!(caps, [Some(1024), Some(1024)]);
}

#[tokio::test]
async fn persistent_empty_output_fails_after_twelve_calls_with_a_typed_error() {
    let model = MockCompletionModel::from_turns((0..20).map(|_| empty(FinishReason::Length)));
    let error = agent(&model, groq_gpt_oss()).run_turn("hola", "ctx", &[]).await.unwrap_err();

    let AgentError::EmptyOutput(detail) = error else { panic!("se esperaba EmptyOutput, no {error:?}") };
    assert_eq!(detail.attempts, 12);
    assert_eq!(detail.finish_reason.as_deref(), Some("length"));
    assert_eq!(model.request_count(), 12);
    assert!(detail.to_string().contains("12 intentos"));
}

#[tokio::test]
async fn a_failed_turn_leaves_no_trace_in_the_conversation() {
    let model = MockCompletionModel::from_turns([
        MockTurn::text("primera respuesta"),
        MockTurn::error("el proveedor falló"),
        MockTurn::text("tercera respuesta"),
    ]);
    let asn = agent(&model, generic());
    asn.run_turn("uno", "ctx", &[]).await.unwrap();
    assert!(asn.run_turn("MENSAJE-FALLIDO", "ctx", &[]).await.is_err());
    asn.run_turn("tres", "ctx", &[]).await.unwrap();

    let requests = model.requests();
    let history_of = |i: usize| format!("{:?}", requests[i].chat_history);
    assert!(history_of(2).contains("primera respuesta"));
    assert!(!history_of(2).contains("MENSAJE-FALLIDO"), "el turno fallido no debe conservarse");
}

#[tokio::test]
async fn proposals_are_returned_with_the_turn_and_cleared_on_failure() {
    let propose = |id: &str| {
        MockTurn::tool_call(
            id,
            "propose_change",
            json!({"document": "tasks", "section": "complete", "content": "# TASKS", "rationale": "r"}),
        )
    };
    let model = MockCompletionModel::from_turns([
        propose("c1"),
        MockTurn::text("Revisa la propuesta."),
        propose("c2"),
        MockTurn::error("falló después de proponer"),
        MockTurn::text("sin propuestas"),
    ]);
    let asn = agent(&model, generic());

    let ok = asn.run_turn("uno", "ctx", &[]).await.unwrap();
    assert_eq!(ok.proposals.len(), 1);
    assert_eq!(ok.proposals[0].document, Document::Tasks);

    assert!(asn.run_turn("MENSAJE-FALLIDO", "ctx", &[]).await.is_err());
    let after = asn.run_turn("tres", "ctx", &[]).await.unwrap();
    assert!(after.proposals.is_empty(), "las propuestas de un turno fallido no deben filtrarse");
}

#[tokio::test]
async fn the_task_carries_the_context_memories_and_the_safe_prompt() {
    let model = MockCompletionModel::text("ok");
    let memories = [Memory { initiative: "otra".into(), user: "antes".into(), assistant: "respuesta previa".into() }];
    agent(&model, generic()).run_turn("Quiero copiar el login de Facebook", "CTX-REPO", &memories).await.unwrap();

    let sent = format!("{:?}", model.requests()[0].chat_history);
    for expected in
        ["Iniciativa actual: demo", "Modo de preguntas: una pregunta", "CTX-REPO", "respuesta previa", "ficticia"]
    {
        assert!(sent.contains(expected), "falta {expected:?} en el prompt");
    }
    assert!(!sent.contains("Facebook"));
}

/// Un historial que sólo recuerda las llamadas al modelo que le anotan.
#[derive(Default)]
struct Calls(Mutex<Vec<CallRecord>>);

impl History for Calls {
    fn recall(&self, _: &str, _: &str) -> Vec<Memory> {
        Vec::new()
    }
    fn record_turn(&self, _: &str, _: &str, _: &str, _: &str) {}
    fn record_call(&self, call: &CallRecord) {
        self.0.lock().unwrap().push(call.clone());
    }
}

fn recording(model: &MockCompletionModel, profile: ModelProfile) -> (SpecNativeAgent, Arc<Calls>) {
    let calls = Arc::new(Calls::default());
    (agent(model, profile).with_call_history(calls.clone()), calls)
}

#[tokio::test]
async fn every_chat_call_is_recorded_with_its_result_and_a_safe_endpoint() {
    let model = MockCompletionModel::from_turns([MockTurn::text("hola").with_finish_reason(FinishReason::Stop)]);
    let profile =
        ModelProfile::new("gpt-x".into(), Some("https://usuario:clave@example.com/v1?api-key=zzz".into()), None, None);
    let (asn, calls) = recording(&model, profile);
    asn.run_turn("hola", "ctx", &[]).await.unwrap();
    let recorded = calls.0.lock().unwrap().clone();
    assert_eq!(recorded.len(), 1);
    let call = &recorded[0];
    assert_eq!((call.model.as_str(), call.request_type.as_str(), call.success), ("gpt-x", "chat", true));
    assert_eq!(call.endpoint.as_deref(), Some("https://example.com/v1"), "sin credenciales ni consulta");
    assert_eq!(call.finish_reason.as_deref(), Some("stop"));
    assert!(call.elapsed_ms >= 0.0 && call.error_type.is_none());
}

#[tokio::test]
async fn each_empty_attempt_is_recorded_and_the_retry_still_works() {
    let model = MockCompletionModel::from_turns([
        empty(FinishReason::Length),
        empty(FinishReason::Stop),
        MockTurn::text("listo").with_finish_reason(FinishReason::Stop),
    ]);
    let (asn, calls) = recording(&model, groq_gpt_oss());
    let result = asn.run_turn("hola", "ctx", &[]).await.unwrap();
    assert_eq!((result.answer.as_str(), result.model_calls), ("listo", 3));
    let reasons: Vec<Option<String>> = calls.0.lock().unwrap().iter().map(|c| c.finish_reason.clone()).collect();
    assert_eq!(reasons, vec![Some("length".into()), Some("stop".into()), Some("stop".into())]);
}

#[tokio::test]
async fn a_failed_run_is_recorded_as_a_failed_call() {
    let model = MockCompletionModel::from_turns([MockTurn::error("el proveedor falló")]);
    let (asn, calls) = recording(&model, generic());
    assert!(asn.run_turn("hola", "ctx", &[]).await.is_err());
    let recorded = calls.0.lock().unwrap().clone();
    assert_eq!(recorded.len(), 1);
    assert!(!recorded[0].success);
    assert_eq!(recorded[0].error_type.as_deref(), Some("PromptError"));
    assert_eq!(recorded[0].model, "gpt-x");
}
