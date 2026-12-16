//! Cliente MCP contra un servidor falso en memoria: handshake real de rmcp, sin procesos.

use std::sync::{Arc, Mutex};

use asn::mcp::{Backend, Connector, SpecNativeMcp, WRITE_FLAG};
use asn::ports::{McpError, McpPort};
use rig_rmcp::rmcp::ServiceExt;
use rig_rmcp::{McpConnection, client_config};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream};

/// Responde JSON-RPC por líneas: initialize, tools/list y tools/call.
async fn serve_fake(stream: DuplexStream, tools: Vec<&'static str>) {
    let (read, mut write) = tokio::io::split(stream);
    let mut lines = BufReader::new(read).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let Ok(request) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let Some(id) = request.get("id").cloned() else {
            continue; // notificación
        };
        let result = match request["method"].as_str().unwrap_or_default() {
            "initialize" => json!({
                "protocolVersion": request["params"]["protocolVersion"],
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "fake-specnative", "version": "0"}
            }),
            "tools/list" => json!({
                "tools": tools.iter().map(|name| json!({
                    "name": name,
                    "description": format!("herramienta {name}"),
                    "inputSchema": {"type": "object"}
                })).collect::<Vec<_>>()
            }),
            "tools/call" => {
                let name = request["params"]["name"].as_str().unwrap_or_default();
                match name {
                    "boom" => json!({"content": [{"type": "text", "text": "falló"}], "isError": true}),
                    "status" => json!({
                        "content": [{"type": "text", "text": "texto"}],
                        "structuredContent": {"result": "estado ok"}
                    }),
                    other => json!({
                        "content": [{"type": "text", "text": format!("{other} ok")}]
                    }),
                }
            }
            _ => json!({}),
        };
        let reply = json!({"jsonrpc": "2.0", "id": id, "result": result});
        if write.write_all(format!("{reply}\n").as_bytes()).await.is_err() {
            break;
        }
    }
}

/// Servidor falso que registra cada arranque y su lista de herramientas según la bandera.
#[derive(Clone)]
struct FakeConnector {
    base: Vec<&'static str>,
    with_write_flag: Vec<&'static str>,
    launches: Arc<Mutex<Vec<Vec<String>>>>,
}

impl FakeConnector {
    fn new(base: &[&'static str], with_write_flag: &[&'static str]) -> Self {
        Self {
            base: base.to_vec(),
            with_write_flag: with_write_flag.to_vec(),
            launches: Arc::default(),
        }
    }

    fn launches(&self) -> Vec<Vec<String>> {
        self.launches.lock().unwrap().clone()
    }
}

impl Connector for FakeConnector {
    async fn connect(&self, extra: &[&str]) -> Result<McpConnection, McpError> {
        self.launches
            .lock()
            .unwrap()
            .push(extra.iter().map(ToString::to_string).collect());
        let tools = if extra.contains(&WRITE_FLAG) {
            self.with_write_flag.clone()
        } else {
            self.base.clone()
        };
        let (client_end, server_end) = tokio::io::duplex(64 * 1024);
        tokio::spawn(serve_fake(server_end, tools));
        let running = client_config("asn-test", "0")
            .serve(client_end)
            .await
            .map_err(|e| McpError::Transport(e.to_string()))?;
        Ok(McpConnection::new(running))
    }
}

const WRITE_TOOLS: &[&str] = &["write_spec", "write_tasks", "validate", "health_check"];

#[tokio::test]
async fn approved_write_starts_a_write_enabled_server_only_when_the_main_one_lacks_the_tools() {
    let connector = FakeConnector::new(&["read_spec", "validate"], WRITE_TOOLS);
    let mcp = SpecNativeMcp::connect(connector.clone()).await.unwrap();

    let calls = mcp
        .approved(&["write_spec", "validate", "health_check"])
        .await
        .unwrap();
    assert_eq!(calls.backend(), Backend::WriteEnabled);
    assert_eq!(
        calls.call("write_spec", json!({"initiative": "demo"})).await.unwrap(),
        json!("write_spec ok")
    );
    assert_eq!(calls.call("validate", json!({})).await.unwrap(), json!("validate ok"));
    assert!(matches!(
        calls.call("write_tasks", json!({})).await,
        Err(McpError::NotAllowed(message)) if message.contains("no fue declarada")
    ));

    assert_eq!(connector.launches(), vec![vec![], vec![WRITE_FLAG.to_string()]]);
    mcp.close().await;
}

#[tokio::test]
async fn the_approval_server_is_started_once_and_reused() {
    let connector = FakeConnector::new(&["read_spec"], WRITE_TOOLS);
    let mcp = SpecNativeMcp::connect(connector.clone()).await.unwrap();
    mcp.approved(&["write_spec"]).await.unwrap();
    mcp.approved(&["write_tasks"]).await.unwrap();
    assert_eq!(connector.launches().len(), 2);
    mcp.close().await;
}

#[tokio::test]
async fn project_mcp_is_used_when_it_has_all_approved_tools() {
    let connector = FakeConnector::new(&["write_spec", "validate", "health_check"], &[]);
    let mcp = SpecNativeMcp::connect(connector.clone()).await.unwrap();
    let calls = mcp
        .approved(&["write_spec", "validate", "health_check"])
        .await
        .unwrap();
    assert_eq!(calls.backend(), Backend::Project);
    assert_eq!(calls.call("write_spec", json!({})).await.unwrap(), json!("write_spec ok"));
    assert_eq!(connector.launches().len(), 1);
    mcp.close().await;
}

#[tokio::test]
async fn a_server_without_write_tools_gets_a_clear_error_and_no_write() {
    // Un framework antiguo arranca con la bandera, la ignora y no ofrece write_spec.
    let connector = FakeConnector::new(&["read_spec", "validate", "health_check"], &["read_spec", "validate", "health_check"]);
    let mcp = SpecNativeMcp::connect(connector).await.unwrap();
    let error = mcp
        .approved(&["write_spec", "validate", "health_check"])
        .await
        .err()
        .expect("debe fallar");
    let message = error.to_string();
    assert!(matches!(error, McpError::Capability(_)));
    assert!(message.contains("write_spec") && !message.contains("validate,"));
    assert!(message.contains("install.py --global") && message.contains(WRITE_FLAG));
    mcp.close().await;
}

#[tokio::test]
async fn only_declared_write_operations_can_be_approved() {
    let mcp = SpecNativeMcp::connect(FakeConnector::new(&["read_spec"], &[]))
        .await
        .unwrap();
    let error = mcp.approved(&["delete_everything"]).await.err().expect("debe fallar");
    assert!(matches!(&error, McpError::NotAllowed(m) if m.contains("Unsupported")));
    mcp.close().await;
}

#[tokio::test]
async fn the_model_never_sees_the_write_tools() {
    let connector = FakeConnector::new(
        &["read_spec", "write_spec", "write_tasks", "apply_spec_template", "validate", "brief"],
        &[],
    );
    let mcp = SpecNativeMcp::connect(connector).await.unwrap();
    let mut names: Vec<String> = mcp
        .read_tools()
        .iter()
        .map(|tool| tool.definition().name.to_string())
        .collect();
    names.sort();
    assert_eq!(names, ["brief", "read_spec", "validate"]);
    mcp.close().await;
}

#[tokio::test]
async fn port_calls_unwrap_structured_results_and_surface_tool_errors() {
    let mcp = SpecNativeMcp::connect(FakeConnector::new(&["status", "boom"], &[]))
        .await
        .unwrap();
    assert_eq!(mcp.tool_names(), ["boom", "status"]);
    assert_eq!(mcp.call("status", json!({})).await.unwrap(), json!("estado ok"));
    assert!(matches!(
        mcp.call("boom", Value::Null).await,
        Err(McpError::Tool { tool, message }) if tool == "boom" && message == "falló"
    ));
    assert!(matches!(
        mcp.call("missing", json!({})).await,
        Err(McpError::ToolUnavailable(name)) if name == "missing"
    ));
    mcp.close().await;
}
