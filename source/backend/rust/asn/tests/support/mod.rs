//! Piezas compartidas por las pruebas de sesión y controlador: un MCP falso en memoria y utilidades.
#![allow(dead_code)]

use std::sync::{Arc, Mutex};

use asn::agent::Memory;
use asn::config::{Config, LoadOptions, load_config};
use asn::env::Env;
use asn::history::History;
use asn::mcp::Connector;
use asn::model::{BuiltModel, ModelProfile};
use asn::ports::McpError;
use rig_core::test_utils::{MockCompletionModel, MockTurn};
use rig_rmcp::rmcp::ServiceExt;
use rig_rmcp::{McpConnection, client_config};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream};

pub type Calls = Arc<Mutex<Vec<(String, Value)>>>;

pub const TEMPLATES: &str = "── Spec templates ──────\n     feature-rest-endpoint     endpoint REST\n     bug-fix                   corrección\n── Decision snippets ──────\n     jwt-authentication        JWT\n";

async fn serve_fake(
    stream: DuplexStream,
    calls: Calls,
    fail_write_spec_once: Arc<Mutex<bool>>,
    validation: Arc<Mutex<String>>,
) {
    let tools = [
        "status",
        "read_spec",
        "context_snapshot",
        "list_templates",
        "validate",
        "health_check",
        "list_specs",
        "write_spec",
        "write_tasks",
        "apply_spec_template",
    ];
    let (read, mut write) = tokio::io::split(stream);
    let mut lines = BufReader::new(read).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let Ok(request) = serde_json::from_str::<Value>(&line) else { continue };
        let Some(id) = request.get("id").cloned() else { continue };
        let result = match request["method"].as_str().unwrap_or_default() {
            "initialize" => json!({
                "protocolVersion": request["params"]["protocolVersion"],
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "fake", "version": "0"}
            }),
            "tools/list" => json!({"tools": tools.iter().map(|n| json!({
                "name": n, "description": n, "inputSchema": {"type": "object"}})).collect::<Vec<_>>()}),
            "tools/call" => {
                let name = request["params"]["name"].as_str().unwrap_or_default().to_owned();
                let args = request["params"]["arguments"].clone();
                calls.lock().unwrap().push((name.clone(), args));
                let fail = name == "write_spec" && std::mem::take(&mut *fail_write_spec_once.lock().unwrap());
                let text = match name.as_str() {
                    _ if fail => return_error(&mut write, &id).await,
                    "status" => "estado: ok".to_owned(),
                    "context_snapshot" => "CONTEXTO".to_owned(),
                    "read_spec" => "SPEC VIGENTE".to_owned(),
                    "list_specs" => "demo\notra".to_owned(),
                    "list_templates" => TEMPLATES.to_owned(),
                    "validate" => validation.lock().unwrap().clone(),
                    "health_check" => "Health OK".to_owned(),
                    other => format!("{other} ok"),
                };
                if fail {
                    continue;
                }
                json!({"content": [{"type": "text", "text": text}]})
            }
            _ => json!({}),
        };
        let reply = json!({"jsonrpc": "2.0", "id": id, "result": result});
        if write.write_all(format!("{reply}\n").as_bytes()).await.is_err() {
            break;
        }
    }
}

async fn return_error(write: &mut tokio::io::WriteHalf<DuplexStream>, id: &Value) -> String {
    let reply = json!({"jsonrpc": "2.0", "id": id, "result": {
        "content": [{"type": "text", "text": "disco lleno"}], "isError": true}});
    let _ = write.write_all(format!("{reply}\n").as_bytes()).await;
    String::new()
}

#[derive(Clone)]
pub struct FakeConnector {
    pub calls: Calls,
    pub fail_write_spec_once: Arc<Mutex<bool>>,
    pub validation: Arc<Mutex<String>>,
}

impl Default for FakeConnector {
    fn default() -> Self {
        Self {
            calls: Arc::default(),
            fail_write_spec_once: Arc::default(),
            validation: Arc::new(Mutex::new("Validation passed".to_owned())),
        }
    }
}

impl Connector for FakeConnector {
    async fn connect(&self, _extra: &[&str]) -> Result<McpConnection, McpError> {
        let (client_end, server_end) = tokio::io::duplex(64 * 1024);
        tokio::spawn(serve_fake(
            server_end,
            self.calls.clone(),
            self.fail_write_spec_once.clone(),
            self.validation.clone(),
        ));
        let running =
            client_config("asn-test", "0").serve(client_end).await.map_err(|e| McpError::Transport(e.to_string()))?;
        Ok(McpConnection::new(running))
    }
}

#[derive(Default)]
pub struct RecordingHistory {
    pub turns: Mutex<Vec<(String, String)>>,
    pub memories: Vec<Memory>,
}

impl History for RecordingHistory {
    fn recall(&self, _message: &str, _initiative: &str) -> Vec<Memory> {
        self.memories.clone()
    }
    fn record_turn(&self, user: &str, assistant: &str, _initiative: &str, _session: &str) {
        self.turns.lock().unwrap().push((user.to_owned(), assistant.to_owned()));
    }
}

pub fn config_for(repo: &std::path::Path) -> Config {
    let env = Env::with_home(repo);
    load_config(repo, &LoadOptions::default(), &env).unwrap()
}

pub fn repo_with_initiatives(names: &[&str]) -> tempfile::TempDir {
    let repo = tempfile::tempdir().unwrap();
    for name in names {
        let dir = repo.path().join("spec-native/specs").join(name);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("SPEC.md"), "# SPEC").unwrap();
    }
    repo
}

pub fn built_model(turns: Vec<MockTurn>, model_name: &str) -> (BuiltModel, MockCompletionModel) {
    let model = MockCompletionModel::from_turns(turns);
    let profile = ModelProfile::new(model_name.into(), Some("https://example.com/v1".into()), None, None);
    (BuiltModel { model: model.clone().into(), profile, eval: None }, model)
}

pub fn propose(id: &str, document: &str, content: &str) -> MockTurn {
    MockTurn::tool_call(
        id,
        "propose_change",
        json!({"document": document, "section": "complete", "content": content, "rationale": "porque sí"}),
    )
}

/// `propose_change` de una sola sección.
pub fn propose_section(id: &str, document: &str, section: &str, content: &str) -> MockTurn {
    MockTurn::tool_call(
        id,
        "propose_change",
        json!({"document": document, "section": section, "content": content, "rationale": "porque sí"}),
    )
}

/// Un SPEC.md con cuatro secciones para las pruebas de propuestas por sección.
pub const SECTIONED_SPEC: &str = "# SPEC.md\n\n## Resumen\n\nTexto.\n\n## Alcance\n\n- uno\n\n## Riesgos\n\n- tres\n\n## Validación\n\n- make check\n";

pub fn two_proposals() -> Vec<MockTurn> {
    vec![
        propose("c1", "spec", "# SPEC nuevo"),
        propose("c2", "tasks", "# TASKS nuevo"),
        MockTurn::text("Revisa las propuestas."),
    ]
}

/// Terminal con guion: cada lectura consume la siguiente línea; al agotarse, la entrada termina.
#[derive(Default)]
pub struct ScriptedTerminal {
    pub inputs: std::collections::VecDeque<String>,
    pub prompts: Vec<String>,
    pub output: Vec<String>,
    /// Palabras ofrecidas para autocompletar en cada lectura que las ofrece.
    pub offered: Vec<Vec<String>>,
    /// Bloques enviados como Markdown.
    pub markdown: Vec<String>,
}

impl ScriptedTerminal {
    pub fn new(inputs: &[&str]) -> Self {
        Self { inputs: inputs.iter().map(|s| (*s).to_owned()).collect(), ..Self::default() }
    }

    pub fn text(&self) -> String {
        self.output.join("\n")
    }
}

impl asn::controller::Terminal for ScriptedTerminal {
    fn say(&mut self, text: &str) {
        self.output.push(text.to_owned());
    }
    fn read_line(&mut self, prompt: &str) -> Option<String> {
        self.prompts.push(prompt.to_owned());
        self.inputs.pop_front()
    }
    fn read_line_completing(&mut self, prompt: &str, words: &[String]) -> Option<String> {
        self.offered.push(words.to_vec());
        self.read_line(prompt)
    }
    fn say_markdown(&mut self, markdown: &str) {
        self.markdown.push(markdown.to_owned());
        self.say(markdown);
    }
}

// ---- servidor HTTP falso ----
use tokio::io::AsyncReadExt;
use tokio::net::TcpListener;

#[derive(Debug, Clone)]
pub struct Captured {
    pub request_line: String,
    pub headers: String,
    pub body: String,
}

/// Servidor que atiende una respuesta fija por petición y registra lo recibido.
pub async fn serve(responses: Vec<(u16, String)>) -> (String, Arc<Mutex<Vec<Captured>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    let log = Arc::new(Mutex::new(Vec::new()));
    let seen = log.clone();
    tokio::spawn(async move {
        for (status, body) in responses {
            let Ok((mut socket, _)) = listener.accept().await else { return };
            let mut buffer = Vec::new();
            let mut chunk = [0u8; 4096];
            let (head, body_start) = loop {
                let n = socket.read(&mut chunk).await.unwrap_or(0);
                if n == 0 {
                    break (String::new(), 0);
                }
                buffer.extend_from_slice(&chunk[..n]);
                if let Some(end) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
                    break (String::from_utf8_lossy(&buffer[..end]).into_owned(), end + 4);
                }
            };
            let length = head
                .lines()
                .find_map(|line| {
                    line.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse().unwrap_or(0))
                })
                .unwrap_or(0usize);
            while buffer.len() < body_start + length {
                let n = socket.read(&mut chunk).await.unwrap_or(0);
                if n == 0 {
                    break;
                }
                buffer.extend_from_slice(&chunk[..n]);
            }
            let request_line = head.lines().next().unwrap_or_default().to_owned();
            let headers = head.lines().skip(1).collect::<Vec<_>>().join("\n").to_lowercase();
            let body_text = String::from_utf8_lossy(&buffer[body_start.min(buffer.len())..]).into_owned();
            seen.lock().unwrap().push(Captured { request_line, headers, body: body_text });
            let reply = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = socket.write_all(reply.as_bytes()).await;
            let _ = socket.shutdown().await;
        }
    });
    (base, log)
}
