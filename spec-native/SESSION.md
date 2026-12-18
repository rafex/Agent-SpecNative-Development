+++
[session]
state = "in_progress"
agent = "claude"
initiative = "busqueda-semantica"
task = "TASK-BUSQUEDA-SEMANT-0006"
intent = "Búsqueda híbrida por omisión decidida y medida (DEC-0011). Queda el contrato SQLite con FTS5 y vectores."
last_updated = "2026-12-18T04:57:13Z"
+++

# Active Session

## Current state

Búsqueda híbrida por omisión decidida y medida (DEC-0011). Queda el contrato SQLite con FTS5 y vectores.

## Next steps

1. TASK-BUSQUEDA-SEMANT-0006: completar docs/sqlite-contract.md (FTS5 como requisito, niveles y padre, vec0 por nivel y huella, caché y float32 LE) y sustituir la validación pytest del piloto retirado por la prueba Rust del esquema publicado. 2. contexto-eficiente 0006 y 0010.

## Context for next agent

Servidor de embeddings local en 127.0.0.1:8081 (Qwen3-Embedding-0.6B); variables en el embenv.sh del scratchpad con SPECNATIVE_AGENT_EMBEDDING_NO_API_KEY=true.
