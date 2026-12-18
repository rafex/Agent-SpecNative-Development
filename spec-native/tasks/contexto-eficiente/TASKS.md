# TASKS.md

```toml
artifact_type = "task_file"
initiative = "contexto-eficiente"
spec_id = "SPEC-0002"
owner = "rafex"
state = "todo"
```

## Tareas

### TASK-CONTEXTO-EFICIEN-0001 - Medición reproducible de contexto en el framework

> **Update 2026-12-15T20:35:27Z:** Iniciando: se mueve el script de medición de la exploración a tools/ del framework.

```toml
id = "TASK-CONTEXTO-EFICIEN-0001"
title = "Medición reproducible de contexto en el framework"
state = "done"
priority = "p0"
owner = "rafex"
labels = ["medicion"]
dependencies = []
expected_files = ["../SpecNative-Development/tools/measure_context.py", "../SpecNative-Development/tests/test_measure_context.py"]
close_criteria = "Un solo comando reporta tokens estimados de esquema MCP, AGENTS.md y context_snapshot, y sus cifras coinciden con la línea base de SPEC-0002."
validation = ["python3 tools/measure_context.py --repo Template-Project-Agents-AI", "pytest -q tests/test_measure_context.py"]
completion_evidence = ["tools/measure_context.py y tests/test_measure_context.py añadidos al framework. unittest discover (python con mcp): Ran 26 tests, OK; sin mcp la parte pura pasa y la integración se salta (10 tests, skipped=1). Sobre el template reproduce la línea base de SPEC-0002: esquema MCP 6922 tok (33 tools/12 prompts/13 resources), AGENTS.md 2076, context_snapshot 960; sobre el repo del agente con iniciativa 17260 (la línea base decía 17211; +49 por DEC-0002 en DECISIONS.md). Cambios sin commit en SpecNative-Development."]
```

Mover a `tools/` el script de medición hecho en la exploración, con pruebas, y registrar la línea base como evidencia. Sin dependencias nuevas obligatorias: el cliente `mcp` ya es requisito del servidor.

### TASK-CONTEXTO-EFICIEN-0002 - brief() y context_snapshot con presupuesto

> **Update 2026-12-15T20:40:52Z:** Decision de diseno: context_snapshot() compacto por defecto; volcado completo con full=True. Sin checkpoint: la sesion de TASK-0029 sigue activa.

```toml
id = "TASK-CONTEXTO-EFICIEN-0002"
title = "brief() y context_snapshot con presupuesto"
state = "done"
priority = "p0"
owner = "rafex"
labels = ["contexto"]
dependencies = ["TASK-CONTEXTO-EFICIEN-0001"]
expected_files = ["../SpecNative-Development/tools/specnative_mcp.py", "../SpecNative-Development/tests/test_framework.py"]
close_criteria = "brief() pesa <= 400 tokens y context_snapshot con iniciativa pesa <= 4000 tokens por defecto, listando las referencias omitidas; el comportamiento sin argumentos queda documentado."
validation = ["pytest -q tests/test_framework.py", "python3 tools/measure_context.py"]
completion_evidence = ["Framework (SpecNative-Development, sin commit): tools/specnative_mcp.py añade brief() y context_snapshot(initiative, budget_tokens=4000, full=False); full=True conserva el volcado anterior (_full_snapshot). tests/test_context_levels.py: 20 pruebas nuevas; unittest discover: Ran 46 tests, OK; validate del template, sync_agent_commands --check, py_compile y --help correctos. Medido con tools/measure_context.py: context_snapshot(agente-specnative) 17260 -> 3927 tok (meta <=4000); brief() 312 tok en el repo del agente (meta <=400); snapshot sin iniciativa 2605 -> 2490; template 960 -> 843. Costes: el esquema MCP sube 6922 -> 7155 tok (+233, 34 tools) por brief() y la firma nueva, a tratar en TASK-0005; AGENTS.md del template sube 2076 -> 2130 por la fila nueva, a tratar en TASK-0003. Cambio de comportamiento documentado: context_snapshot() sin argumentos ya es compacto (README, MCP.md, AGENTS.md del template, docs/ai). El fork del agente aun no tiene brief(): TASK-0004."]
```

Implementar `brief()` (L0) y `budget_tokens` en `context_snapshot`: priorizar tareas no `done`, resumir lo omitido y listar cómo pedirlo. Decidir y documentar si el snapshot completo pasa a un parámetro explícito.

### TASK-CONTEXTO-EFICIEN-0003 - AGENTS.md mínimo en el template

> **Update 2026-12-15T20:52:48Z:** Reducir AGENTS.md del template a enrutamiento; la tabla de herramientas ya la publica el MCP y vive en .specnative/MCP.md.

```toml
id = "TASK-CONTEXTO-EFICIEN-0003"
title = "AGENTS.md mínimo en el template"
state = "done"
priority = "p1"
owner = "rafex"
labels = ["contexto"]
dependencies = ["TASK-CONTEXTO-EFICIEN-0001"]
expected_files = ["../SpecNative-Development/Template-Project-Agents-AI/AGENTS.md", "../SpecNative-Development/tests/test_framework.py"]
close_criteria = "El AGENTS.md del template pesa <= 700 tokens, no duplica el esquema del MCP y la información movida sigue accesible desde .specnative/MCP.md."
validation = ["python3 tools/measure_context.py", "pytest -q tests/test_framework.py"]
completion_evidence = ["Template-Project-Agents-AI/AGENTS.md reescrito como enrutador (sin tablas de herramientas ni prompts; conserva flujo, reglas, mapa de spec-native/ y los 4 conjuntos de estados). Medido con tools/measure_context.py: AGENTS.md 2130 -> 585 tok (meta <=700; 2076 antes de la fila de brief()). Todo lo retirado sigue documentado en .specnative/MCP.md y SCHEMA.md (comprobado por prueba). tests/test_agents_md.py: 7 pruebas nuevas (tamaño, sin tablas, enlace a MCP.md, cada herramienta nombrada existe en el MCP, orden brief antes de snapshot, estados, contenido movido). unittest discover: Ran 53 tests, OK; validate del template y sync_agent_commands --check correctos. Sin commit. Alcance: solo el template; el AGENTS.md propio del repo del agente (~2076 tok) no se tocó."]
```

Reducir `AGENTS.md` a enrutamiento y reglas esenciales. La tabla de herramientas se elimina porque el MCP ya la publica.

### TASK-CONTEXTO-EFICIEN-0004 - Un solo MCP: el que despliega el framework

> **Update 2026-12-16T00:17:03Z:** Parte del framework hecha en TASK-0007. Bloqueada por TASK-0008 (release publico del framework, requiere autorizacion del usuario): el agente solo puede fijar un tag y digest que ya existan. Nada del agente se ha modificado aun; el fork sigue en uso.

> **Update 2026-12-16T00:14:16Z:** Decisiones tomadas: write tools en el framework tras flag opt-in (B) y copia incluida generada en build desde release fijado con SHA-256 (i). Criterio adicional del usuario: sin duplicidad de codigo ni funciones.

> **Update 2026-12-16T00:03:42Z:** INVENTARIO (2026-12-15). Fork basado en framework 8530da9; 81 de 102 funciones identicas.
> Solo en el fork: write_spec, write_tasks, _initiative_path, main(), VERSION. El fork existe sobre todo por write_spec/write_tasks: el agente los usa en controller.py, session.py y mcp.py (approved_calls); approval_backend_for cae al fork bundled cuando el MCP del proyecto no los publica.
> Solo en el framework: seleccion de repo global (c404730: _discover_repo, select_repository, current_repository) y brief()/context_snapshot compacto (sin commit ni release).
> Papel del fork: tercer escalon del lanzador (local -> release con SHA-256/clon -> fork interno) y backend de aprobaciones (mcp.py:90). Si se elimina sin sustituto, sin red y sin cache el lanzador no tiene fallback.
> RIESGO: session.py:117 llama context_snapshot(initiative) al refinar una spec existente; con el snapshot compacto veria la spec recortada y write_spec reemplaza el SPEC.md completo. Debe usar full=True o read_spec antes de adoptar el framework nuevo.
> BLOQUEADA a la espera de decidir (1) donde viven write_spec/write_tasks y (2) que fallback offline queda. Orden: publicar release del framework antes de quitar el fork.

> **Update 2026-12-16T00:02:14Z:** Paso 1: inventario de diferencias entre el fork (mcp_server.py) y el framework, solo lectura.

```toml
id = "TASK-CONTEXTO-EFICIEN-0004"
title = "Un solo MCP: el que despliega el framework"
state = "done"
priority = "p1"
owner = "rafex"
labels = ["estructura"]
dependencies = ["TASK-CONTEXTO-EFICIEN-0002", "TASK-CONTEXTO-EFICIEN-0007"]
expected_files = ["pilot/src/specnative_pilot/mcp_server.py", "pilot/src/specnative_pilot/mcp_launcher.py", "pilot/src/specnative_pilot/mcp.py", "pilot/src/specnative_pilot/mcp_provider.py", "pilot/src/specnative_pilot/session.py", ".specnative/specnative_mcp.py", "pilot/pyproject.toml"]
close_criteria = "El agente no mantiene una copia del servidor MCP: usa el que el framework despliega (proyecto, global o release verificado), exige por capacidad las herramientas de escritura con un error que dice cómo actualizar, y la suite de pruebas del piloto pasa."
validation = ["pytest -q pilot/tests", "asn-mcp --repo ."]
completion_evidence = ["Commit abd10f6 (agente, feat/contexto-eficiente): eliminados pilot/src/specnative_pilot/mcp_server.py (3469 lineas) y .specnative/specnative_mcp.py; +336/-3571 lineas. mcp_launcher.py resuelve proyecto, MCP global del framework (nuevo find_global_mcp en mcp_discovery.py), release verificado y, sin ninguno, sale con codigo 2 e instrucciones (sin fallback a servidor interno). mcp.py: una sola _server_parameters, segundo proceso del mismo servidor con --enable-write-tools para las escrituras aprobadas, McpCapabilityError con la herramienta que falta y como actualizar; brief() en las herramientas de lectura. session.py pide context_snapshot(initiative, full=True) si la spec existe. opencode.json usa asn-mcp. Verificado con el servidor real del framework (rama feat/contexto-por-niveles) como runtime global aislado en XDG_DATA_HOME temporal: servidor principal 34 tools sin write_spec, el modelo ve 20 tools de lectura y ninguna de escritura, write_spec aprobado por el segundo proceso escribio el archivo y validate paso. Con el script real de v0.9.0: ignora full=True (misma salida) y arranca con --enable-write-tools sin ofrecer write_spec, que es el caso del error de capacidad. asn-mcp sin ningun servidor: codigo 2 con el mensaje de instalacion. pytest -q pilot/tests: 247 passed; check_duplication src: sin duplicados; specnative validate: passed. DESVIACIONES: (1) se descarto la copia incluida en build de DEC-0002 por DEC-0006: se reutiliza el MCP global del framework; (2) no hay version fijada en el agente, se exige por capacidad; (3) la dependencia de TASK-0008 se quito del codigo y queda como requisito operativo. LIMITE: el agente solo puede guardar cambios aprobados con un framework que ofrezca write_spec y write_tasks, es decir el release de TASK-0008; con v0.9.0 avisa. No fusionar la rama antes de ese release. DEUDA: mcp_provider.py repite la descarga del instalador y conserva un clon de main sin verificar."]
```

Eliminar el fork de `mcp_server.py` sin añadir código duplicado. Por DEC-0006 se descartó la copia incluida generada en el build: el agente reutiliza el MCP global que el framework ya despliega con `install.py --global`. El lanzador resuelve proyecto, global, release verificado y, si no hay ninguno, termina con instrucciones. Las escrituras aprobadas van por un segundo proceso del mismo servidor con `--enable-write-tools`. `session.py` pide `context_snapshot(initiative, full=True)` cuando la spec existe, porque `write_spec` y `write_tasks` reemplazan el documento completo. Requisito operativo, no de código: para escribir hace falta un framework con herramientas de escritura, es decir, el release de TASK-0008.

### TASK-CONTEXTO-EFICIEN-0005 - Superficie de herramientas por perfil

> **Update 2026-12-16T00:40:48Z:** Dependencia cambiada de 0004 a 0007: el perfil se implementa solo en el framework y no toca el fork. Diseno aditivo (--profile basic filtra el registro; sin herramientas envoltorio, CONV-0001). El perfil se deriva de lo que AGENTS.md del template usa: 12 tools y 3 prompts, no 8.

```toml
id = "TASK-CONTEXTO-EFICIEN-0005"
title = "Superficie de herramientas por perfil"
state = "done"
priority = "p2"
owner = "rafex"
labels = ["interfaz"]
dependencies = ["TASK-CONTEXTO-EFICIEN-0002", "TASK-CONTEXTO-EFICIEN-0007"]
expected_files = ["../SpecNative-Development/tools/specnative_mcp.py", "../SpecNative-Development/tools/measure_context.py", "../SpecNative-Development/tests/test_profiles.py"]
close_criteria = "El perfil basic expone sólo las herramientas y prompts que el AGENTS.md del template manda usar (12 tools y 3 prompts) y su esquema pesa menos de la mitad del completo; el perfil full conserva las 34 tools; una prueba mantiene el perfil igual a AGENTS.md."
validation = ["python3 -m unittest tests.test_profiles", "python3 tools/measure_context.py --repo Template-Project-Agents-AI --server-args \"--profile basic\""]
completion_evidence = ["Framework, commit 310268d (rama feat/contexto-por-niveles): --profile {full,basic} y SPECNATIVE_PROFILE; filtro sobre el registro de mcp.tool y mcp.prompt, sin herramientas envoltorio. basic = 12 tools y 3 prompts derivados de lo que AGENTS.md del template usa; full = 34 tools y 12 prompts, sin cambios. Medido con tools/measure_context.py sobre el template: esquema 7155 -> 3087 tok (-57%); tools 5478 -> 2372, prompts 1164 -> 202. tests/test_profiles.py: 10 pruebas (full por defecto, basic exacto, recursos sin filtrar, variable de entorno, perfil invalido, flag de escritura en ambos perfiles, basic igual a AGENTS.md y sus prompts, esquema basic < mitad del completo). unittest discover: Ran 109 tests, OK; validate, sync_agent_commands --check, check_duplication y py_compile correctos. DESVIACION: la meta era <= 8 tools; con 8, AGENTS.md nombraria herramientas inexistentes, asi que el perfil se derivo de AGENTS.md (12). Spec y tarea ajustadas con el motivo."]
```

Perfil `--profile basic` como filtro del registro, sin herramientas envoltorio (CONV-0001). Se derivó de lo que `AGENTS.md` usa en lugar de fijar un número: 12 tools y 3 prompts. Las herramientas actuales siguen en el perfil completo.

### TASK-CONTEXTO-EFICIEN-0006 - Perfil starter y conversación en lenguaje llano

```toml
id = "TASK-CONTEXTO-EFICIEN-0006"
title = "Perfil starter y conversación en lenguaje llano"
state = "todo"
priority = "p2"
owner = "rafex"
labels = ["novatos"]
dependencies = ["TASK-CONTEXTO-EFICIEN-0003", "TASK-CONTEXTO-EFICIEN-0005"]
expected_files = ["../SpecNative-Development/install.py", "pilot/src/specnative_pilot/controller.py", "pilot/tests/test_cli.py"]
close_criteria = "El perfil starter instala PRODUCT, SPEC y TASKS y asn conduce el flujo sin exigir los términos DEC, ARCH ni CONV; specnative validate pasa."
validation = ["pytest -q pilot/tests", "python3 install.py --target <tmp> --profile starter", "specnative validate"]
```

Añadir el perfil `starter` y un modo de `asn` que traduce el lenguaje del usuario a los artefactos existentes sin crear una segunda fuente de verdad (DEC-0002).

### TASK-CONTEXTO-EFICIEN-0007 - Herramientas de escritura opt-in, main() y deduplicación en el framework

```toml
id = "TASK-CONTEXTO-EFICIEN-0007"
title = "Herramientas de escritura opt-in, main() y deduplicación en el framework"
state = "done"
priority = "p1"
owner = "rafex"
labels = []
dependencies = ["TASK-CONTEXTO-EFICIEN-0002"]
expected_files = []
close_criteria = "write_spec y write_tasks sólo se registran con el flag, validan sus entradas y el esquema por defecto no crece; los estados y el estimador de tokens coinciden con specnative.py y measure_context.py por prueba; la suite del framework pasa."
validation = ["python3 -m unittest discover -s tests", "python3 tools/measure_context.py --repo Template-Project-Agents-AI"]
completion_evidence = ["Framework (SpecNative-Development, sin commit): tools/specnative_mcp.py añade write_spec, write_tasks y _initiative_path, registrados solo con --enable-write-tools o SPECNATIVE_ENABLE_WRITE_TOOLS=1 (_register_write_tools), y main() como entry point. Sin duplicación nueva: SPEC_STATES y TASK_STATES se definen una vez (se eliminaron 3 copias locales en validate/update_task), resume() reutiliza _session_meta() (se eliminó su parseo propio). tests/test_write_tools.py: 16 pruebas (flag por defecto apagado, por argumento y por variable de entorno; registro exacto de 2 tools; validaciones de nombre/metadata/estado; main; resume; estados iguales a specnative.py; estimador igual a measure_context). unittest discover: Ran 69 tests, OK. Esquema MCP por defecto sin cambio: 7155 tok, 34 tools. validate del template, sync_agent_commands --check, py_compile y --help correctos. Documentado en MCP.md y README."]
```

Llevar al framework lo que el agente necesita del fork: write_spec y write_tasks tras --enable-write-tools (o SPECNATIVE_ENABLE_WRITE_TOOLS=1) y main() como entry point. Sin añadir duplicación: una sola definición de SPEC_STATES/TASK_STATES en el MCP, resume() reutiliza _session_meta(), y pruebas que guardan los valores que deben vivir en dos archivos.

### TASK-CONTEXTO-EFICIEN-0008 - Publicar release del framework con herramientas de escritura y brief()

```toml
id = "TASK-CONTEXTO-EFICIEN-0008"
title = "Publicar release del framework con herramientas de escritura y brief()"
state = "done"
priority = "p1"
owner = "rafex"
labels = []
dependencies = ["TASK-CONTEXTO-EFICIEN-0007"]
expected_files = []
close_criteria = "Existe un release del framework que incluye brief(), context_snapshot compacto y --enable-write-tools, con el asset specnative_mcp.py y su digest sha256 anotados en esta tarea."
validation = ["gh release view <tag>", "python3 dist/specnative_mcp.py --help"]
completion_evidence = ["Release v0.11.0 de rafex/SpecNative-Development, publicada el 2026-12-16 con autorización explícita del usuario (gh release view v0.11.0). Assets y digest: specnative_mcp.py sha256:8497b2f6a555d8731bfd19971a22e610ab7be8238cfb0ccfef31031c9834daf6; install.py sha256:b01e8a9b59530eacbe0b4270ec0d5eecf322e3c72d823e6092533f8c06b786b2; check_duplication.py sha256:1b2a557f00bedeaff92c909f33dfe6285b3d49443d19c99556063187bc798e3c. El asset incluye brief(), context_snapshot con budget_tokens (compacto por omisión, full=true para el documento completo) y --enable-write-tools con write_spec y write_tasks; python3 specnative_mcp.py --help lista --enable-write-tools y --profile. ASN lo verifica por ese digest al descargarlo (TASK-AGENTE-SPECNATIV-0037) y el MCP global instalado es idéntico."]
```

Requiere autorización explícita del usuario: crea una release pública del framework (tag y assets install.py y specnative_mcp.py con SHA-256). Registrar el tag y el digest para fijarlos en el agente (TASK-CONTEXTO-EFICIEN-0004). No la ejecuta el agente por su cuenta.

### TASK-CONTEXTO-EFICIEN-0009 - Guarda automática contra duplicación de código

> **Update 2026-12-16T00:36:34Z:** Criterio ajustado: el repo del agente no tiene CI (no existe .github/workflows), asi que la parte del agente pasa a TASK-0010 y depende del release.

> **Update 2026-12-16T00:34:50Z:** Guarda de CONV-0001: tools/check_duplication.py en el framework, comparacion por AST de funciones de >= N lineas.

```toml
id = "TASK-CONTEXTO-EFICIEN-0009"
title = "Guarda automática contra duplicación de código"
state = "done"
priority = "p2"
owner = "rafex"
labels = []
dependencies = ["TASK-CONTEXTO-EFICIEN-0007"]
expected_files = []
close_criteria = "El comando detecta las copias del fork de TASK-0004 antes de eliminarlo, no reporta falsos positivos sobre las excepciones declaradas y corre en el CI del framework; la integracion en el repo del agente (que no tiene CI) es la TASK-CONTEXTO-EFICIEN-0010."
validation = ["python3 tools/check_duplication.py", "python3 -m unittest discover -s tests"]
completion_evidence = ["Framework: tools/check_duplication.py (AST, sin dependencias) y tests/test_check_duplication.py con 17 pruebas; unittest discover: Ran 99 tests, OK. Contra una copia del MCP detecta 54 funciones duplicadas (la mayor, 291 lineas: read_template); contra el fork real del agente tambien 54; sobre tools/ e install.py del framework y sobre pilot/src del agente por separado: sin duplicados. Marcador `# dup-ok: <motivo>` exige motivo; las constantes repetidas no se marcan. Integrado en .github/workflows/ci.yml y release.yml, que ademas lo publica como asset. README documentado. Commit 44866c0 en la rama feat/contexto-por-niveles."]
```

Automatizar CONV-0001: un comando que falle cuando dos funciones con cuerpo idéntico (comparadas por AST) existan en módulos o repositorios distintos, salvo las excepciones declaradas con su prueba de sincronía. Debe correr en el CI del framework y del agente. Reutilizar tools/measure_context.py y la comparación por AST usada en el inventario de TASK-0004 en lugar de escribir otra.

### TASK-CONTEXTO-EFICIEN-0010 - Integrar la guarda de duplicación en el repo del agente

```toml
id = "TASK-CONTEXTO-EFICIEN-0010"
title = "Integrar la guarda de duplicación en el repo del agente"
state = "todo"
priority = "p2"
owner = "rafex"
labels = []
dependencies = ["TASK-CONTEXTO-EFICIEN-0008", "TASK-CONTEXTO-EFICIEN-0009"]
expected_files = []
close_criteria = "make check ejecuta check_duplication.py sobre pilot/src con el asset fijado y verificado, y falla si se introduce una función duplicada."
validation = ["make check"]
```

El repo del agente no tiene CI; su puerta de calidad es make check. Obtener tools/check_duplication.py como asset del release fijado por tag y SHA-256 (el mismo mecanismo que la copia incluida del MCP, TASK-CONTEXTO-EFICIEN-0004) y ejecutarlo sobre pilot/src en make check. No copiar el archivo (CONV-0001).

### TASK-CONTEXTO-EFICIEN-0011 - Regla CONV-0001 en el template y correcciones del generador de índices

```toml
id = "TASK-CONTEXTO-EFICIEN-0011"
title = "Regla CONV-0001 en el template y correcciones del generador de índices"
state = "done"
priority = "p2"
owner = "rafex"
labels = []
dependencies = ["TASK-CONTEXTO-EFICIEN-0007"]
expected_files = []
close_criteria = "El template entrega CONV-0001 con una sola tabla de índice, el instalador la incluye y los nombres de archivo transliteran acentos y cortan por palabra completa; la suite del framework pasa."
validation = ["python3 -m unittest discover -s tests"]
completion_evidence = ["Framework, rama feat/contexto-por-niveles: commits b615907 (slug sin acentos rotos), 0027cfb (una sola tabla de indice y corte por palabra completa) y bdb5273 (CONV-0001 en el template, ruta en install.py). Template: spec-native/conventions/CONV-0001-no-duplicar-codigo-reutilizar-o-crear-el.md con una sola tabla en CONVENTIONS.md. tests/test_artifact_slug.py, test_context_index.py (usa los documentos reales del template) y test_template_conventions.py: unittest discover Ran 99 tests, OK; validate del template y sync_agent_commands --check correctos. Repo del agente: commit 233b5f1 corrige su CONVENTIONS.md duplicado y renombra CONV-0001 y DEC-0002 con el slug correcto."]
```

Entregar CONV-0001 (no duplicar código) como artefacto real del template, con su fila de índice y su ruta en el instalador. Al generarla aparecieron dos defectos del generador del MCP, corregidos en su origen: el índice añadía una segunda tabla en cada refresco cuando hay texto entre el encabezado y la tabla (afectaba a DECISIONS, ARCHITECTURE y CONVENTIONS de todo proyecto nuevo), y los nombres de archivo perdían los acentos y se cortaban a media palabra.
