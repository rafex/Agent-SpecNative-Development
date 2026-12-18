---
title: Contrato de las bases SQLite
description: Ubicación, esquema y reglas de migración que cualquier implementación del agente debe respetar.
tags: [sqlite, rust, migraciones, contrato]
---

# Contrato de las bases SQLite

El agente ASN abre bases SQLite por repositorio. Hoy lo hace en Python; este
documento fija lo que debe respetar cualquier otra implementación, en particular
la que lo reemplace en Rust, para abrir **las mismas bases sin migrar datos y sin
reescribir el esquema**. Los archivos `.sql` son la única definición del esquema:
nadie los copia, todos los leen.

## Bases y ubicación

| Base | Archivo | Contenido | Se puede borrar |
| --- | --- | --- | --- |
| `memory` | `.specnative/agent/memory.sqlite3` | Turnos, llamadas al modelo y metadatos | No: es el historial del usuario |
| `index` | `.specnative/agent/index.sqlite3` | Copia derivada de `spec-native/` | Sí: se reconstruye con `asn index build` |

- El directorio se crea con permisos `0700` y los archivos con `0600`, cuando el
  sistema lo permite.
- Ambos archivos están fuera de Git.
- Los esquemas viven en `source/backend/rust/asn/resources/sql/<base>/`, con
  archivos `NNNN_nombre.sql`, y se embeben en el binario con `include_str!`. No
  se copian a otro sitio ni se mantienen a mano en otra parte.

## Algoritmo de migración

La versión de la base está en `PRAGMA user_version`. Para abrir una base:

1. Listar los archivos de la carpeta. Cada nombre debe cumplir
   `^\d{4}_[a-z0-9_]+\.sql$` y los números deben ser 0001, 0002… sin huecos; si
   no, es un error de empaquetado.
2. Leer `user_version` (`current`) y tomar el número más alto (`latest`).
3. Si `current > latest`, **rechazar**: la base la escribió un agente más nuevo y
   no se toca.
4. Si `current = 0` y la base ya tiene tablas, es una base creada antes del
   versionado: **adoptarla** (siguiente sección).
5. Para cada archivo con número mayor que `current`, en orden, ejecutar en una
   sola transacción: el contenido del archivo y `PRAGMA user_version = N`. Si algo
   falla, deshacer esa transacción, dejar la versión anterior y devolver error.
6. Resultado: la base queda en `latest`. Abrir una base ya al día no cambia nada.

### Adopción de bases heredadas

El baseline `0001` usa `CREATE TABLE IF NOT EXISTS`, así que no pisa tablas
existentes. Pero una base antigua puede carecer de columnas que el baseline ya
declara (a la base real del autor le faltan `request_type`, `cached_tokens`,
`input_tokens` y `output_tokens` en `calls`). Para adoptarla:

1. Aplicar **sólo el archivo `0001`** a una base temporal en memoria.
2. Para cada tabla que exista en ambas, y para cada columna de la temporal que
   falte en la real, ejecutar `ALTER TABLE … ADD COLUMN` con el tipo, el
   `NOT NULL` y el `DEFAULT` que declara la temporal.
3. Si la columna que falta es clave primaria, o es `NOT NULL` sin valor por
   defecto, no se puede añadir: devolver error.
4. Seguir con el paso 5 del algoritmo anterior.

Las columnas esperadas se leen del propio `0001`; no existe una segunda lista.

## Esquema vigente

Se genera con `describe_schema()` (`source/backend/rust/asn/src/database.rs`)
aplicando las migraciones a una base vacía: tablas, columnas, tipos, `NOT NULL`,
`DEFAULT`, claves primarias, restricciones `UNIQUE`, vistas e índices. La prueba
`the_schema_matches_what_the_contract_publishes` falla si este bloque y los
`.sql` dejan de coincidir; al añadir una migración, copia aquí el valor `left`
que muestra esa prueba.

### `memory`

<!-- schema:memory:begin -->
```text
user_version = 1
table calls
  id INTEGER PRIMARY KEY
  timestamp TEXT NOT NULL
  model TEXT
  endpoint TEXT
  elapsed_ms REAL NOT NULL
  success INTEGER NOT NULL
  error_type TEXT
  status_code INTEGER
  finish_reason TEXT
  request_type TEXT NOT NULL DEFAULT 'chat'
  cached_tokens INTEGER
  input_tokens INTEGER
  output_tokens INTEGER
table metadata
  key TEXT PRIMARY KEY
  value TEXT NOT NULL
table turns
  id INTEGER PRIMARY KEY
  timestamp TEXT NOT NULL
  session_id TEXT
  initiative TEXT NOT NULL
  user_message TEXT NOT NULL
  assistant_message TEXT NOT NULL
  source_hash TEXT
  UNIQUE (source_hash)
```
<!-- schema:memory:end -->

### `index`

<!-- schema:index:begin -->
```text
user_version = 3
table chunks
  id INTEGER PRIMARY KEY
  parent_id INTEGER
  level TEXT NOT NULL
  doc_path TEXT NOT NULL
  doc_id TEXT
  kind TEXT NOT NULL
  heading TEXT NOT NULL
  position INTEGER NOT NULL
  text TEXT NOT NULL
  text_hash TEXT NOT NULL
virtual CREATE VIRTUAL TABLE chunks_fts USING fts5( heading, text, content = 'paragraphs', content_rowid = 'id', tokenize = 'unicode61 remove_diacritics 2' )
table decisions
  id TEXT PRIMARY KEY
  title TEXT
  status TEXT
  path TEXT NOT NULL
table embeddings
  text_hash TEXT NOT NULL PRIMARY KEY
  fingerprint TEXT NOT NULL PRIMARY KEY
  dimension INTEGER NOT NULL
  vector BLOB NOT NULL
table links
  source TEXT NOT NULL PRIMARY KEY
  target TEXT NOT NULL PRIMARY KEY
  relation TEXT NOT NULL PRIMARY KEY
table meta
  key TEXT PRIMARY KEY
  value TEXT NOT NULL
table specs
  id TEXT PRIMARY KEY
  initiative TEXT NOT NULL
  state TEXT
  owner TEXT
  created_at TEXT
  updated_at TEXT
  path TEXT NOT NULL
table task_dependencies
  task_id TEXT NOT NULL PRIMARY KEY
  depends_on TEXT NOT NULL PRIMARY KEY
table task_files
  task_id TEXT NOT NULL PRIMARY KEY
  path TEXT NOT NULL PRIMARY KEY
table tasks
  id TEXT PRIMARY KEY
  initiative TEXT NOT NULL
  spec_id TEXT
  title TEXT NOT NULL
  state TEXT NOT NULL
  priority TEXT
  owner TEXT
  source TEXT NOT NULL
view dangling_dependencies
view dangling_links
view paragraphs
view ready_tasks
index chunks_by_hash ON chunks
index chunks_by_level ON chunks
index chunks_by_parent ON chunks
index dependencies_by_target ON task_dependencies
index task_files_by_path ON task_files
index tasks_by_initiative ON tasks
```
<!-- schema:index:end -->

## Fuera del control de `user_version`

`memory.sqlite3` también contiene tablas virtuales `memory_vectors_<huella>`
(`vec0`, de la extensión `sqlite-vec`), una por perfil de embeddings, e
`index.sqlite3` contiene `chunk_vectors_<nivel>_<huella>` (nivel `document`,
`heading` o `paragraph`; columna de metadatos `parent_id`), rellenadas desde la
tabla `embeddings` después de cada `asn index build`. Las crea el
agente en ejecución, no los archivos `.sql`, y la extensión es opcional: sin ella
el historial funciona igual. Una implementación en Rust que no cargue
`sqlite-vec` debe ignorar esas tablas sin borrarlas. Las claves de `metadata`
(marcadores de migración, huellas probadas, estado del índice vectorial) se
describen en [Memoria e historial en SQLite](history-and-sqlite.md).

## Reglas del índice del proyecto

- No es fuente de verdad: los Markdown de `spec-native/` mandan.
- Se reconstruye entero, nunca se actualiza parcialmente: se construye en un
  archivo temporal (`index.sqlite3.building`) y se reemplaza con un renombrado
  atómico al terminar. Si la construcción falla, el índice anterior queda intacto.
- La única excepción es la caché `embeddings` (`text_hash`, huella del perfil,
  dimensión y vector en `float32` little-endian): se copia del índice anterior al
  nuevo antes del renombrado, de modo que un fragmento sin cambios no se vuelve a
  enviar al endpoint. Tras vectorizar se borran de la caché las filas de ese perfil
  que ya no usa ningún fragmento; las de otros perfiles se conservan.
- Se alimenta de `export_index(detailed=true)` del MCP de SpecNative, no de
  parsear los Markdown otra vez. Si el MCP no devuelve `tasks`, se indexa lo
  disponible y se avisa.
- `meta.source_hash` es el SHA-256 del JSON exportado, serializado con claves
  ordenadas y sin escapar caracteres no ASCII; sirve para saber si el índice está
  al día.
