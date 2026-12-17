+++
[session]
state = "in_progress"
agent = "claude"
initiative = "agente-specnative"
task = "TASK-AGENTE-SPECNATIV-0042"
intent = "ASN es sólo Rust (DEC-0007, DEC-0009): asn, specnative-agent, asn-mcp y asn-agent-mcp con CI en contenedor. Siguiente: escrituras por sección."
last_updated = "2026-12-17T15:16:48Z"
+++

# Active Session

## Current state

ASN es sólo Rust (DEC-0007, DEC-0009): asn, specnative-agent, asn-mcp y asn-agent-mcp con CI en contenedor. Siguiente: escrituras por sección.

## Next steps

1. TASK-0042 escrituras por sección (el modelo trunca documentos enteros). 2. TASK-0037 release verificado del MCP. 3. Edición de línea y mensaje de --test-mcp (tareas nuevas).

## Context for next agent

make ci requiere podman o docker; el workflow de GitHub sólo corre en PR y main. Las pruebas con MCP real usan .specnative/.venv/bin/python (con mcp) y ../SpecNative-Development/tools/specnative_mcp.py. ~/.local/bin/*-py son enlaces del piloto instalado con uv tool.
