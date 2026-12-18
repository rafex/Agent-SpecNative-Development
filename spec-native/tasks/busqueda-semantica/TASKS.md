# TASKS.md

```toml
artifact_type = "task_file"
initiative = "busqueda-semantica"
spec_id = "SPEC-0004"
owner = "rafex"
state = "todo"
```

## Tareas

### TASK-BUSQUEDA-SEMANT-0001 - Primitivas vectoriales compartidas

```toml
id = "TASK-BUSQUEDA-SEMANT-0001"
title = "Primitivas vectoriales compartidas"
state = "done"
priority = "p0"
owner = "rafex"
labels = ["sqlite-vec", "refactor"]
dependencies = []
expected_files = ["pilot/src/specnative_pilot/vectors.py", "pilot/src/specnative_pilot/history.py", "pilot/tests/test_vectors.py"]
close_criteria = "vectors.py contiene huella de perfil, nombre de tabla, serialización, existencia de tabla, carga de la extensión, creación de tabla vec0 y consulta KNN; history.py las usa y ya no las define; las pruebas de historial existentes pasan sin cambios y check_duplication no encuentra duplicados."
validation = ["pytest -q pilot/tests", "python3 ../SpecNative-Development/tools/check_duplication.py pilot/src"]
completion_evidence = ["Commit 9b82227 (agente): vectors.py con profile_fingerprint, table_name, serialize, table_exists, import_sqlite_vec, load_extension, create_table y nearest; history.py las usa (alias para _table_exists y embedding_profile_fingerprint) y se quitaron sus imports re y struct. tests/test_vectors.py: 10 pruebas, incluida una que fija la huella con el valor calculado de forma independiente a partir de la formula original en git (2ecbb4a24a9b9fb51d0c) porque ya existen tablas con ese nombre, y otra que impide volver a definir las primitivas en history.py. pytest -q pilot/tests: 190 passed, las de historial sin modificar; check_duplication src: sin duplicados. El worker de reindexado se dejo en history.py a proposito."]
```

Extraer sólo las primitivas, no el worker de reindexado: está atado a `turns` y
tendría un único consumidor. Sin cambio de comportamiento.

### TASK-BUSQUEDA-SEMANT-0002 - Fragmentos y búsqueda por palabras con FTS5

```toml
id = "TASK-BUSQUEDA-SEMANT-0002"
title = "Fragmentos y búsqueda por palabras con FTS5"
state = "done"
priority = "p0"
owner = "rafex"
labels = ["fts5", "indice"]
dependencies = []
expected_files = ["pilot/src/specnative_pilot/resources/sql/index/0002_search.sql", "pilot/src/specnative_pilot/project_index.py", "pilot/src/specnative_pilot/chunks.py", "pilot/src/specnative_pilot/cli.py", "pilot/tests/test_chunks.py", "pilot/tests/test_project_search.py"]
close_criteria = "El índice guarda cada documento en tres niveles enlazados por padre (documento, título, párrafo) con ruta, encabezado, texto y hash; un índice FTS5 cubre los párrafos; asn index search devuelve párrafos con su título y documento sin embeddings; status detecta un cambio en el texto de un documento; la migración 0002 adopta un índice 0001 existente."
validation = ["pytest -q pilot/tests/test_chunks.py pilot/tests/test_project_search.py", "asn index search --repo . 'dependencias de tareas'"]
completion_evidence = ["Commit 135e12e (agente): chunks.py (split_document: documento, titulo y parrafo con padre, bloques de codigo enteros, parrafos mayores de 1500 caracteres cortados por linea), resources/sql/index/0002_search.sql (tabla chunks con level y parent_id, vista paragraphs y FTS5 con contenido externo sobre la vista, tokenizer unicode61 sin diacriticos), project_search.py (consulta FTS5 con cada palabra entre comillas, identificadores con guiones como frase, bm25 con titulo x5, apertura de solo lectura), asn index search --limit en cli.py, y project_index.py con Snapshot cuyo hash incluye el texto de los documentos. describe_schema ignora las tablas sombra de FTS5. tests: test_chunks 14, test_project_search 22, test_project_index ampliado (documento editado sin tocar el export deja el indice desactualizado, documento declarado inexistente se avisa, ruta fuera del repositorio nunca se lee). pytest -q pilot/tests: 228 passed; check_duplication src: sin duplicados; el contrato SQLite se regenero y su prueba pasa. Sobre este repositorio con el MCP del framework: 344 fragmentos (13 documentos, 110 titulos, 221 parrafos), 0 huerfanos, maximo 1500 caracteres, 290 hashes distintos (16% menos vectores por la cache). Consultas reales devuelven el parrafo correcto con documento y titulo. HALLAZGO: las palabras vacias (entre, que, el) aportan coincidencias de relleno; no se filtraron a ojo, queda para que TASK-BUSQUEDA-SEMANT-0003 lo mida. LIMITE: sólo se indexan specs, archivos de tareas y decisiones, que son lo que export_index declara; ARCHITECTURE, CONVENTIONS y PRODUCT no estan."]
```

Modelo de datos de la estrategia jerárquica (DEC-0005): una tabla `chunks` con
`level` (`document`, `heading`, `paragraph`) y `parent_id`. Las rutas salen del
`export_index`; sólo se leen los archivos que el MCP declaró. El hash del índice
incluye el texto de los documentos, no sólo el export.

### TASK-BUSQUEDA-SEMANT-0003 - Conjunto de evaluación y línea base de FTS5

```toml
id = "TASK-BUSQUEDA-SEMANT-0003"
title = "Conjunto de evaluación y línea base de FTS5"
state = "done"
priority = "p1"
owner = "rafex"
labels = ["medicion"]
dependencies = ["TASK-BUSQUEDA-SEMANT-0002"]
expected_files = ["pilot/tests/search_eval/queries.json", "pilot/src/specnative_pilot/search_eval.py", "pilot/tests/test_search_eval.py"]
close_criteria = "Hay al menos 20 consultas con el fragmento esperado, redactadas sin copiar el texto del documento, y un comando que informa acierto en el primer resultado y entre los 5 primeros para FTS5; la cifra queda registrada como evidencia."
validation = ["pytest -q pilot/tests/test_search_eval.py"]
completion_evidence = ["Port a Rust (el piloto se retiró, DEC-0009): resources/search_eval/queries.json en el crate con 26 consultas, cada una con sus fragmentos válidos (documento y, opcionalmente, prefijo de la ruta de títulos); src/search_eval.rs calcula el puesto del primer acierto, acierto@1, acierto@5 y MRR@5; asn index eval <consultas.json> --repo . lo informa junto con las consultas que fallaron. tests/search_eval_set.rs exige al menos 20 consultas, que cada fragmento esperado exista en spec-native/ y que ninguna consulta comparta cuatro palabras seguidas con su documento esperado (una se reescribió por eso); 4 pruebas unitarias del cálculo y una de la CLI. make ci pasa con 288 pruebas. Línea base FTS5 (índice reconstruido el 2026-12-17: 464 fragmentos, 4 specs, 66 tareas, 10 decisiones): acierto en el primer resultado 11/26 (42 %), entre los 5 primeros 18/26 (69 %), MRR@5 0,529. Las 8 consultas que FTS5 no encuentra entre las 5 primeras son de vocabulario distinto (p. ej. «implementación en Python» frente a «piloto», «código inseguro» frente a «unsafe», «modelo de vectores» frente a «embeddings»): FTS5 no basta a esta escala y los vectores (TASK-BUSQUEDA-SEMANT-0004) siguen justificados."]
```

Mide antes de construir los vectores: si FTS5 ya acierta casi todo a esta
escala, los vectores se aplazan y queda registrado por qué.

### TASK-BUSQUEDA-SEMANT-0004 - Vectores en el índice con caché de embeddings

```toml
id = "TASK-BUSQUEDA-SEMANT-0004"
title = "Vectores jerárquicos en el índice con caché de embeddings"
state = "done"
priority = "p1"
owner = "rafex"
labels = ["sqlite-vec", "indice"]
dependencies = ["TASK-BUSQUEDA-SEMANT-0001", "TASK-BUSQUEDA-SEMANT-0002"]
expected_files = ["pilot/src/specnative_pilot/resources/sql/index/0003_embeddings.sql", "pilot/src/specnative_pilot/project_index.py", "pilot/src/specnative_pilot/project_search.py", "pilot/tests/test_project_vectors.py"]
close_criteria = "Con un perfil de embeddings probado, build vectoriza documento, títulos y párrafos en una tabla vec0 por nivel y huella usando una caché por hash y huella; reconstruir sin cambios hace 0 peticiones; un documento modificado vectoriza sólo sus fragmentos cambiados; un endpoint caído deja el índice construido con aviso; search recorre documento, título y párrafo y devuelve párrafos con su título y documento."
validation = ["pytest -q pilot/tests/test_project_vectors.py"]
completion_evidence = ["Port a Rust (el piloto se retiró): resources/sql/index/0003_embeddings.sql (caché embeddings: text_hash, fingerprint, dimension, vector); project_index::build copia la caché del índice anterior antes del renombrado atómico; src/project_vectors.rs vectoriza «título + texto» de cada fragmento (la misma entrada que cubre text_hash), rellena una tabla vec0 por nivel y huella (chunk_vectors_<nivel>_<huella>, metadato parent_id) y busca documento → títulos de esos documentos → párrafos de esos títulos, o sólo párrafos. sqlite-vec 0.1.9 admite filtros = e IN sobre columnas de metadatos (comprobado), así que cada paso se restringe dentro del KNN. asn index build vectoriza si hay perfil probado; asn index search/eval aceptan --mode words|meaning|meaning-flat; nuevo [agent].embedding_query_prefix para modelos que esperan una instrucción en la consulta. tests/project_vectors.rs (5, embedder falso): cada fragmento se vectoriza una vez y reconstruir sin cambios hace 0 peticiones; un documento editado envía sólo sus fragmentos nuevos; un endpoint caído deja la búsqueda por palabras, rechaza la de significado y el siguiente intento continúa desde la caché; el recorrido devuelve el párrafo correcto con su título y documento; otro perfil no ve estos vectores. make ci (Podman) pasa con 293 pruebas; docs/sqlite-contract.md regenerado. Real, con llama.cpp local (Qwen3-Embedding-0.6B Q8_0, SHA-256 verificado, --embedding --pooling last, CPU) sobre este repositorio: primer build 465 vectores de dimensión 1024 con 391 peticiones en 27 min 32 s; segundo build sin cambios 0 peticiones y 391 de la caché en 3,9 s. Medición inicial con el conjunto de la 0003 (26 consultas): palabras 42 % / 69 % / MRR 0,529; significado jerárquico 50 % / 69 % / 0,596; significado sólo párrafos 50 % / 81 % / 0,641 (acierto@1 / acierto@5 / MRR@5). La comparación con el híbrido y la elección del valor por omisión quedan para TASK-BUSQUEDA-SEMANT-0005."]
```

La caché es una tabla normal (`embeddings`: hash, huella, vector) que sobrevive a
la reconstrucción atómica; las tablas `vec0` se rellenan desde ella.

Recorrido de DEC-0005: KNN sobre los documentos, luego KNN sobre los títulos de
los documentos elegidos y luego sobre los párrafos de esos títulos. Antes de
fijar cómo se restringe cada paso (filtro de `vec0` o filtrado posterior por
padre), se prueba cuál admite la versión instalada de `sqlite-vec`.
Los tres niveles multiplican el número de vectores, por lo que la caché por hash
es parte del diseño y no una optimización.

### TASK-BUSQUEDA-SEMANT-0005 - Medir el híbrido y decidir el valor por defecto

```toml
id = "TASK-BUSQUEDA-SEMANT-0005"
title = "Medir la estrategia jerárquica y decidir el valor por defecto"
state = "done"
priority = "p1"
owner = "rafex"
labels = ["medicion"]
dependencies = ["TASK-BUSQUEDA-SEMANT-0003", "TASK-BUSQUEDA-SEMANT-0004"]
expected_files = ["docs/semantic-search.md"]
close_criteria = "Con el mismo conjunto de consultas se informa el acierto de FTS5, de un fragmento plano por sección y de la estrategia jerárquica documento, título y párrafo con un modelo de embeddings real, incluida al menos una variante del texto que representa al documento, y se registra la decisión de activar o no cada una por defecto con las cifras."
validation = ["asn index eval --repo ."]
completion_evidence = ["docs/semantic-search.md: con las 26 consultas de la 0003, Qwen3-Embedding-0.6B Q8_0 en llama.cpp local y el índice de este repositorio (467 fragmentos), acierto@1 / acierto@5 / MRR@5: FTS5 11/19/0,542; plano por párrafos 11–12/21/0,593–0,612; un fragmento plano por sección 14/21/0,651; jerárquica con el documento representado por título y esquema 13/18/0,596 (4 docs, 8 títulos) y 12/21/0,615 (8/16); variantes del texto del documento: comienzo del texto 10/11/0,404 y centroide de sus párrafos 13/18/0,596 (4/8) y 13/20/0,622 (8/16); híbrida RRF palabras + párrafos 14–15/21–22/0,642–0,657. Los rangos son la diferencia entre asn index eval (vec0) y el script exacto en memoria por empates de párrafos repetidos. Decisión DEC-0011 (reemplaza a DEC-0005): sin --mode, asn index search y eval usan la híbrida (RRF k = 60, 50 candidatos por lista) si hay vectores de un perfil validado y, si no o si el endpoint falla, palabras con aviso; jerárquica y plana quedan como modos explícitos; no se adopta el peso ajustado de «párrafo + 0,5·sección». SPEC-0004 RF-5 actualizado. Código: project_vectors::search_hybrid, fuse, has_vectors; project_search::search_ids; SearchMode::Hybrid y modo automático en memory_commands. Pruebas: fusión (unitaria) y búsqueda híbrida con embedder falso en tests/project_vectors.rs; make ci (Podman) y make check en el host pasan con 297 pruebas. Real: asn index eval sin --mode → «Búsqueda híbrida…» 15/26, 21/26, MRR@5 0,657; sin perfil → palabras; con perfil no validado → palabras y aviso. Script reproducible en source/backend/rust/asn/resources/search_eval/strategies.py."]
```

Requiere un endpoint de embeddings real y el consentimiento del usuario para
enviarle el texto de los documentos. La estrategia jerárquica es nueva y propia
del proyecto: esta medición es lo que dirá si supera al fragmento plano, y con
qué margen.

### TASK-BUSQUEDA-SEMANT-0006 - Contrato SQLite con FTS5 y vectores

```toml
id = "TASK-BUSQUEDA-SEMANT-0006"
title = "Contrato SQLite con FTS5 y vectores"
state = "done"
priority = "p2"
owner = "rafex"
labels = ["rust", "docs"]
dependencies = ["TASK-BUSQUEDA-SEMANT-0004"]
expected_files = ["docs/sqlite-contract.md", "source/backend/rust/asn/src/database.rs"]
close_criteria = "El contrato documenta FTS5 como requisito, los tres niveles y su padre, las tablas vec0 por nivel y huella fuera de user_version, la caché de embeddings y el formato float32 little-endian, y su esquema publicado sigue coincidiendo con los .sql."
validation = ["cargo test --manifest-path source/backend/rust/asn/Cargo.toml --lib the_schema_matches_what_the_contract_publishes"]
completion_evidence = ["docs/sqlite-contract.md: nueva sección «Búsqueda en el índice: FTS5 y vectores» con FTS5 como requisito (chunks_fts sobre paragraphs, unicode61 remove_diacritics 2, bm25 5/1), los tres niveles de chunks y su parent_id, text_hash = SHA-256 de «heading\\ntext» (lo que se vectoriza), la caché embeddings con vector float32 little-endian sin cabecera y la fórmula de la huella, las tablas chunk_vectors_<nivel>_<huella> (vec0 con parent_id, rowid = id del fragmento) fuera de user_version y las claves vector_* de meta; introducción y sección de tablas fuera de user_version actualizadas a Rust. La validación pytest del piloto retirado (DEC-0009) se sustituye en la tarea por la prueba Rust database::tests::the_schema_matches_what_the_contract_publishes, que pasa con el bloque index regenerado (user_version 3, tabla embeddings). Nueva prueba tests/project_vectors.rs::the_cache_and_the_level_tables_follow_the_published_contract comprueba huella, text_hash, formato del vector, dimensión y, por nivel, rowid/parent_id/número de filas. make ci (Podman) pasa con 298 pruebas."]
```
