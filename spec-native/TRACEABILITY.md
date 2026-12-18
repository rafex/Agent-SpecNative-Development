# TRACEABILITY.md

Mapa de relaciones entre specs, tareas, decisiones y validacion.

## Objetivo

Permitir que una persona o agente pueda reconstruir rapidamente:

- que spec origino un cambio
- que tareas ejecutaron esa spec
- que decisiones condicionaron el trabajo
- que evidencia valida el resultado

## Cuando actualizar este archivo

Actualizar al cerrar una iniciativa, no durante la ejecucion.
El momento correcto es cuando la spec pasa a estado `done` o `blocked`.

Si una decision cambia el alcance de una spec activa, registrar
la relacion antes de continuar.

## Formato sugerido

| Spec | Estado | Tareas | Decisiones | Archivos principales | Validacion | Observaciones |
| --- | --- | --- | --- | --- | --- | --- |
| SPEC-0001 | done | TASK-0001, TASK-0002 | DEC-0001 | `src/auth/*` | `npm test` | |

## Registro

| Spec | Estado | Tareas | Decisiones | Archivos principales | Validacion | Observaciones |
| --- | --- | --- | --- | --- | --- | --- |
| SPEC-0004 | done | TASK-BUSQUEDA-SEMANT-0001 a 0006 | DEC-0003, DEC-0004, DEC-0005, DEC-0011 | `asn/src/vectors.rs`, `asn/src/history_vectors.rs`, `asn/src/project_index.rs`, `asn/resources/sql/index/`, `docs/sqlite-contract.md` | `make check` (verde, 2026-12-18) | Búsqueda híbrida (FTS5 + vec0, RRF) por omisión con embeddings; sólo FTS5 sin ellos. |
