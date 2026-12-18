# SPEC.md

```toml
artifact_type = "spec"
id            = "SPEC-0004"
state         = "active"
owner         = "rafex"
created_at    = "2026-12-16"
updated_at    = "2026-12-16"
replaces      = "none"
related_tasks = ["TASK-BUSQUEDA-SEMANT-0001", "TASK-BUSQUEDA-SEMANT-0002", "TASK-BUSQUEDA-SEMANT-0003", "TASK-BUSQUEDA-SEMANT-0004", "TASK-BUSQUEDA-SEMANT-0005", "TASK-BUSQUEDA-SEMANT-0006"]
related_decisions = ["DEC-0004", "DEC-0005", "DEC-0003", "DEC-0011"]
artifacts     = ["source/backend/rust/asn/src/vectors.rs", "source/backend/rust/asn/src/history_vectors.rs", "source/backend/rust/asn/src/project_index.rs", "source/backend/rust/asn/resources/sql/index/", "docs/sqlite-contract.md"]
validation    = ["make check", "specnative validate"]
```

## Resumen

Buscar en los documentos de `spec-native/` por significado y por palabras desde
`index.sqlite3`, devolviendo los pocos fragmentos relevantes en lugar de
documentos completos. Usa `sqlite-vec` para los vectores y FTS5 para las
palabras, ambos dentro del mismo archivo SQLite.

## Problema

- El agente abre specs, tareas y decisiones completas para encontrar lo
  relevante. SPEC-0002 midió que eso es la mayor parte del costo de contexto.
- El índice del proyecto (SPEC-0003) responde preguntas estructurales (qué
  depende de qué) pero no encuentra «dónde se habla de X».
- Hoy el corpus es pequeño (3 specs, 45 tareas, 3 decisiones). No está probado
  que la búsqueda vectorial mejore sobre la de palabras a esa escala.
- La memoria ya usa `sqlite-vec`, con sus primitivas mezcladas con la tabla
  `turns`; reutilizarlas sin copiarlas exige extraerlas.

## Requisitos funcionales

- **RF-1.** Las primitivas vectoriales compartidas (huella del perfil, nombre de
  tabla, serialización, carga de la extensión, creación de tabla y consulta KNN)
  viven en un solo módulo que usan la memoria y el índice (CONV-0001).
- **RF-2.** `index.sqlite3` guarda cada documento en tres niveles enlazados:
  el **documento**, sus **títulos** (secciones) y los **párrafos** de cada título.
  Cada nivel tiene ruta, encabezado, texto, hash del texto y su padre. Un índice
  FTS5 cubre los párrafos.
- **RF-3.** `asn index search "<consulta>"` devuelve los fragmentos mejor
  clasificados con ruta y encabezado. Sin embeddings configurados funciona sólo
  con FTS5.
- **RF-4.** Con un perfil de embeddings probado, los tres niveles se vectorizan en
  una tabla `vec0` por nivel y huella. Los embeddings se guardan en una caché por
  hash de texto y huella, de modo que reconstruir el índice sólo calcula los
  fragmentos nuevos o modificados.
- **RF-5.** Con embeddings, la búsqueda por omisión es híbrida (DEC-0011): los
  párrafos por palabras y por significado, fusionados por rangos recíprocos. La
  estrategia jerárquica de DEC-0005 (documento, luego título dentro de los
  documentos elegidos y por último párrafo dentro de esos títulos) y la plana
  quedan como modos explícitos. Devuelve párrafos con su ruta y su título.
- **RF-6.** Un conjunto de consultas con la respuesta esperada mide FTS5, un
  fragmento plano por sección y la estrategia jerárquica, y esa medición decide
  qué se activa por defecto.
- **RF-7.** El contrato SQLite documenta FTS5, la tabla `vec0`, la caché de
  embeddings y el formato del vector (float32 little-endian).

## Requisitos no funcionales

- **RNF-1.** Sin embeddings configurados nada cambia ni se llama a ningún endpoint.
- **RNF-2.** Una falla del endpoint de embeddings nunca impide construir el
  índice ni buscar por palabras: degrada con aviso.
- **RNF-3.** Reconstruir el índice sin cambios en los documentos no llama al
  endpoint de embeddings.
- **RNF-4.** El texto de los documentos sólo sale hacia el endpoint de
  embeddings que el usuario configuró y probó.

## Criterios de aceptación

- Given una consulta con palabras de un documento, When se ejecuta `asn index
  search`, Then el fragmento correcto aparece entre los primeros resultados sin
  configurar embeddings.
- Given un índice con embeddings, When se reconstruye sin cambios, Then el
  endpoint recibe 0 peticiones.
- Given un documento modificado, When se reconstruye, Then sólo se vectorizan sus
  fragmentos cambiados.
- Given una consulta sobre un tema que sólo trata una sección de un documento,
  When se busca con embeddings, Then el resultado indica el documento, el título
  y el párrafo, y los tres existen en el índice enlazados por su padre.
- Given un endpoint de embeddings caído, When se construye el índice, Then el
  índice queda construido y la búsqueda por palabras funciona, con un aviso.
- Given el conjunto de evaluación, When se miden FTS5, el fragmento plano y la
  estrategia jerárquica, Then el informe muestra la tasa de acierto de cada una y
  la decisión de activar o no.

## Fuera de alcance

- Cambiar la memoria de conversaciones ni su worker de reindexado.
- Índices aproximados (ANN) o motores vectoriales distintos de `sqlite-vec`.
- Exponer la búsqueda como herramienta del modelo (se decide tras medir).
