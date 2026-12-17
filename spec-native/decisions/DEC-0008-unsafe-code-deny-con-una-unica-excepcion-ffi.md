+++
doctype = "decision"
id = "DEC-0008"
title = "unsafe_code=deny con una única excepción FFI para sqlite-vec"
status = "accepted"
created_at = "2026-12-17"
owners = []
related_specs = []
related_tasks = ["TASK-AGENTE-SPECNATIV-0036"]
related_architecture = []
supersedes = []
tags = ["rust", "seguridad", "sqlite"]
+++

# DEC-0008 - unsafe_code=deny con una única excepción FFI para sqlite-vec

## Contexto

La regla de Rust pide prohibir unsafe (forbid). sqlite-vec 0.1.9 sólo se registra en SQLite con sqlite3_auto_extension, una llamada FFI; sin ella no hay búsqueda vectorial con la extensión enlazada estáticamente (DEC-0003/0004).

## Decisión

El crate declara unsafe_code = "deny" en lugar de forbid. El único #[allow(unsafe_code)] vive en src/sqlite_ext.rs, envuelve esa llamada y documenta su invariante. clippy corre con -D warnings en `make ci`; cualquier otro unsafe falla la compilación.

## Consecuencias

Un unsafe nuevo exige un allow explícito y visible en revisión; mover la excepción a otro módulo o añadir otra requiere una decisión nueva. Si sqlite-vec ofrece un registro seguro, se vuelve a forbid.
