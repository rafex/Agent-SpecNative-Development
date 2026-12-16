# TASKS.md

```toml
artifact_type = "task_file"
initiative = "base-sqlite"
spec_id = "SPEC-0003"
owner = "rafex"
state = "todo"
```

## Tareas

### TASK-BASE-SQLITE-0001 - Esquema SQL compartido y migrador por user_version

```toml
id = "TASK-BASE-SQLITE-0001"
title = "Esquema SQL compartido y migrador por user_version"
state = "done"
priority = "p0"
owner = "rafex"
labels = ["sqlite", "rust"]
dependencies = []
expected_files = ["pilot/src/specnative_pilot/database.py", "pilot/src/specnative_pilot/resources/sql/memory/0001_memory.sql", "pilot/pyproject.toml", "pilot/tests/test_database.py"]
close_criteria = "Un migrador aplica archivos .sql numerados con PRAGMA user_version, adopta bases heredadas añadiendo sólo las columnas que faltan (tomadas del esquema base) y está cubierto por pruebas con una base nueva, una heredada y una ya migrada."
validation = ["pytest -q pilot/tests/test_database.py"]
completion_evidence = ["Commit b3c07d6 (feat/contexto-eficiente): pilot/src/specnative_pilot/database.py (migrate, migration_files, schema_directory, MigrationError), resources/sql/memory/0001_memory.sql y pyproject con resources/**/*.sql. pilot/tests/test_database.py: 11 pruebas (base nueva, migrar dos veces, base heredada conserva filas y gana columnas, heredada adoptada == nueva, base de un agente mas nuevo rechazada, migraciones en orden y una sola vez, rollback ante fallo, huecos y nombres invalidos, columna sin default no adoptable). El wheel (uv build) contiene resources/sql/memory/0001_memory.sql. check_duplication.py src: sin funciones duplicadas."]
```

Módulo `database.py` con `migrate(connection, directory)`. Los `.sql` van como
datos del paquete (`resources/**/*.sql`). La adopción de bases heredadas deriva
las columnas esperadas aplicando el esquema base a una base en memoria, de modo
que no hay una segunda lista de columnas que mantener.

### TASK-BASE-SQLITE-0002 - Memoria del agente sobre el migrador

```toml
id = "TASK-BASE-SQLITE-0002"
title = "Memoria del agente sobre el migrador"
state = "done"
priority = "p0"
owner = "rafex"
labels = ["sqlite"]
dependencies = ["TASK-BASE-SQLITE-0001"]
expected_files = ["pilot/src/specnative_pilot/history.py", "pilot/tests/test_history.py"]
close_criteria = "history.py no tiene CREATE TABLE ni ALTER TABLE propios; una copia de la base real del autor conserva sus 26 llamadas, gana las columnas faltantes y queda en user_version 1."
validation = ["pytest -q pilot/tests"]
completion_evidence = ["Commit b3c07d6: history.py llama a migrate(connection, schema_directory('memory')) y ya no contiene CREATE TABLE ni ALTER TABLE (lo vigila test_history_leaves_no_schema_of_its_own). Sobre una copia de la base real del autor (user_version 0, 26 llamadas, 9 columnas en calls): queda en user_version 1, conserva las 26 llamadas, calls tiene 13 columnas y request_type vale chat en las filas viejas; la base original no se modifico (cmp). pytest -q pilot/tests: 158 passed."]
```

Sustituir el `executescript` y el bucle de `ALTER TABLE` de `history.py` por una
llamada al migrador. Probar con una copia de la base heredada real.

### TASK-BASE-SQLITE-0003 - export_index del framework con tareas y decisiones

```toml
id = "TASK-BASE-SQLITE-0003"
title = "export_index del framework con tareas y decisiones"
state = "done"
priority = "p1"
owner = "rafex"
labels = ["framework"]
dependencies = []
expected_files = ["../SpecNative-Development/tools/specnative_mcp.py", "../SpecNative-Development/tests/test_export_index.py"]
close_criteria = "export_index() conserva sus claves actuales y añade tasks (con initiative, source y dependencies) y decisions (con id, status y _path), reutilizando _task_records y el lector de decisiones existentes, con pruebas."
validation = ["python3 -m unittest tests.test_export_index"]
completion_evidence = ["Framework (SpecNative-Development, rama feat/contexto-por-niveles), commit 774dd99: export_index(detailed=False). Por defecto la salida no cambia (specs y task_files, ~950 tokens en el repo del agente). Con detailed=True añade tasks (id, title, state, priority, owner, labels, dependencies, expected_files, initiative, source; sin close_criteria, validation ni completion_evidence) reutilizando _task_records, y decisions reutilizando _decision_files; no hay parser nuevo. Medido en el repo del agente: ~6900 tokens detallado, ~10000 con los campos largos, por eso se omiten. tests/test_export_index.py: 6 pruebas (salida por defecto intacta, claves existentes, tareas con initiative/source/dependencias, campos largos omitidos, decisiones, repo vacio). unittest discover: Ran 115 tests, OK; validate, sync_agent_commands --check, check_duplication y py_compile correctos. README, MCP.md y docs/ai actualizados. DESVIACION: lo anunciado era que export_index añadiera tasks siempre; se hizo opt-in para que un modelo que la llame no pague 12000 tokens de golpe."]
```

Cambio aditivo en el framework: quien ya consume `specs` y `task_files` no ve
diferencia. No se escribe un parser nuevo.

### TASK-BASE-SQLITE-0004 - Índice del proyecto y comando asn index

```toml
id = "TASK-BASE-SQLITE-0004"
title = "Índice del proyecto y comando asn index"
state = "done"
priority = "p1"
owner = "rafex"
labels = ["sqlite", "indice"]
dependencies = ["TASK-BASE-SQLITE-0001", "TASK-BASE-SQLITE-0003"]
expected_files = ["pilot/src/specnative_pilot/project_index.py", "pilot/src/specnative_pilot/resources/sql/index/0001_index.sql", "pilot/src/specnative_pilot/cli.py", "pilot/tests/test_project_index.py"]
close_criteria = "asn index build reconstruye .specnative/agent/index.sqlite3 de forma atómica a partir de export_index, asn index status informa si está al día, y con un MCP sin tasks indexa lo disponible y avisa."
validation = ["pytest -q pilot/tests/test_project_index.py", "asn index build --repo ."]
completion_evidence = ["Commit cbc48b6 (agente, feat/contexto-eficiente): project_index.py (build, is_current, fetch_source, mcp_export), resources/sql/index/0001_index.sql (specs, tasks, task_dependencies, task_files, decisions, links, meta y vistas ready_tasks, dangling_dependencies, dangling_links), asn index build|status en cli.py y database_path() como unico lugar de la ruta de las bases (sustituye 4 copias). tests/test_project_index.py: 16 pruebas (permisos, version, trazabilidad, vistas, reconstruccion, build fallido conserva el indice anterior, degradacion ante MCP sin detailed, estado, CLI, 1000 tareas < 2 s). pytest -q pilot/tests: 174 passed; check_duplication src: sin duplicados. Prueba real con el MCP del framework (--mcp-python/--mcp-script): 3 specs, 45 tareas, 29 dependencias, 3 decisiones, 0 dependencias rotas; ready 5, done 33, in_progress 2 y blocked 1 coinciden con specnative board. Con el MCP actual del agente (fork) indexa las specs y avisa. El comando completo tarda ~8 s por el arranque del MCP; RNF-2 se acotó a la construccion."]
```

El índice se construye en un archivo temporal y se renombra al terminar, así una
interrupción no deja nada a medias. Las tablas guardan specs, tareas,
dependencias, decisiones y vínculos, más el hash de la fuente para saber si está
al día.

### TASK-BASE-SQLITE-0005 - Contrato para el agente en Rust

```toml
id = "TASK-BASE-SQLITE-0005"
title = "Contrato para el agente en Rust"
state = "done"
priority = "p2"
owner = "rafex"
labels = ["rust", "docs"]
dependencies = ["TASK-BASE-SQLITE-0002", "TASK-BASE-SQLITE-0004"]
expected_files = ["docs/sqlite-contract.md", "docs/history-and-sqlite.md", "pilot/tests/test_sqlite_contract.py"]
close_criteria = "docs/sqlite-contract.md describe ubicación y permisos, el algoritmo del migrador, la regla de adopción y las tablas de ambas bases; una prueba falla si el contrato y los .sql dejan de coincidir."
validation = ["pytest -q pilot/tests/test_sqlite_contract.py"]
completion_evidence = ["Commit 54da903 (agente): docs/sqlite-contract.md (bases y ubicacion, permisos, algoritmo de migracion por user_version, adopcion de bases heredadas, esquema vigente de memory e index, tablas sqlite-vec fuera de user_version, reglas del indice) y database.describe_schema(), que genera el listado publicado. pilot/tests/test_sqlite_contract.py: 6 pruebas; falla si el contrato y los .sql divergen. Comprobado que muerde: cambiar output_tokens a TEXT en 0001_memory.sql hizo fallar la prueba con el mensaje de regenerar, y al restaurarlo paso. pytest -q pilot/tests: 180 passed; check_duplication src: sin duplicados."]
```

Documento para quien escriba el agente en Rust, y una prueba que impide que el
documento y los `.sql` diverjan.
