+++
[session]
state = "in_progress"
agent = "claude"
initiative = "agente-specnative"
task = "TASK-AGENTE-SPECNATIV-0032"
intent = "Migración a Rust (DEC-0007). Hechas 0002 y 0031 (cliente MCP con rmcp). Siguiente: agente Rig con proveedor OpenAI-compatible."
last_updated = "2026-12-16T02:08:14Z"
+++

# Active Session

## Current state

Migración a Rust (DEC-0007). Hechas 0002 y 0031 (cliente MCP con rmcp). Siguiente: agente Rig con proveedor OpenAI-compatible.

## Next steps

1. TASK-0032: SpecNative agent con AgentBuilder::new(model).tool(ProposeChangeTool).dynamic_tools(mcp.read_tools()).default_max_turns(max_steps); proveedor con OpenAIConfig::new(key).with_base_url(url).client().chat(modelo); portar prompts y los reintentos de Groq/GPT-OSS de model.py como adaptador. 2. 0030 config/secretos (necesario para construir el proveedor). 3. 0033 sesión y CLI.

## Context for next agent

API en src/mcp/client.rs: SpecNativeMcp::connect(ProcessConnector::new(repo, explicit)), read_tools() -> Vec<DynamicTool>, approved(&[...]) -> ApprovedCalls, impl McpPort. Pruebas con servidor falso en tests/mcp_client.rs y real en tests/mcp_real.rs (se omiten sin el venv del repo). Pendiente 0037: descarga verificada del MCP.
