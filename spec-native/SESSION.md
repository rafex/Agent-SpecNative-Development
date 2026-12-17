+++
[session]
state = "in_progress"
agent = "claude"
initiative = "agente-specnative"
task = "TASK-AGENTE-SPECNATIV-0036"
intent = "Migrar ASN a Rust con Rig y rmcp (DEC-0007). Hechas 0002, 0030–0035 y 0038–0041: asn, asn-mcp, specnative-agent y asn-agent-mcp existen en Rust con el contrato del piloto. Siguiente: paridad, CI y retiro de pilot/."
last_updated = "2026-12-17T01:16:25Z"
+++

# Active Session

## Current state

Migrar ASN a Rust con Rig y rmcp (DEC-0007). Hechas 0002, 0030–0035 y 0038–0041: asn, asn-mcp, specnative-agent y asn-agent-mcp existen en Rust con el contrato del piloto. Siguiente: paridad, CI y retiro de pilot/.

## Next steps

1. TASK-0036 paridad, cargo en CI, docs, mover los .sql fuera de pilot/ y retirar pilot/. 2. TASK-0037 proveedor remoto del MCP (release verificado). 3. TASK-0042 escrituras por sección (p1). 4. Instalar los binarios nuevos y quitar del PATH los del piloto.

## Context for next agent

asn-agent-mcp sólo habla stdio (sse se rechaza). Los .sql se embeben del piloto con include_str!: moverlos antes de retirar pilot/. Un documento aprobado se reemplaza entero y el modelo debe reproducirlo: hay una advertencia informativa y la solución real es la 0042. ~/.cargo/bin/asn es una compilación antigua; ~/.local/bin/{asn-mcp,specnative-agent,asn-agent-mcp} son del piloto y tapan a los de Rust. clippy y rustfmt siguen sin instalar.
