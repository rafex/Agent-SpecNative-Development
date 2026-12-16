+++
[session]
state = "in_progress"
agent = "claude"
initiative = "agente-specnative"
task = "TASK-AGENTE-SPECNATIV-0035"
intent = "Migrar ASN a Rust con Rig y rmcp (DEC-0007). Hechas 0002, 0030, 0031, 0032, 0033 y 0034: el binario asn conversa, aprueba con token, guarda historial y recuerdos en SQLite, construye y consulta el índice del proyecto y valida embeddings. Siguiente: el servidor MCP del agente."
last_updated = "2026-12-16T15:51:21Z"
+++

# Active Session

## Current state

Migrar ASN a Rust con Rig y rmcp (DEC-0007). Hechas 0002, 0030, 0031, 0032, 0033 y 0034: el binario asn conversa, aprueba con token, guarda historial y recuerdos en SQLite, construye y consulta el índice del proyecto y valida embeddings. Siguiente: el servidor MCP del agente.

## Next steps

1. TASK-0035: asn-agent-mcp con rmcp (seis herramientas agent_session_*) y el SessionManager. 2. TASK-0036 paridad, CI y retiro de pilot/, incluida la prueba contra un endpoint real. 3. TASK-0037 proveedor remoto del MCP (release verificado).

## Context for next agent

Sqlite: rusqlite 0.44 bundled + sqlite-vec 0.1.9 enlazado; el único unsafe está en src/sqlite_ext.rs (lint unsafe_code=deny). Los .sql se embeben del piloto con include_str!: al retirar pilot/ (0036) hay que moverlos a un directorio neutral. Context.history es Option: None abre el SQLite del proyecto. El MCP se descubre con --mcp-*, .specnative/, el global de install.py y (0037) el release; en la máquina del autor sólo funciona con --mcp-*. Servidor llama.cpp local en 127.0.0.1:8080 con contexto de 4096 tokens: no cabe una conversación con el contexto de este repo. clippy y rustfmt siguen sin instalar.
