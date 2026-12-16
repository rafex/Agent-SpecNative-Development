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
state = "todo"
priority = "p0"
owner = "rafex"
labels = ["fts5", "indice"]
dependencies = []
expected_files = ["pilot/src/specnative_pilot/resources/sql/index/0002_search.sql", "pilot/src/specnative_pilot/project_index.py", "pilot/src/specnative_pilot/chunks.py", "pilot/src/specnative_pilot/cli.py", "pilot/tests/test_chunks.py", "pilot/tests/test_project_search.py"]
close_criteria = "El índice guarda un fragmento por sección de cada documento con ruta, encabezado, texto y hash; asn index search devuelve los mejores fragmentos por FTS5 sin embeddings; la migración 0002 adopta un índice 0001 existente."
validation = ["pytest -q pilot/tests/test_chunks.py pilot/tests/test_project_search.py", "asn index search --repo . 'dependencias de tareas'"]
```

Los fragmentos se cortan por encabezado Markdown. Las rutas salen del
`export_index`; sólo se leen los archivos que el MCP declaró.

### TASK-BUSQUEDA-SEMANT-0003 - Conjunto de evaluación y línea base de FTS5

```toml
id = "TASK-BUSQUEDA-SEMANT-0003"
title = "Conjunto de evaluación y línea base de FTS5"
state = "todo"
priority = "p1"
owner = "rafex"
labels = ["medicion"]
dependencies = ["TASK-BUSQUEDA-SEMANT-0002"]
expected_files = ["pilot/tests/search_eval/queries.json", "pilot/src/specnative_pilot/search_eval.py", "pilot/tests/test_search_eval.py"]
close_criteria = "Hay al menos 20 consultas con el fragmento esperado, redactadas sin copiar el texto del documento, y un comando que informa acierto en el primer resultado y entre los 5 primeros para FTS5; la cifra queda registrada como evidencia."
validation = ["pytest -q pilot/tests/test_search_eval.py"]
```

Mide antes de construir los vectores: si FTS5 ya acierta casi todo a esta
escala, los vectores se aplazan y queda registrado por qué.

### TASK-BUSQUEDA-SEMANT-0004 - Vectores en el índice con caché de embeddings

```toml
id = "TASK-BUSQUEDA-SEMANT-0004"
title = "Vectores en el índice con caché de embeddings"
state = "todo"
priority = "p1"
owner = "rafex"
labels = ["sqlite-vec", "indice"]
dependencies = ["TASK-BUSQUEDA-SEMANT-0001", "TASK-BUSQUEDA-SEMANT-0002"]
expected_files = ["pilot/src/specnative_pilot/resources/sql/index/0003_embeddings.sql", "pilot/src/specnative_pilot/project_index.py", "pilot/src/specnative_pilot/project_search.py", "pilot/tests/test_project_vectors.py"]
close_criteria = "Con un perfil de embeddings probado, build vectoriza los fragmentos en una tabla vec0 por huella usando una caché por hash y huella; reconstruir sin cambios hace 0 peticiones; un documento modificado vectoriza sólo sus fragmentos; un endpoint caído deja el índice construido con aviso; search fusiona FTS5 y KNN."
validation = ["pytest -q pilot/tests/test_project_vectors.py"]
```

La caché es una tabla normal (`embeddings`: hash, huella, vector) que sobrevive a
la reconstrucción atómica; la tabla `vec0` se rellena desde ella.

### TASK-BUSQUEDA-SEMANT-0005 - Medir el híbrido y decidir el valor por defecto

```toml
id = "TASK-BUSQUEDA-SEMANT-0005"
title = "Medir el híbrido y decidir el valor por defecto"
state = "todo"
priority = "p1"
owner = "rafex"
labels = ["medicion"]
dependencies = ["TASK-BUSQUEDA-SEMANT-0003", "TASK-BUSQUEDA-SEMANT-0004"]
expected_files = ["docs/semantic-search.md"]
close_criteria = "Con el mismo conjunto de consultas se informa acierto de FTS5 y del híbrido con un modelo de embeddings real, y se registra la decisión de activar o no el híbrido por defecto con las cifras."
validation = ["asn index eval --repo ."]
```

Requiere un endpoint de embeddings real y el consentimiento del usuario para
enviarle el texto de los documentos.

### TASK-BUSQUEDA-SEMANT-0006 - Contrato SQLite con FTS5 y vectores

```toml
id = "TASK-BUSQUEDA-SEMANT-0006"
title = "Contrato SQLite con FTS5 y vectores"
state = "todo"
priority = "p2"
owner = "rafex"
labels = ["rust", "docs"]
dependencies = ["TASK-BUSQUEDA-SEMANT-0004"]
expected_files = ["docs/sqlite-contract.md", "pilot/tests/test_sqlite_contract.py"]
close_criteria = "El contrato documenta FTS5 como requisito, la tabla vec0 por huella fuera de user_version, la caché de embeddings y el formato float32 little-endian, y su esquema publicado sigue coincidiendo con los .sql."
validation = ["pytest -q pilot/tests/test_sqlite_contract.py"]
```
