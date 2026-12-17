//! `asn --test-mcp`: un ciclo real modelo → herramienta MCP de lectura → modelo.

use std::path::PathBuf;
use std::time::Instant;

use crate::agent::{AgentError, SpecNativeAgent, ToolActivity};
use crate::mcp::{Connector, SpecNativeMcp};
use crate::model::BuiltModel;

const MCP_TOOL: &str = "status";
const FINAL_MARKER: &str = "ASN_MCP_OK";
const DIAGNOSTIC_TASK: &str = "Comprueba el ciclo MCP de ASN y finaliza la prueba.";
const DIAGNOSTIC_MAX_STEPS: usize = 3;

fn diagnostic_instructions() -> String {
    format!(
        "Estás ejecutando una prueba técnica de integración con el mismo catálogo seguro que ASN. \
Llama exactamente una vez la herramienta {MCP_TOOL} sin argumentos. Después de recibir el resultado, \
responde únicamente con el texto exacto {FINAL_MARKER}. No llames otras herramientas ni describas el \
resultado de {MCP_TOOL}."
    )
}

#[derive(Debug, Clone, PartialEq)]
pub struct AgentMcpTestResult {
    pub model: String,
    pub elapsed_ms: f64,
    pub request_count: usize,
    pub eval_log_path: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
#[error("{message}")]
pub struct AgentMcpTestError {
    pub stage: &'static str,
    pub message: String,
    pub request_count: usize,
    pub attempts: usize,
    pub eval_log_path: Option<PathBuf>,
}

impl AgentMcpTestError {
    fn at(stage: &'static str, message: impl Into<String>, request_count: usize) -> Self {
        Self { stage, message: message.into(), request_count, attempts: request_count.max(1), eval_log_path: None }
    }
}

/// Ejecuta una vez el ciclo de diagnóstico con el mismo catálogo seguro que usa el agente.
pub async fn check_agent_mcp<C: Connector>(
    mcp: &SpecNativeMcp<C>,
    model: BuiltModel,
) -> Result<AgentMcpTestResult, AgentMcpTestError> {
    let eval_log_path = model.eval.as_ref().map(|log| log.path().to_path_buf());
    run_check(mcp, model)
        .await
        .map(|result| AgentMcpTestResult { eval_log_path: eval_log_path.clone(), ..result })
        .map_err(|error| AgentMcpTestError { eval_log_path, ..error })
}

async fn run_check<C: Connector>(
    mcp: &SpecNativeMcp<C>,
    model: BuiltModel,
) -> Result<AgentMcpTestResult, AgentMcpTestError> {
    let started = Instant::now();
    let model_id = model.profile.model.clone();
    let tools = mcp.read_tools();
    if !tools.iter().any(|tool| tool.name() == MCP_TOOL) {
        return Err(AgentMcpTestError::at(
            "MCP discovery",
            "El servidor MCP no anuncia la herramienta de lectura status.",
            0,
        ));
    }
    let agent = SpecNativeAgent::with_preamble(
        model.model,
        model.profile,
        tools,
        "asn-diagnostic",
        "single",
        DIAGNOSTIC_MAX_STEPS,
        &diagnostic_instructions(),
    );
    let turn = match agent.run_task(DIAGNOSTIC_TASK.to_owned()).await {
        Ok(turn) => turn,
        Err(AgentError::EmptyOutput(empty)) => {
            return Err(AgentMcpTestError {
                stage: "continuación tras MCP",
                message: empty.to_string(),
                request_count: empty.attempts,
                attempts: empty.attempts,
                eval_log_path: None,
            });
        }
        Err(error) => {
            return Err(AgentMcpTestError::at(
                "tool calling del modelo",
                format!("El ciclo de diagnóstico falló: {error}"),
                0,
            ));
        }
    };
    let status: Vec<&ToolActivity> = turn.tool_calls.iter().filter(|t| t.name == MCP_TOOL).collect();
    let requests = turn.model_calls;
    if status.is_empty() {
        return Err(AgentMcpTestError::at(
            "ejecución de MCP",
            "El agente terminó sin ejecutar la herramienta MCP status.",
            requests,
        ));
    }
    if status.iter().any(|call| call.failed) {
        return Err(AgentMcpTestError::at("ejecución de MCP", "La herramienta status falló.", requests));
    }
    if turn.answer.trim() != FINAL_MARKER {
        return Err(AgentMcpTestError::at(
            "continuación tras MCP",
            "La herramienta status respondió, pero el agente no completó la respuesta de control.",
            requests,
        ));
    }
    Ok(AgentMcpTestResult {
        model: model_id,
        elapsed_ms: (started.elapsed().as_secs_f64() * 1_000_000.0).round() / 1000.0,
        request_count: requests,
        eval_log_path: None,
    })
}
