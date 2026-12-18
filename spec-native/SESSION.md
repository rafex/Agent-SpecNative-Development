+++
[session]
state = "in_progress"
agent = "claude"
initiative = "busqueda-semantica"
task = "TASK-BUSQUEDA-SEMANT-0005"
intent = "Vectores del índice con caché funcionando contra llama.cpp local. La búsqueda por significado sólo entre párrafos supera a la jerárquica y a FTS5 (81 % entre los 5 primeros). Siguiente: híbrido y valor por omisión."
last_updated = "2026-12-18T01:10:13Z"
+++

# Active Session

## Current state

Vectores del índice con caché funcionando contra llama.cpp local. La búsqueda por significado sólo entre párrafos supera a la jerárquica y a FTS5 (81 % entre los 5 primeros). Siguiente: híbrido y valor por omisión.

## Next steps

1. TASK-BUSQUEDA-SEMANT-0005 híbrido (fusión FTS5 + vectores) y decidir el modo por omisión. 2. 0006 contrato SQLite con vectores.

## Context for next agent

Servidor de embeddings local: llama-server con Qwen3-Embedding-0.6B-Q8_0.gguf en 127.0.0.1:8081 (--embedding --pooling last). Variables en el scratchpad embenv.sh: SPECNATIVE_AGENT_EMBEDDING_* y una clave ficticia; el perfil ya está validado en memory.sqlite3.
