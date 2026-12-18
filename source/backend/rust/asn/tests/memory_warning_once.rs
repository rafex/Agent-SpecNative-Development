//! TASK-AGENTE-SPECNATIV-0029: el aviso de memoria semántica degradada sale una sola vez por
//! proceso aunque haya varias sesiones, y el historial SQL se sigue guardando.
//!
//! El aviso es un estado global del proceso: esta prueba vive en su propio binario para que
//! ninguna otra sesión lo consuma antes.

#![allow(clippy::unwrap_used, clippy::expect_used)] // en pruebas, un fallo es el mensaje

mod support;

use std::sync::{Arc, Mutex};

use asn::agent::Memory;
use asn::history::History;
use asn::mcp::SpecNativeMcp;
use asn::session::AgentSession;
use rig_core::test_utils::MockTurn;
use support::*;

/// Historial que guarda turnos pero no puede buscar por vectores (sin modelo de embeddings).
#[derive(Default)]
struct DegradedHistory {
    turns: Mutex<Vec<(String, String)>>,
}

impl History for DegradedHistory {
    fn recall(&self, _message: &str, _initiative: &str) -> Vec<Memory> {
        Vec::new()
    }
    fn record_turn(&self, user: &str, assistant: &str, _initiative: &str, _session: &str) {
        self.turns.lock().unwrap().push((user.to_owned(), assistant.to_owned()));
    }
    fn vector_error(&self) -> Option<String> {
        Some("no hay modelo de embeddings configurado".into())
    }
}

#[tokio::test]
async fn only_the_first_session_of_the_process_reports_the_degraded_memory() {
    let repo = repo_with_initiatives(&["demo"]);
    let history = Arc::new(DegradedHistory::default());
    let mut warnings = Vec::new();
    for (index, answer) in ["¿Quién lo usará?", "¿Qué alcance tiene?"].into_iter().enumerate() {
        let mcp = Arc::new(SpecNativeMcp::connect(FakeConnector::default()).await.unwrap());
        let (built, _) = built_model(vec![MockTurn::text(answer), MockTurn::text("¿Algo más?")], "gpt-x");
        let session = AgentSession::from_mcp(
            config_for(repo.path()),
            "demo",
            mcp,
            built,
            history.clone(),
            Some(format!("sesion-{index}")),
            true,
        )
        .await
        .unwrap();
        for message in ["Quiero un portal", "Para clientes"] {
            warnings.push(session.message(message).await.unwrap().memory_warning);
        }
        session.close().await;
    }

    assert_eq!(warnings[0].as_deref(), Some("no hay modelo de embeddings configurado"));
    assert!(warnings[1..].iter().all(Option::is_none), "{warnings:?}");
    assert_eq!(history.turns.lock().unwrap().len(), 4, "el historial SQL sigue guardando cada turno");
}
