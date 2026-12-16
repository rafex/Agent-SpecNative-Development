+++
[session]
state = "in_progress"
agent = "claude"
initiative = "agente-specnative"
task = "TASK-AGENTE-SPECNATIV-0034"
intent = "Migrar ASN a Rust con Rig y rmcp (DEC-0007). Hechas 0002, 0030, 0031, 0032 y 0033: el binario asn ya conversa, aprueba con token, hace setup, --auth, --test, --test-mcp y models. Siguiente: memoria SQLite e índice."
last_updated = "2026-12-16T02:51:20Z"
+++

# Active Session

## Current state

Migrar ASN a Rust con Rig y rmcp (DEC-0007). Hechas 0002, 0030, 0031, 0032 y 0033: el binario asn ya conversa, aprueba con token, hace setup, --auth, --test, --test-mcp y models. Siguiente: memoria SQLite e índice.

## Next steps

1. TASK-0034: implementar History (src/history.rs) sobre SQLite con los .sql compartidos y los comandos asn history/index y --test-embeddings. 2. TASK-0035 asn-agent-mcp con SessionManager. 3. TASK-0036 paridad, CI y retiro de pilot/, incluida la prueba contra un endpoint real.

## Context for next agent

AgentSession es genérica sobre Connector y recibe el modelo y la historia ya construidos; Controller usa un trait Terminal (ScriptedTerminal en tests/support). tests/support tiene el MCP falso y el servidor HTTP falso. history/index/--test-embeddings salen con aviso hacia la 0034. Ninguna prueba usó un endpoint real. clippy y rustfmt siguen sin instalar.
