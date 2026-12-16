# SPEC.md

```toml
artifact_type = "spec"
id            = "SPEC-0003"
state         = "active"
owner         = "rafex"
created_at    = "2026-12-15"
updated_at    = "2026-12-15"
replaces      = "none"
related_tasks = ["TASK-BASE-SQLITE-0001", "TASK-BASE-SQLITE-0002", "TASK-BASE-SQLITE-0003", "TASK-BASE-SQLITE-0004", "TASK-BASE-SQLITE-0005"]
related_decisions = ["DEC-0003"]
artifacts     = ["pilot/src/specnative_pilot/resources/sql/", "pilot/src/specnative_pilot/database.py", "pilot/src/specnative_pilot/history.py", "pilot/src/specnative_pilot/project_index.py", "../SpecNative-Development/tools/specnative_mcp.py", "docs/sqlite-contract.md"]
validation    = ["pytest -q pilot/tests", "specnative validate"]
```

## Resumen

El agente crea y mantiene bases SQLite cuyo esquema y reglas de migración no
dependen de Python, para que el agente reescrito en Rust abra las mismas bases
sin migrar datos ni reescribir el esquema.

## Problema

- Hoy el agente tiene una sola base, `.specnative/agent/memory.sqlite3` (turnos,
  llamadas, metadatos y el índice `sqlite-vec`). Su esquema está escrito como
  cadenas dentro de `history.py`, y la evolución de columnas usa
  `PRAGMA table_info` con `ALTER TABLE` en código.
- La base real del autor es heredada: `user_version` 0 y a `calls` le faltan las
  columnas `request_type`, `cached_tokens`, `input_tokens` y `output_tokens`.
  Cualquier migrador tiene que adoptar bases así.
- El agente lee specs y tareas completas para saber qué existe. No hay un
  índice consultable, así que preguntar «qué tareas dependen de X» cuesta
  abrir archivos.
- El agente migrará de Python a Rust. Un esquema embebido en Python se
  reescribiría y podría divergir.

## Requisitos funcionales

- **RF-1.** El esquema de cada base vive en archivos `.sql` numerados
  (`NNNN_nombre.sql`), una carpeta por base. Python hoy y Rust mañana los
  leen; ninguno los copia.
- **RF-2.** Un migrador aplica en orden los archivos con número mayor que
  `PRAGMA user_version`, cada uno en una transacción, y deja `user_version` en el
  último número aplicado. El algoritmo es lo bastante corto para
  reimplementarlo en Rust y está descrito en `docs/sqlite-contract.md`.
- **RF-3.** Una base heredada (`user_version` 0 con tablas existentes) se adopta
  sin perder datos: se añaden las columnas que le faltan, tomándolas del
  esquema base y no de una lista aparte, y se sella con la versión actual.
- **RF-4.** `history.py` usa el migrador y deja de tener `CREATE TABLE` y
  `ALTER TABLE` propios. El historial existente se conserva.
- **RF-5.** Existe una segunda base, el **índice del proyecto**
  (`.specnative/agent/index.sqlite3`), derivada de `spec-native/`: specs,
  tareas, dependencias, decisiones y los vínculos entre ellas. No es fuente de
  verdad: se reconstruye entera y se puede borrar sin perder nada.
- **RF-6.** El índice se alimenta de `export_index()` del MCP del framework, que
  se amplía de forma aditiva con `tasks` y `decisions`. El agente no vuelve a
  parsear los Markdown.
- **RF-7.** `asn index build` reconstruye el índice de forma atómica y `asn index
  status` dice si está al día. Con un MCP que aún no exporta tareas, indexa lo
  que haya y avisa qué falta, sin fallar.
- **RF-8.** Ambas bases quedan fuera de Git, con permisos `0600` en archivos y
  `0700` en el directorio.

## Requisitos no funcionales

- **RNF-1.** Sin duplicación (CONV-0001): ni el esquema ni los parsers se copian.
- **RNF-2.** Construir el índice, sin contar el arranque del MCP, tarda menos de 2 s
  con mil tareas. El comando completo tarda unos 8 s por ese arranque.
- **RNF-3.** Una falla al indexar nunca daña la memoria ni deja un índice a medias.

## Criterios de aceptación

- Given una base heredada como la real del autor, When el agente abre el
  historial, Then conserva sus 26 llamadas, las columnas faltantes existen y
  `user_version` es 1.
- Given una base nueva, When se abre, Then el resultado es idéntico en tablas y
  columnas al de la base heredada adoptada.
- Given el repositorio del agente, When se ejecuta `asn index build`, Then el
  índice contiene sus specs, tareas y decisiones y cada dependencia de tarea
  apunta a una tarea existente.
- Given que el índice se interrumpe a mitad, When se vuelve a abrir, Then el
  archivo anterior sigue intacto.
- Given el contrato en `docs/sqlite-contract.md`, When alguien implementa el
  migrador en otro lenguaje, Then puede hacerlo leyendo sólo ese documento y los
  `.sql`.

## Fuera de alcance

- Escribir el agente en Rust.
- Reemplazar los Markdown como fuente de verdad.
- Búsqueda semántica sobre el índice (ya existe para los turnos).
