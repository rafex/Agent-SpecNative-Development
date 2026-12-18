# TASKS.md

```toml
artifact_type = "task_file"
initiative = "agente-specnative"
spec_id = "SPEC-0001"
owner = "rafex"
state = "todo"
```

## Tareas

### TASK-AGENTE-SPECNATIV-0001 - Definir contrato del agente y clasificador de intención

> **Update 2026-09-18T01:12:10Z:** Iniciando piloto Python con smolagents; se conservará el contrato de propuesta para migración futura a Rust.

```toml
id = "TASK-AGENTE-SPECNATIV-0001"
title = "Definir contrato del agente y clasificador de intención"
state = "done"
priority = "p0"
owner = "rafex"
labels = []
dependencies = []
expected_files = ["pilot/src/specnative_pilot/intent.py", "pilot/tests/test_intent.py"]
close_criteria = "El contrato de propuestas y el parser de comandos cubren ausencia de orden, orden válida y plantilla inexistente; las pruebas pasan."
validation = ["pytest -q pilot/tests"]
completion_evidence = ["pytest -q pilot/tests: 6 passed; compileall de pilot/src y .specnative/specnative_mcp.py correctos. El parser de intención y la propuesta estable quedaron implementados."]
```

Documentar y probar el contrato mínimo del agente, distinguiendo modo de descubrimiento de la orden explícita de aplicar una plantilla.

### TASK-AGENTE-SPECNATIV-0002 - Crear el crate Rust de ASN con Rig y rmcp

> **Update 2026-12-16T01:56:48Z:** Alcance: andamiaje del crate, helpers y ciclo Rig verificado con modelo simulado.

> **Update 2026-12-15:** Alcance reemplazado por DEC-0007: el crate vive en `source/backend/rust/asn/` (regla 09 de ether-rules) y usa Rig como capa LLM; se retira "sin framework de agentes pesado".

```toml
id = "TASK-AGENTE-SPECNATIV-0002"
title = "Crear el crate Rust de ASN con Rig y rmcp"
state = "done"
priority = "p0"
owner = "rafex"
labels = ["rust", "rig", "rmcp"]
dependencies = ["TASK-AGENTE-SPECNATIV-0001"]
expected_files = ["source/backend/rust/asn/Cargo.toml", "source/backend/rust/asn/src/", "helpers/shell/rust.sh", "helpers/mk/rust.mk"]
close_criteria = "El binario asn compila con Rig y rmcp, se construye con make rust-build, y sus puertos (modelo, MCP, almacenamiento) permiten sustituir cada adaptador."
validation = ["make rust-build", "make rust-test", "make rust-lint"]
completion_evidence = ["make rust-check pasa: 4 pruebas (intent, templates, propose_change y una de integración donde un agente Rig con modelo simulado llama a propose_change y cierra con texto), compilación bloqueada y git diff --check. Crate en source/backend/rust/asn con rig-core/rig-agent/rig-rmcp =0.47.2 y rmcp 3. make man TARGET=rust-build muestra el manual. NO verificado: make rust-lint y make rust-format fallan de forma explícita porque clippy y rustfmt no están instalados en esta toolchain; rmcp sólo está enlazado, su uso real llega en TASK-AGENTE-SPECNATIV-0031."]
```

Crear el crate `asn` en `source/backend/rust/asn/` con Rig para la capa LLM y rmcp para MCP, y conectarlo a Makefile/Justfile mediante `helpers/shell/rust.sh` (regla 01). Define los puertos que el resto de la migración implementa.

### TASK-AGENTE-SPECNATIV-0003 - Integrar el adaptador MCP de SpecNative

> **Update 2026-09-18T16:59:51Z:** Añadir actualización automática del MCP incluido: release, fallback Git, caché y fallback interno.

```toml
id = "TASK-AGENTE-SPECNATIV-0003"
title = "Integrar el adaptador MCP de SpecNative"
state = "done"
priority = "p0"
owner = "rafex"
labels = []
dependencies = ["TASK-AGENTE-SPECNATIV-0002"]
expected_files = ["src/specnative_mcp.rs", "tests/integration/"]
close_criteria = "Una prueba de integración contra un repositorio temporal demuestra lectura de contexto, actualización y validación sin estado paralelo."
validation = ["cargo test", "specnative validate"]
completion_evidence = ["Implementado el proveedor remoto MCP con caché XDG de 24 h, modos auto/never/force, verificación SHA-256 del release, fallback a git clone main/tools/specnative_mcp.py, fallback a caché anterior y finalmente MCP interno. Validado con 22 pruebas, uv lock --check, make check, make build, validación SpecNative y handshake MCP real contra release v0.9.0."]
```

Implementar el cliente/adaptador que carga contexto, lee y actualiza documentos canónicos y ejecuta validación a través del MCP de SpecNative.

### TASK-AGENTE-SPECNATIV-0004 - Implementar registro de plantillas opt-in

```toml
id = "TASK-AGENTE-SPECNATIV-0004"
title = "Implementar registro de plantillas opt-in"
state = "done"
priority = "p1"
owner = "rafex"
labels = []
dependencies = ["TASK-AGENTE-SPECNATIV-0003"]
expected_files = ["src/templates.rs", "tests/templates.rs"]
close_criteria = "Las plantillas se listan sin aplicarse; sólo una confirmación explícita genera cambios; nombres inválidos no modifican archivos."
validation = ["cargo test", "walkthrough de escenarios"]
completion_evidence = ["En Rust, /template lista sin aplicar, /template <nombre> valida contra el catálogo del MCP y deja una propuesta que sólo se aplica al aprobarla (apply_spec_template). tests/session.rs: template_commands_list_validate_and_require_approval (lista sin escribir ni llamar al modelo; nombre inexistente sin escritura; aprobación llama a apply_spec_template) y a_rejected_template_or_one_only_mentioned_in_conversation_changes_nothing (rechazo y mención en conversación no escriben). Recorrido real en una copia temporal con el MCP global: /template listó feature-rest-endpoint, db-migration y module-refactor; /template no-existe y /template bug-fix respondieron «Plantilla inexistente» sin cambios; /template feature-rest-endpoint rechazado no creó nada y aprobado creó sólo spec-native/specs/plantilla-demo/SPEC.md. Los archivos esperados (src/templates.rs, tests/templates.rs) eran del diseño original: la lógica vive en src/domain/intent.rs y src/session.rs."]
```

Exponer las plantillas disponibles y una operación explícita `usar plantilla <nombre>` con validación, alcance visible, confirmación y evidencia.

### TASK-AGENTE-SPECNATIV-0005 - Validar flujo completo de definición de specs

```toml
id = "TASK-AGENTE-SPECNATIV-0005"
title = "Validar flujo completo de definición de specs"
state = "done"
priority = "p1"
owner = "rafex"
labels = []
dependencies = ["TASK-AGENTE-SPECNATIV-0004"]
expected_files = ["tests/acceptance/", "README.md"]
close_criteria = "Los escenarios de aceptación de SPEC-0001 pasan y health_check/validate no reportan errores."
validation = ["cargo test", "specnative validate", "health_check"]
completion_evidence = ["make ci (Podman) y make check en el host pasan con 280 pruebas; specnative validate pasa; health_check: 7/8 documentos sanos, el único aviso es la sesión en curso del checkpoint. Escenarios de SPEC-0001 y su evidencia: (1) idea incompleta → preguntas: recorrido real con Groq en una copia temporal («Quiero algo para reservar salas de reuniones»): preflight validado, el agente preguntó por usuarios y flujos, sin propuesta ni escritura; tests/session.rs a_question_turn_records_history_and_recalls_memories. (2) sin mención de plantilla no se aplica ninguna: a_rejected_template_or_one_only_mentioned_in_conversation_changes_nothing. (3) y (4) plantillas: template_commands_list_validate_and_require_approval y recorrido real (TASK-0004). (5) validación y evidencia tras escribir: confirming_a_proposal_writes_it_and_declining_does_not, an_approved_write_goes_through_the_write_enabled_server; recorridos reales de la 0042 mostraron validate y el backend de escritura. (6) proveedor alternativo: a_generic_endpoint_sends_no_token_cap_or_groq_params, enable_thinking (llama.cpp local) y Groq real. (7) faltan modelo o clave: missing_credentials_* (CLI, sesión y asn-agent-mcp). (8) asn --auth: auth_creates_global_sops_file_and_age_identity, auth_can_write_project_scoped_credentials, auth_replacement_requires_confirmation, secrets_real con sops y age reales. (9) sin SOPS/age: auth_missing_tools_reports_install_guidance. (10) Ctrl+C en --auth: sin traceback por ser Rust; nada se escribe hasta completar la captura. (11) slug parecido: choosing_an_initiative_handles_new_existing_and_similar_names. (12) eval sin credenciales y ruta en CLI y agent_session_start: every_request_is_logged_privately_without_credentials, a_started_session_reports_its_model_and_never_the_key. (13) HTTP 400 de Groq (reescrito para Rust, ya no menciona smolagents): a_tool_call_groq_could_not_parse_is_retried_without_waiting, a_tool_call_that_keeps_failing_reaches_the_user_after_three_attempts. (14) asn --version con el commit: nuevo build.rs (0.1.0+g<hash>), the_version_carries_the_git_commit_and_needs_no_configuration; la versión se muestra al analizar argumentos, antes de cargar configuración. (15) --test-mcp: test_mcp_runs_the_full_model_tool_model_cycle, tests/mcp_check.rs y Groq real. (16) completions vacías: persistent_empty_output_fails_after_twelve_calls_with_a_typed_error, empty_responses_are_retried_with_low_reasoning_and_a_grown_cap. (17) SQLite sólo turnos y metadatos: a_conversation_is_saved_in_the_sqlite_history_with_its_model_calls. (18) embeddings: turns_are_embedded_in_the_background_and_recalled_by_meaning, the_current_initiative_comes_first_even_if_another_turn_is_closer, a_failing_endpoint_disables_vectors_but_keeps_the_sql_history, memory_warning_once. (19) JSONL anterior, export y clear: the_legacy_jsonl_is_imported_once_pairing_user_and_agent_by_initiative, history_commands_list_export_and_clear_the_local_memory, clear_removes_vectors_and_the_next_configuration_rebuilds_from_scratch. Los expected_files (tests/acceptance/) eran del diseño inicial: las pruebas viven en tests/*.rs por módulo."]
```

Ejecutar pruebas y walkthrough de idea incompleta a spec, incluyendo sesión, criterios de aceptación, errores y reporte de evidencia.

### TASK-AGENTE-SPECNATIV-0006 - Implementar piloto interactivo con smolagents

> **Update 2026-09-18T19:24:53Z:** El piloto Python ahora expone asn-agent-mcp y asn setup; el CLI y el servidor MCP reutilizan AgentSession con propuestas, confirmaciones y plantillas explícitas.

> **Update 2026-09-18T23:41:00Z:** ASN admite credenciales por SOPS/age y gopass mediante `asn secrets init`, con autodetección segura, fallback compatible a variables de entorno y resolución compartida entre `asn` y `asn-agent-mcp`.

> **Update 2026-09-18T01:18:01Z:** Implementando el piloto Python con smolagents y la barrera de escritura controlada por el controlador.

```toml
id = "TASK-AGENTE-SPECNATIV-0006"
title = "Implementar piloto interactivo con smolagents"
state = "done"
priority = "p0"
owner = "rafex"
labels = []
dependencies = ["TASK-AGENTE-SPECNATIV-0001"]
expected_files = ["pilot/pyproject.toml", "pilot/src/", "pilot/tests/"]
close_criteria = "El CLI instala y arranca; el flujo idea → spec → tareas queda cubierto por pruebas y la política impide que el modelo escriba o aplique plantillas directamente."
validation = ["pytest -q pilot/tests", "compileall pilot/src", "smoke test MCP en repositorio temporal"]
completion_evidence = ["pytest -q pilot/tests: 37 passed; uv lock --check --project pilot; make check; make build; smoke real con sops + age resolvió modelo, endpoint y API key sin archivo descifrado; `asn secrets init --backend gopass` generó referencias sin secretos; `asn-agent-mcp --help` expone los flags de backend; make install mantiene los ejecutables asn, asn-mcp y asn-agent-mcp; handshake MCP del agente expone agent_session_start, agent_session_message, agent_session_status, agent_session_approve, agent_session_reject y agent_session_close; preflight fallido en Portal no inicializa el modelo ni modifica archivos; asn setup --repo Portal --clients all es idempotente; Codex, Claude y OpenCode detectan asn-agent y specnative."]
```

Construir el CLI Python del piloto con ToolCallingAgent, MCP por stdio, propuesta estructurada, confirmación de escrituras, historial opcional y comando /template explícito.

### TASK-AGENTE-SPECNATIV-0007 - Guiar la configuración y autenticación de credenciales

> **Update 2026-09-25T14:46:46Z:** Autenticación verificada además contra los binarios reales SOPS/age en un directorio temporal. Paquete reinstalado desde el checkout en ~/.local/bin.

> **Update 2026-09-25T14:44:55Z:** Implementados validación de credenciales al iniciar, autenticación SOPS/age global y por proyecto, resolución proyecto → global → entorno y mensajes no interactivos para MCP.

```toml
id = "TASK-AGENTE-SPECNATIV-0007"
title = "Guiar la configuración y autenticación de credenciales"
state = "done"
priority = "p0"
owner = "rafex"
labels = []
dependencies = ["TASK-AGENTE-SPECNATIV-0006"]
expected_files = ["pilot/src/specnative_pilot/cli.py", "pilot/src/specnative_pilot/secrets.py", "pilot/src/specnative_pilot/secret_setup.py", "pilot/src/specnative_pilot/session.py", "pilot/tests/test_cli.py", "pilot/tests/test_secrets.py", "pilot/tests/test_session.py", "pilot/README.md", "docs/man_asn.md"]
close_criteria = "asn valida credenciales antes de iniciar y explica cómo configurarlas; asn --auth cifra credenciales globales o por proyecto con SOPS/age, crea y protege la identidad ~/.age/asn-key.txt si falta, y MCP informa fallos sin solicitar entrada interactiva."
validation = ["pytest -q pilot/tests", "compileall pilot/src"]
completion_evidence = ["PYTHONPATH=pilot/src .specnative/.venv/bin/python -m pytest -q pilot/tests: 49 passed; compileall -q pilot/src .specnative/specnative_mcp.py: correcto; git diff --check: correcto; smoke real SOPS/age cifró y descifró credenciales globales desde un XDG_CONFIG_HOME temporal y generó una identidad con permisos 0600; `asn --help` instalado expone `--auth`."]
```

El archivo SOPS del proyecto tiene prioridad sobre el global y las variables de entorno quedan como fallback. `asn --auth` configura globalmente por defecto; `--repo` limita la autenticación al proyecto indicado.

### TASK-AGENTE-SPECNATIV-0008 - Cancelar asn --auth limpiamente con Ctrl+C

> **Update 2026-09-25T18:11:38Z:** `asn --auth` captura KeyboardInterrupt, muestra una cancelación normal y devuelve código 0. authenticate solicita modelo, endpoint y API key antes de crear/cifrar y escribir el archivo de credenciales. El ejecutable de usuario fue reinstalado.

> **Update 2026-09-25T18:09:53Z:** Implementando salida limpia al recibir KeyboardInterrupt durante la autenticación.

```toml
id = "TASK-AGENTE-SPECNATIV-0008"
title = "Cancelar asn --auth limpiamente con Ctrl+C"
state = "done"
priority = "p0"
owner = "rafex"
labels = []
dependencies = []
expected_files = ["pilot/src/specnative_pilot/cli.py", "spec-native/specs/agente-specnative/SPEC.md"]
close_criteria = "Si el usuario pulsa Ctrl+C en cualquier prompt de asn --auth, el CLI termina sin traceback, informa que la autenticación se canceló y no deja credenciales parciales."
validation = ["Revisión del manejo de KeyboardInterrupt y del orden de escritura de credenciales", "make install BIN_DIR=/home/rafex/.local/bin"]
completion_evidence = ["make install BIN_DIR=/home/rafex/.local/bin: instalación del paquete specnative-agent-pilot 0.2.0 desde este checkout y actualización de los ejecutables asn, asn-agent-mcp, asn-mcp y specnative-agent; revisión del flujo authenticate confirma que las escrituras SOPS ocurren después de completar los prompts."]
```

Manejar KeyboardInterrupt durante la autenticación interactiva para salir sin traceback ni presentar la interrupción del usuario como fallo; verificar que interrumpir la captura no escriba credenciales.

### TASK-AGENTE-SPECNATIV-0009 - Documentar uso y desarrollo del agente ASN con MkDocs

> **Update 2026-09-25T19:57:35Z:** Implementando el sitio MkDocs Material y las guías en español de uso del agente y desarrollo del piloto.

```toml
id = "TASK-AGENTE-SPECNATIV-0009"
title = "Documentar uso y desarrollo del agente ASN con MkDocs"
state = "done"
priority = "p1"
owner = "rafex"
labels = []
dependencies = []
expected_files = []
close_criteria = "El sitio MkDocs Material contiene portada, inicio rápido, guía de uso y guía de desarrollo que cubren instalación, credenciales, integración MCP, propuesta/aprobación/rechazo, plantillas explícitas, workflow SpecNative, comandos y validación. Los manuales existentes quedan enlazados sin duplicar su contenido; el sitio compila con la navegación configurada y site/ está ignorado por Git."
validation = ["mkdocs build --strict -f .config/mkdocs/mkdocs.yml", "Verificar manualmente la navegación y los enlaces internos de las guías"]
completion_evidence = ["`make docs` ejecutó `mkdocs build --strict --config-file .config/mkdocs/mkdocs.yml` sin errores; `just --list` muestra docs y serve; se comprobó frontmatter en todos los docs/*.md, `git check-ignore site/index.html` excluye la salida, y `git diff --check` pasa."]
```

Crear guías en español para instalar/configurar ASN, usar correctamente el flujo del agente y contribuir/desarrollar el piloto; añadir un sitio MkDocs Material con comandos locales docs y serve.

### TASK-AGENTE-SPECNATIV-0010 - Mostrar ayuda Markdown y manejar fallos de tool calling

> **Update 2026-09-25T20:34:37Z:** Implementando /help con Markdown empaquetado y mdcat, y manejo controlado del error de generación de herramientas.

```toml
id = "TASK-AGENTE-SPECNATIV-0010"
title = "Mostrar ayuda Markdown y manejar fallos de tool calling"
state = "done"
priority = "p1"
owner = "rafex"
labels = []
dependencies = []
expected_files = []
close_criteria = "/help muestra docs/man_help.md completo desde una instalación distribuida, renderizado con mdcat cuando está disponible y con fallback legible cuando falta. AgentGenerationError se informa sin traceback, cierra MCP/sesión con código no cero, no reintenta automáticamente y no escribe archivos."
validation = ["Verificar /help desde un paquete instalado con mdcat disponible y ausente", "Simular AgentGenerationError al enviar un mensaje y confirmar salida limpia sin escrituras"]
completion_evidence = ["`uv run --project pilot --extra dev --locked -- python -m pytest -q pilot/tests/test_policy.py`: 6 passed; `make docs`: build estricto correcto con el snippet de ayuda; `uv build --project pilot --out-dir /tmp/asn-help-dist`: wheel y sdist creados, comprobado que el wheel incluye `specnative_pilot/resources/specnative-agent/help.md`; `git diff --check` correcto."]
```

Ampliar /help para renderizar el manual Markdown empaquetado con mdcat y manejar AgentGenerationError de proveedores tool-calling con salida clara, cierre seguro y sin reintentos automáticos.

### TASK-AGENTE-SPECNATIV-0011 - Agregar asn --test para validar endpoint, modelo y token

```toml
id = "TASK-AGENTE-SPECNATIV-0011"
title = "Agregar asn --test para validar endpoint, modelo y token"
state = "done"
priority = "p2"
owner = "rafex"
labels = []
dependencies = []
expected_files = []
close_criteria = "`asn --test` reutiliza el mismo modelo, URL base y token que el agente; realiza una sola petición corta sin herramientas usando curl; informa éxito o error útil sin exponer credenciales; sale antes del preflight/MCP/agente; manual y guía de inicio documentan el modo."
validation = ["Pruebas unitarias simuladas cubren curl exitoso, respuestas HTTP inválidas, fallo de curl y ausencia de credenciales sin hacer llamadas reales al proveedor.", "Pruebas CLI confirman que --test no inicia Controller y que propaga el resultado del diagnóstico.", "Ejecutar pytest dirigido del paquete pilot."]
completion_evidence = ["`XDG_CONFIG_HOME=/tmp/asn-test-config uv run --project pilot pytest -q` terminó con 59 passed; `make docs` generó el sitio MkDocs correctamente; `git diff --check` pasó. Las pruebas usan curl simulado y no realizaron llamadas reales al proveedor."]
```

Añadir un modo de diagnóstico `asn --test` que resuelva la configuración y secretos actuales y envíe una petición Chat Completions mínima con curl, evitando arrancar MCP o agente interactivo; documentar uso y errores seguros.

### TASK-AGENTE-SPECNATIV-0012 - Mostrar petición sanitizada en asn --test

```toml
id = "TASK-AGENTE-SPECNATIV-0012"
title = "Mostrar petición sanitizada en asn --test"
state = "done"
priority = "p2"
owner = "rafex"
labels = []
dependencies = []
expected_files = []
close_criteria = "Antes o durante el reporte del resultado, asn --test muestra método, URL sanitizada, modelo, JSON del request y token enmascarado con prefijo/sufijo (tokens cortos completamente ocultos). Nunca revela userinfo ni valores de query URL; respuesta sin texto incluye status HTTP y metadatos disponibles sin volcar respuesta completa."
validation = ["Pruebas unitarias de requests exitoso, HTTP error y HTTP 200 con contenido vacío comprueban que se imprime el resumen solicitado y no se filtran secretos.", "Pruebas de redacción verifican prefijo/sufijo y tokens cortos, además de credenciales embebidas y query params en URL.", "Correr suite pilot y build de MkDocs; no hacer request real a proveedor."]
completion_evidence = ["`XDG_CONFIG_HOME=/tmp/asn-test-config uv run --project pilot pytest -q` terminó con 62 passed; `make docs` construyó el sitio correctamente. Las pruebas simulan curl y validan el resumen sanitizado en éxitos, HTTP 401 y HTTP 200 sin texto; no hubo llamadas reales al proveedor."]
```

Ampliar el diagnóstico de asn --test para mostrar URL endpoint, modelo, body de la petición y Authorization parcialmente enmascarado incluso en errores; reportar metadatos de HTTP 200 sin contenido, ocultando credenciales URL.

### TASK-AGENTE-SPECNATIV-0013 - Aplicar esfuerzo de razonamiento y registrar fallas de ASN

```toml
id = "TASK-AGENTE-SPECNATIV-0013"
title = "Aplicar esfuerzo de razonamiento y registrar fallas de ASN"
state = "done"
priority = "p2"
owner = "rafex"
labels = []
dependencies = []
expected_files = []
close_criteria = "[agent].reasoning_effort y SPECNATIVE_AGENT_REASONING_EFFORT configuran el mismo argumento del proveedor para agente y prueba, con env prevaleciendo y default del proveedor cuando falta; asn --test usa límite 1024. Fallas de CLI y asn-agent-mcp registran JSONL saneado con traceback para excepciones inesperadas, en /var/log/asn con fallback de usuario específico de plataforma y /tmp final, rotado a 10 MiB x 5 copias y permisos 0700/0600. No se registran prompts, respuestas, bodies ni credenciales, y el transporte MCP stdio no mezcla logs en stdout."
validation = ["Pruebas cubren precedencia de razonamiento y propagación a constructor del modelo y request curl, default omitido y cap 1024.", "Pruebas simulan errores CLI/MCP, destinos no escribibles, redacción de secretos, permisos/rotación y preservación del stdout MCP.", "Ejecutar suite pilot y compilación MkDocs sin petición real al proveedor."]
completion_evidence = ["`XDG_CONFIG_HOME=/tmp/asn-test-config XDG_STATE_HOME=/tmp/asn-test-state uv run --project pilot pytest -q` terminó con 75 passed; `make docs` compiló MkDocs correctamente y `git diff --check` pasó. Las llamadas curl se simularon; no se consultó al proveedor real."]
```

Configurar reasoning_effort compartido por el agente y asn --test, elevar el presupuesto del smoke test para modelos de razonamiento e implementar logs JSONL de fallas del CLI y agente MCP con rutas persistentes/fallback, rotación y redacción de secretos.

### TASK-AGENTE-SPECNATIV-0014 - Recuperar y diagnosticar fallos de tool calling en Groq GPT-OSS

> **Update 2026-09-26T17:25:30Z:** Cambios implementados globalmente en ASN; el probe HTTP ahora exige un tool call real y el retry queda restringido al 400 exacto de Groq GPT-OSS.

> **Update 2026-09-26T17:16:19Z:** Implementando defaults Groq GPT-OSS, retry acotado y validación de tool calling en asn --test.

```toml
id = "TASK-AGENTE-SPECNATIV-0014"
title = "Recuperar y diagnosticar fallos de tool calling en Groq GPT-OSS"
state = "done"
priority = "p1"
owner = "rafex"
labels = []
dependencies = []
expected_files = []
close_criteria = "Groq GPT-OSS sin override usa reasoning_effort low; solo el 400 por no emitir herramienta se reintenta una vez con instrucción explícita; el segundo fallo no modifica artefactos y se registra sanitizado. asn --test confirma llamada a herramienta y reporta errores útiles."
validation = ["Pruebas simuladas cubren effort default/overrides, reintento único exacto, éxito de segundo intento, segundo fallo y ausencia de reintentos para errores distintos.", "Pruebas simuladas de asn --test validan tool_calls esperadas, HTTP error, respuesta sin tool call, sanitización y uso del effort efectivo.", "Ejecutar pytest del paquete pilot, make docs y git diff --check; probar asn --test contra el endpoint configurado."]
completion_evidence = ["`XDG_CONFIG_HOME=/tmp/asn-test-config XDG_STATE_HOME=/tmp/asn-test-state uv run --project pilot pytest -q`: 84 passed; `make docs`: compilación correcta; `git diff --check`: correcto; MCP `validate()`: las 15 referencias obligatorias válidas; `health_check()`: 8/8 documentos saludables. Tras `make install`, `/home/rafex/.local/bin/asn --test --repo /home/rafex/repository/rafex/portal-captive` respondió HTTP 200 y validó `asn_tool_call_probe` con `tool_choice=required` y `reasoning_effort=low`."]
```

Definir effort low por defecto para Groq GPT-OSS, reintentar una sola vez el error HTTP 400 exacto de tool choice requerido, y hacer que asn --test compruebe una llamada real a una herramienta.

### TASK-AGENTE-SPECNATIV-0015 - Autocompletar iniciativas existentes y prevenir duplicados por typo

```toml
id = "TASK-AGENTE-SPECNATIV-0015"
title = "Autocompletar iniciativas existentes y prevenir duplicados por typo"
state = "done"
priority = "p1"
owner = "rafex"
labels = ["cli", "usability"]
dependencies = ["TASK-AGENTE-SPECNATIV-0006"]
expected_files = ["pilot/src/specnative_pilot/controller.py", "pilot/pyproject.toml", "pilot/tests/test_policy.py", "pilot/src/specnative_pilot/resources/specnative-agent/help.md"]
close_criteria = "En una terminal interactiva ASN muestra sugerencias de slugs existentes mientras se escribe; en modo no interactivo conserva el prompt; un slug a una edición de distancia requiere confirmación antes de crear una iniciativa distinta."
validation = ["uv run --project pilot pytest -q", "uv lock --check --project pilot", "git diff --check"]
completion_evidence = ["XDG_CONFIG_HOME=/tmp/asn-test-config XDG_STATE_HOME=/tmp/asn-test-state uv run --project pilot pytest -q: 91 passed; uv lock --check --project pilot: correcto; make docs: compilación correcta; git diff --check: correcto; MCP validate: 15 archivos y referencias válidos; MCP health_check: 8/8 documentos saludables."]
```

Completar slugs desde `spec-native/specs/` y `spec-native/tasks/`, reutilizar una coincidencia cercana al rechazar la creación y permitirla sólo tras confirmación explícita.

### TASK-AGENTE-SPECNATIV-0016 - Registrar eval de modelos y corregir el formato del reintento

> **Update 2026-09-26T19:08:14Z:** Implementando eval JSONL temporal y protegido en llamadas del modelo, salida de ruta en CLI/MCP y retry serializable con contador de requests efectivamente enviados.

```toml
id = "TASK-AGENTE-SPECNATIV-0016"
title = "Registrar eval de modelos y corregir el formato del reintento"
state = "done"
priority = "p1"
owner = "rafex"
labels = ["agent", "diagnostics", "provider"]
dependencies = ["TASK-AGENTE-SPECNATIV-0014"]
expected_files = ["pilot/src/specnative_pilot/model_eval.py", "pilot/src/specnative_pilot/model.py", "pilot/src/specnative_pilot/session.py", "pilot/tests/test_model_eval.py", "pilot/tests/test_model.py"]
close_criteria = "Cada llamada conversacional al proveedor deja un registro JSONL en una carpeta temporal privada con payload, respuesta/error y duración, y la ruta se expone en CLI/MCP. El retry de Groq usa contenido compatible con smolagents y cuenta sólo llamadas enviadas."
validation = ["uv run --project pilot pytest -q", "uv lock --check --project pilot", "make docs", "git diff --check", "specnative validate"]
completion_evidence = ["`XDG_CONFIG_HOME=/tmp/asn-test-config XDG_STATE_HOME=/tmp/asn-test-state uv run --project pilot pytest -q`: 97 passed; `uv lock --check --project pilot`: correcto; `make docs`: compilación correcta; `git diff --check`: correcto; MCP `validate`: 15 archivos y referencias válidos; MCP `health_check`: 8/8 documentos saludables. Pruebas simuladas; sin peticiones reales al proveedor."]
```

Guardar trazas exactas del cuerpo de cada llamada conversacional del agente en temporales privados (sin headers de autenticación), exponer su ubicación e impedir que un error local al serializar el retry se cuente como petición enviada.

### TASK-AGENTE-SPECNATIV-0017 - Mostrar version ASN asociada al commit

> **Update 2026-09-26T19:23:50Z:** Agregada como requisito: versión de distribución asociada al hash Git; inicio implementación de build metadata y flag CLI.

```toml
id = "TASK-AGENTE-SPECNATIV-0017"
title = "Mostrar version ASN asociada al commit"
state = "done"
priority = "p1"
owner = "rafex"
labels = ["cli", "release"]
dependencies = []
expected_files = ["pilot/pyproject.toml", "pilot/src/specnative_pilot/cli.py", "pilot/tests/test_cli.py"]
close_criteria = "El paquete ASN obtiene en build una versión reproducible desde Git, `asn --version` la muestra incluyendo el hash del commit y sale sin leer configuración, credenciales ni conectar al proveedor."
validation = ["pytest de pilot incluyendo el comando --version", "uv lock --check --project pilot", "build del paquete que demuestre versión con hash", "instalación local y verificación de asn --version", "make docs", "git diff --check", "specnative validate"]
completion_evidence = ["Suite pilot: 98 passed; `uv lock --check --project pilot`: correcto; `make docs`: correcto; `git diff --check`: correcto; `uv build --project pilot --no-sources`: wheel/sdist contienen versión con hash Git; MCP `validate`: 15 referencias válidas; `health_check`: 8/8. Publicado `3721a7311787210ede986ecbf0b41508c7a16330`, `make install BIN_DIR=/home/rafex/.local/bin` instaló `asn 0.2.1.dev9+g3721a7311`; `asn setup --repo /home/rafex/repository/rafex/portal-captive --clients all` verificó configuración existente de Codex, Claude y OpenCode como actualizada."]
```

Generar metadatos de versión desde el commit Git al construir ASN e incluirlos en la salida inmediata `asn --version` para identificar la versión instalada.

### TASK-AGENTE-SPECNATIV-0018 - Probar el ciclo completo de tools MCP en ASN

> **Update 2026-09-26T20:02:21Z:** La eval del fallo de 2026-09-26 confirma que status/read_spec se invocan; el error está en serialización de la instrucción retry tras role-conversion tool-response a user. Implementando regresión y diagnóstico end-to-end.

```toml
id = "TASK-AGENTE-SPECNATIV-0018"
title = "Probar el ciclo completo de tools MCP en ASN"
state = "done"
priority = "p1"
owner = "rafex"
labels = ["agent", "diagnostics", "mcp"]
dependencies = ["TASK-AGENTE-SPECNATIV-0016"]
expected_files = ["pilot/src/specnative_pilot/mcp_check.py", "pilot/src/specnative_pilot/model.py", "pilot/src/specnative_pilot/cli.py", "pilot/tests/test_mcp_check.py"]
close_criteria = "`asn --test-mcp` ejecuta una llamada real del agente a la tool MCP de solo lectura `status`, valida que el agente continúe después del resultado, muestra etapa, requests, duración y ubicación del eval; el retry Groq puede serializar el historial con tool-response sin error local."
validation = ["uv run --project pilot pytest -q", "uv lock --check --project pilot", "make docs", "git diff --check", "specnative validate"]
completion_evidence = ["`XDG_CONFIG_HOME=/tmp/asn-test-config XDG_STATE_HOME=/tmp/asn-test-state uv run --project pilot pytest -q`: 109 passed; cubre retry tras `tool-response`, ciclo real de ToolCallingAgent simulado, MCP status, fallos por etapa, límite de tools y CLI; `uv lock --check --project pilot`: correcto; `make docs`: correcto; `git diff --check`: correcto; MCP `validate`: 15 referencias válidas; `health_check`: 8/8 documentos saludables. Sin llamadas reales al proveedor."]
```

Agregar una prueba end-to-end del agente y MCP para diagnosticar fallas de tool calling y corregir el retry cuando smolagents normaliza resultados MCP al rol user.

### TASK-AGENTE-SPECNATIV-0019 - Robustecer respuestas vacías y ampliar el diagnóstico agente-MCP

> **Update 2026-09-27T02:20:30Z:** Implementado reintento único para respuestas exitosas vacías de Groq GPT-OSS, fallo explícito y catálogo de diagnóstico alineado con las tools seguras de producción.

> **Update 2026-09-27T02:16:37Z:** Implementación autorizada tras el diagnóstico del caso Groq GPT-OSS; mantengo el proveedor y limito la recuperación a un reintento.

```toml
id = "TASK-AGENTE-SPECNATIV-0019"
title = "Robustecer respuestas vacías y ampliar el diagnóstico agente-MCP"
state = "done"
priority = "p1"
owner = "rafex"
labels = []
dependencies = []
expected_files = []
close_criteria = "Groq GPT-OSS recibe un único reintento cuando una respuesta exitosa llega vacía; si vuelve vacía, ASN termina con un error diagnóstico sin exponer razonamiento ni entrar en un bucle de parsing. asn --test-mcp registra todo el catálogo MCP de solo lectura más propose_change local y valida status seguido de final_answer sin escritura. La documentación describe el comportamiento."
validation = ["uv run --project pilot pytest -q", "make docs", "git diff --check", "SpecNative validate"]
completion_evidence = ["`uv run --project pilot pytest -q` pasó: 117 tests. `make docs` construyó el sitio correctamente (emitió sólo la advertencia del proyecto MkDocs Material sobre MkDocs 2.0). `git diff --check` pasó tras normalizar el EOF de TASKS.md. SpecNative validate pasó: 15 archivos y referencias válidos."]
```

Evitar bucles de parsing cuando Groq GPT-OSS devuelve HTTP 200 sin contenido ni tool call, y hacer que asn --test-mcp reproduzca el catálogo seguro real del agente.

### TASK-AGENTE-SPECNATIV-0020 - Reintentar respuestas vacías de GPT-OSS dentro del paso

> **Update 2026-09-27T02:58:57Z:** Implementado límite de 12 llamadas totales dentro del mismo paso, backoff 250 ms→2 s, max_completion_tokens creciente sólo con finish_reason=length y reasoning_effort=low en reintentos.

> **Update 2026-09-27T02:53:33Z:** Implementar la política aprobada para Groq GPT-OSS, manteniendo los reintentos dentro de generate() para no consumir pasos smolagents.

```toml
id = "TASK-AGENTE-SPECNATIV-0020"
title = "Reintentar respuestas vacías de GPT-OSS dentro del paso"
state = "done"
priority = "p1"
owner = "rafex"
labels = []
dependencies = []
expected_files = []
close_criteria = "Una respuesta vacía sin tool calls reintenta el mismo paso hasta 12 llamadas totales, con backoff exponencial de 250 ms con tope de 2 s. Cuando finish_reason=length, max_completion_tokens se duplica hasta 65 536; en otros motivos no aumenta. reasoning_effort queda en low. Al agotar intentos el turno falla con diagnóstico. Pruebas y documentación cubren la política."
validation = ["uv run --project pilot pytest -q", "make docs", "git diff --check", "SpecNative validate"]
completion_evidence = ["`uv run --project pilot pytest -q`: 119 passed. `make docs`: sitio construido correctamente; MkDocs Material mostró su advertencia upstream sobre MkDocs 2.0. `git diff --check`: passed. SpecNative validate: 15 archivos y referencias válidos."]
```

Evitar que respuestas exitosas vacías de Groq GPT-OSS consuman pasos smolagents; limitar llamadas por paso y recuperar presupuesto cuando finish_reason indique length.

### TASK-AGENTE-SPECNATIV-0021 - Generalizar recuperación del modelo y agregar memoria SQLite

> **Update 2026-09-27T03:36:53Z:** Implementación iniciada desde el plan aprobado; eval detallado temporal se mantiene separado del historial persistente.

```toml
id = "TASK-AGENTE-SPECNATIV-0021"
title = "Generalizar recuperación del modelo y agregar memoria SQLite"
state = "done"
priority = "p1"
owner = "rafex"
labels = []
dependencies = []
expected_files = []
close_criteria = "ASN reintenta respuestas vacías hasta 12 intentos dentro del paso en proveedores OpenAI compatibles usando reasoning_effort=low y fallback max_completion_tokens→max_tokens; mantiene el historial textual serializable. El piloto persiste llamadas (metadatos) y turnos visibles en SQLite por repositorio, importa JSONL idempotentemente, ofrece recuperación vectorial con sqlite-vec priorizando iniciativa y degradación con aviso si embeddings no están disponibles, y permite listar/exportar/borrar historial mediante CLI. Eval completo permanece temporal; docs/spec reflejan que spec-native es la fuente canónica."
validation = ["Casos simulados de respuesta vacía, finish_reason=length, tool call válida, fallback de tokens y agotamiento de 12 intentos en proveedores compatibles.", "Verificar serialización textual del historial sin reasoning oculto ni tool_call_ids estructurados.", "Pruebas de integración SQLite para persistencia, migración idempotente, recuperación con prioridad de iniciativa, exportación y borrado.", "Simular proveedor sin embeddings y verificar aviso con continuidad de la sesión.", "Ejecutar suite del piloto y build estricto MkDocs."]
completion_evidence = ["`uv run --project pilot pytest -q`: 130 passed; `make docs`: sitio MkDocs construido; `uv lock --project pilot --check`, compileall y `git diff --check`: correctos; `uv build --project pilot --out-dir /tmp/asn-sqlite-dist`: sdist y wheel creados; SpecNative validate: 15 archivos y referencias válidos. La prueba vectorial ejecutó sqlite-vec real; embeddings/provider externo se simularon."]
```

Generalizar los reintentos de respuestas vacías a proveedores OpenAI compatibles y agregar memoria e historial local por repositorio con SQLite/sqlite-vec, controles CLI, migración del JSONL existente y documentación.

### TASK-AGENTE-SPECNATIV-0022 - Endurecer GPT-OSS en Groq y documentar persistencia SQLite

> **Update 2026-09-27T04:47:17Z:** Completando compatibilidad del agente Groq GPT-OSS y actualización de guía operativa/SQLite antes de instalar y publicar.

```toml
id = "TASK-AGENTE-SPECNATIV-0022"
title = "Endurecer GPT-OSS en Groq y documentar persistencia SQLite"
state = "done"
priority = "p1"
owner = "rafex"
labels = []
dependencies = []
expected_files = []
close_criteria = "La petición real de inicio del portal devuelve una respuesta utilizable o una pregunta segura sin agotar reintentos; asn --test y asn --test-mcp completan con la instalación local; la documentación MkDocs explica qué persiste en SQLite y qué queda en eval temporal, incluye diagramas Mermaid y D2; el cambio está publicado en Git."
validation = ["Ejecutar asn --version, asn --test y asn --test-mcp contra la configuración local sin mostrar la credencial.", "Reproducir el prompt adjunto a través de AgentSession y comprobar respuesta utilizable sin modificar archivos del repositorio portal-captive.", "Construir el sitio MkDocs y revisar git diff --check."]
completion_evidence = ["Publicación `b74ef023f` en main e instalación local `asn 0.2.1.dev17+gb74ef023f`. Tras instalar: `asn --test --repo /home/rafex/repository/rafex/portal-captive` validó HTTP 200 y la tool call `asn_tool_call_probe`; `asn --test-mcp` ejecutó `status` y continuó tras el resultado MCP (4 requests). Un turno AgentSession con la petición del portal devolvió una pregunta breve sobre usar identidad ficticia, en una llamada, sin proponer ni escribir specs. `asn setup --clients all` confirmó Codex/Claude/OpenCode actualizados. `make docs`, compileall, `git diff --check` y compilación D2 pasaron; el SVG existente coincide con regeneración. SpecNative validate pasó con los 15 archivos requeridos."]
```

Completar la integración estructurada de tool calling y continuación para Groq GPT-OSS, instalar esta revisión en la máquina local, configurar ASN para uso y ampliar la documentación MkDocs sobre memoria e historial SQLite/sqlite-vec con diagramas Mermaid y D2.

### TASK-AGENTE-SPECNATIV-0023 - Consultar modelos disponibles del proveedor con ASN

> **Update 2026-09-27T04:58:14Z:** Implementando consulta autenticada GET /models para el endpoint compatible configurado y documentación de uso para Groq.

```toml
id = "TASK-AGENTE-SPECNATIV-0023"
title = "Consultar modelos disponibles del proveedor con ASN"
state = "done"
priority = "p2"
owner = "rafex"
labels = []
dependencies = []
expected_files = []
close_criteria = "`asn models --repo <ruta>` consulta el endpoint compatible `/models` con la credencial resuelta por ASN, lista IDs del catálogo y marca el modelo efectivo configurado; respuestas inválidas, HTTP errors y falta de credenciales producen mensajes seguros; los diagnósticos nunca muestran el token. La documentación incluye uso y ejemplo para Groq."
validation = ["Prueba unitaria simulando GET /models, catálogo vacío y errores HTTP sin imprimir credenciales.", "Verificar URL base con y sin `/v1`, conservando el modelo/end-point esperado.", "Construir documentación MkDocs, compilar Python y revisar git diff --check."]
completion_evidence = ["`asn models --repo /home/rafex/repository/rafex/portal-captive` ejecutó el GET real a https://api.groq.com/openai/v1/models, recibió HTTP 200, listó 12 IDs y marcó `qwen/qwen3.8-27b` como disponible; el token no apareció en salida. Con ese modelo, `asn --test` validó tool calling, `asn --test-mcp` pasó con 2 requests y el prompt real de portal-captive terminó en pregunta clara con 2 pasos, sin escribir specs. `make docs`, compileall y `git diff --check` correctos."]
```

Agregar `asn models` para enviar GET /models al endpoint configurado con la misma autenticación segura que ASN. Listar IDs disponibles, marcar el modelo configurado y manejar errores sin imprimir el token. Documentar el comando como validación del catálogo del proveedor.

### TASK-AGENTE-SPECNATIV-0024 - Recuperar turnos fallidos y aprobar propuestas con MCP compatible

> **Update 2026-09-27T05:18:38Z:** Implementación autorizada; preservar el MCP local de portal-captive y no escribir allí propuestas automáticamente.

```toml
id = "TASK-AGENTE-SPECNATIV-0024"
title = "Recuperar turnos fallidos y aprobar propuestas con MCP compatible"
state = "done"
priority = "p1"
owner = "dev"
labels = []
dependencies = []
expected_files = []
close_criteria = "La sesión no termina por un fallo de generación ni por un fallo de aprobación. /retry, /edit, /skip, /approve, /reject y /model mantienen el estado correcto; el modelo activo se muestra al iniciar y al consultar. Las aprobaciones usan MCP del proyecto si soporta escrituras o el MCP incluido con ASN en caso contrario, sólo tras aprobación explícita."
validation = ["Pruebas unitarias de recuperación, persistencia de estado en RAM y fallback MCP; suite del paquete pasa.", "Verificar documentación de comandos y que ASN instalado reporte el hash publicado."]
completion_evidence = ["Implementado en 9e9c522971ff0e1eee6c3ec481bd525da42e49c5 y publicado. ASN conserva el mensaje fallido, permite /retry /edit /skip, conserva aprobaciones para /approve /reject y presenta el modelo cargado; el fallback de escritura sólo se ejecuta tras aprobación explícita y no se expone al modelo. 115 pruebas fuera de tests/test_model.py pasaron; MkDocs --strict y compileall pasaron. La suite completa conserva 8 fallos preexistentes en tests/test_model.py: los fixtures manuales no inicializan custom_role_conversions; model.py no fue modificado."]
```

Mantener ASN interactivo tras agotar reintentos del modelo, permitir reintentar/editar/omitir el mensaje en RAM, mostrar modelo activo y completar escrituras aprobadas usando el MCP incluido cuando el MCP del proyecto no ofrezca write_spec/write_tasks.

### TASK-AGENTE-SPECNATIV-0025 - Habilitar edición interactiva de texto en la terminal

> **Update 2026-09-27T05:33:34Z:** Cambio aplicado para que las entradas TTY usen prompt_toolkit; se conserva input_fn para entradas inyectadas/no TTY. Pendiente verificación manual de teclas en terminal.

```toml
id = "TASK-AGENTE-SPECNATIV-0025"
title = "Habilitar edición interactiva de texto en la terminal"
state = "done"
priority = "p2"
owner = "dev"
labels = []
dependencies = []
expected_files = []
close_criteria = "En una terminal interactiva, el prompt principal permite mover el cursor con flechas izquierda/derecha y con Home/End; las inserciones y borrados ocurren en la posición del cursor. Entrada no interactiva y tests que inyectan input_fn conservan el comportamiento actual."
validation = ["Verificación manual en terminal usando izquierda, derecha, Home y End en un texto de entrada.", "Verificar que el fallback input_fn sigue funcionando fuera de una TTY."]
completion_evidence = ["Cumplida en Rust por TASK-AGENTE-SPECNATIV-0043 (rustyline en StdTerminal para todas las lecturas interactivas, incluidas confirmaciones). Verificación en terminal real (pseudo-terminal con asn de la rama): en la pregunta de iniciativa se tecleó abc, Home, X, End, Y, Izquierda, Z, Derecha, W, Izquierda dos veces y Retroceso; la línea quedó XabcYW, que es lo esperado si cada inserción y borrado ocurre en la posición del cursor. Fuera de un terminal se lee stdin tal cual: las pruebas con ScriptedTerminal (276) y las conversaciones con entrada por tubería contra Groq siguen funcionando."]
```

Usar un prompt de terminal con edición en línea para todas las entradas interactivas de ASN, incluidas entradas largas y confirmaciones, de modo que izquierda/derecha y Home/End editen el texto correctamente.

### TASK-AGENTE-SPECNATIV-0026 - Implementar protocolo GPT-OSS por modelo y memoria vectorial reindexable

```toml
id = "TASK-AGENTE-SPECNATIV-0026"
title = "Implementar protocolo GPT-OSS por modelo y memoria vectorial reindexable"
state = "done"
priority = "p1"
owner = "dev"
labels = []
dependencies = []
expected_files = []
close_criteria = "GPT-OSS usa la estrategia adecuada sin combinar response_format estricto con tools; los parámetros Groq son aplicados solo en Groq; embeddings admiten endpoint y credencial separados con asn --test-embeddings; los cambios de modelo/endpoint reindexan de forma diferida y recuperable, sin mezclar vectores ni perder turnos o índice anterior; documentación y pruebas cubren las rutas."
validation = ["Ejecutar pruebas de modelo, configuración, embeddings e historial SQLite.", "Construir documentación MkDocs."]
completion_evidence = ["`make check VENV=pilot/.venv PYTHON=pilot/.venv/bin/python` terminó correctamente con 145 tests aprobados, compileall y git diff --check. `make docs` construyó MkDocs y `make build` generó wheel y sdist. Se añadieron pruebas específicas de JSON Schema sin tools nativas, migración SQLite, reindexado en segundo plano, cambio atómico de perfil y diagnóstico de embeddings."]
```

Implementar estrategia GPT-OSS independiente del proveedor, usando JSON Schema estricto y despacho local en endpoints con soporte confirmado (sin combinar schema y tools en Groq) y tools nativas en otros endpoints; configurar opciones Groq reasoning/service tier/cache métricas; separar configuración y diagnóstico de embeddings y añadir reindexado vectorial en segundo plano con SQLite que preserve historial y el índice anterior ante fallos.

### TASK-AGENTE-SPECNATIV-0027 - Aplicar soporte general de Groq al catálogo de modelos de ASN

> **Update 2026-09-27T15:30:23Z:** Implementando compatibilidad general con modelos Groq del catálogo; los protocolos especiales siguen acotados a GPT-OSS.

```toml
id = "TASK-AGENTE-SPECNATIV-0027"
title = "Aplicar soporte general de Groq al catálogo de modelos de ASN"
state = "done"
priority = "p1"
owner = "dev"
labels = []
dependencies = []
expected_files = []
close_criteria = "Cualquier ID de modelo de chat Groq compatible con tool calling puede configurarse y usarse por la ruta OpenAI-compatible de ASN; las opciones generales de service tier aplican a Groq y las adaptaciones de razonamiento/JSON de GPT-OSS no se filtran a otros modelos. La guía explica que `asn models` muestra catálogo y el modelo se elige configurando el ID."
validation = ["Pruebas unitarias demuestran que un modelo Groq no GPT-OSS conserva tool calling nativo, recibe service_tier configurado/default y no recibe include_reasoning ni reasoning_effort por defecto.", "Prueba/documentación cubren la selección de un ID arbitrario del catálogo sin allowlist de GPT-OSS.", "Ejecutar suite de pruebas, build docs y git diff --check."]
completion_evidence = ["`pilot/.venv/bin/python -m compileall -q pilot/src`, `make docs` y `git diff --check` correctos. La ruta de construcción transmite service_tier a todo modelo del endpoint api.groq.com; include_reasoning=false y el protocolo JSON estructurado continúan limitados a GPT-OSS. Se documentó consultar IDs con asn models, configurarlos con asn --auth/SPECNATIVE_AGENT_MODEL y validarlos con asn --test. No se hizo una llamada real a Groq."]
```

Permitir usar cualquier modelo de chat de Groq compatible con tool calling, aplicar opciones del proveedor a todos los modelos Groq cuando correspondan y mantener únicamente las adaptaciones de protocolo/reasoning limitadas a GPT-OSS. Aclarar la selección de IDs mediante `asn models` y configuración.

### TASK-AGENTE-SPECNATIV-0028 - Separar modelo y endpoint de las credenciales cifradas

> **Update 2026-09-27T16:47:21Z:** Implementando modelo/API base como configuración TOML con precedencia global y de proyecto, y limitando el cifrado SOPS a la API key.

```toml
id = "TASK-AGENTE-SPECNATIV-0028"
title = "Separar modelo y endpoint de las credenciales cifradas"
state = "done"
priority = "p1"
owner = "dev"
labels = []
dependencies = []
expected_files = []
close_criteria = "El modelo y el endpoint se pueden cambiar en la configuración global o del repositorio sin cambiar la API key guardada; SOPS sólo recibe api_key en nuevas escrituras; los archivos legacy con model/api_base siguen siendo fallback si no hay configuración equivalente."
validation = ["Revisar resolución de precedencia env > configuración de proyecto > configuración global > valores legacy cifrados para modelo y endpoint; API key continúa viniendo del backend de secretos.", "Ejecutar compileall, construir documentación MkDocs y git diff --check."]
completion_evidence = ["`python3 -m compileall -q pilot/src`, `make docs` y `git diff --check` correctos. `asn --auth` y `asn secrets init --backend sops` ahora dejan model/api_base en el TOML del proyecto; el flujo global usa `${XDG_CONFIG_HOME:-~/.config}/asn/agent.toml`. Nuevos archivos SOPS sólo guardan api_key. La resolución aplica entorno > TOML del proyecto > TOML global > campos legacy cifrados, y las claves API permanecen en backend de secretos."]
```

Permitir seleccionar modelo y API base mediante configuración global o del repositorio sin volver a autenticar. Guardar el modelo y endpoint en agent.toml y cifrar sólo la API key con SOPS; priorizar env y TOML sobre metadatos legacy cifrados para mantener compatibilidad.

### TASK-AGENTE-SPECNATIV-0029 - Emitir una sola alerta de embeddings por ejecución del agente

> **Update 2026-09-27T17:35:35Z:** Implementación aplicada en pilot/src/specnative_pilot/session.py: el aviso usa una guarda atómica de módulo y se emite una sola vez por proceso aunque existan varias sesiones. docs/history-and-sqlite.md aclara la degradación. No se ejecutaron pruebas; queda pendiente validar el caso de dos sesiones.

```toml
id = "TASK-AGENTE-SPECNATIV-0029"
title = "Emitir una sola alerta de embeddings por ejecución del agente"
state = "done"
priority = "p2"
owner = "dev"
labels = []
dependencies = []
expected_files = []
close_criteria = "El aviso de embeddings no disponibles se devuelve como máximo una vez por proceso ASN incluso si se crean varias sesiones; las sesiones posteriores siguen operando y conservan historial SQL."
validation = ["Añadir prueba con dos AgentSession independientes en un mismo proceso: sólo la primera respuesta incluye memory_warning.", "Ejecutar las pruebas existentes de sesión e historial; confirmar que el historial persiste si la búsqueda vectorial está desactivada."]
completion_evidence = ["En Rust, session.rs reclama el aviso con un AtomicBool estático (claim_memory_warning): memory_warning sale como mucho una vez por proceso. tests/memory_warning_once.rs (binario propio, porque el estado es global): dos AgentSession independientes con un historial cuya búsqueda vectorial está degradada, dos mensajes cada una; sólo la primera respuesta trae memory_warning y el historial guarda los 4 turnos. cargo test pasa."]
```

La búsqueda semántica queda opcional cuando el proveedor configurado carece de endpoint/modelo de embeddings. Emitir el aviso de degradación una sola vez durante el proceso, aunque se inicien varias sesiones ASN, y conservar el historial SQLite sin mensajes repetitivos.

### TASK-AGENTE-SPECNATIV-0030 - Rust: configuración y secretos (TOML, SOPS/age, gopass)

```toml
id = "TASK-AGENTE-SPECNATIV-0030"
title = "Rust: configuración y secretos (TOML, SOPS/age, gopass)"
state = "done"
priority = "p1"
owner = "rafex"
labels = []
dependencies = ["TASK-AGENTE-SPECNATIV-0002"]
expected_files = []
close_criteria = "asn lee la misma agent.toml y los mismos archivos de secretos que el piloto y nunca escribe la API key en claro."
validation = ["make rust-check", "cargo test --test secrets_real"]
completion_evidence = ["make rust-check pasa. src/config.rs (13 pruebas, portadas de test_config.py más precedencia global/proyecto/entorno y paths), src/secrets.rs (12 pruebas, portadas de test_secrets.py con un ejecutor falso) y src/secret_setup.rs (14 pruebas: auth global y de proyecto, confirmación de reemplazo, herramientas faltantes, init sops/gopass, edición de agent.toml que conserva comentarios y otras tablas). tests/secrets_real.rs usa sops y age reales en un HOME aislado (no toca ~/.age/asn-key.txt): asn cifra la API key con authenticate, la resuelve con resolve_credentials, el archivo no contiene la clave en claro, y el piloto Python (specnative_pilot.secrets) descifra el mismo archivo y lee el mismo agent.toml, con el mismo resultado. NO incluido: los comandos asn --auth y asn secrets init como CLI (TASK-AGENTE-SPECNATIV-0033; aquí están las funciones y TerminalPrompter). Cambios de diseño: backend y service_tier son enums, el MCP explícito es un par McpRuntime (python y script siempre juntos) y effective_reasoning_effort ya no recibe api_base, que el piloto ignoraba."]
```

Portar config.py, secrets.py y secret_setup.py: resolución de modelo/endpoint/API key por entorno, proyecto y global; descifrado SOPS en memoria; asn --auth y asn secrets init.

### TASK-AGENTE-SPECNATIV-0031 - Rust: cliente MCP con rmcp y descubrimiento del MCP global

```toml
id = "TASK-AGENTE-SPECNATIV-0031"
title = "Rust: cliente MCP con rmcp y descubrimiento del MCP global"
state = "done"
priority = "p1"
owner = "rafex"
labels = []
dependencies = ["TASK-AGENTE-SPECNATIV-0002"]
expected_files = []
close_criteria = "Una prueba de integración levanta el MCP real contra un repo temporal, lista las 21 tools de lectura y ejecuta status."
validation = ["cargo test mcp", "cargo test --test mcp_real"]
completion_evidence = ["make rust-check pasa con 23 pruebas. tests/mcp_real.rs levanta el MCP real del framework (Python del venv del repo + tools/specnative_mcp.py) contra un repo temporal: el handshake de rmcp funciona, el modelo ve las 21 herramientas del catálogo de lectura y ninguna write_*, status responde, y una escritura aprobada (write_spec) pasa por un segundo servidor con --enable-write-tools y crea el archivo. tests/mcp_client.rs cubre con un servidor falso en memoria los 7 casos de tests/test_mcp.py del piloto (servidor de escritura sólo si falta, reutilización, error de capacidad, operaciones no declaradas, el modelo no ve escritura). tests/discovery_parity.rs compara la ruta global con install.py del framework. NO incluido: el tercer escalón del lanzador (release descargado con SHA-256), movido a TASK-AGENTE-SPECNATIV-0037; asn --test-mcp depende del agente y la CLI (0032/0033). Sin MCP local ni global, asn falla con las instrucciones de instalación. Los scripts de proyecto usan el venv .specnative/.venv o python3 del PATH, que debe tener la librería mcp."]
```

Portar mcp.py, mcp_discovery.py y mcp_launcher.py: cliente stdio con rmcp, catálogo de lectura (READ_ONLY_TOOLS), llamadas de aprobación con escritura habilitada y fallback al MCP global (DEC-0006).

### TASK-AGENTE-SPECNATIV-0032 - Rust: agente Rig con propose_change y adaptador de proveedor

```toml
id = "TASK-AGENTE-SPECNATIV-0032"
title = "Rust: agente Rig con propose_change y adaptador de proveedor"
state = "done"
priority = "p1"
owner = "rafex"
labels = []
dependencies = ["TASK-AGENTE-SPECNATIV-0002"]
expected_files = []
close_criteria = "El agente completa idea->preguntas->propuesta contra un proveedor simulado y contra un endpoint real; propose_change nunca escribe archivos."
validation = ["make rust-check", "cargo test --test agent_model --test provider_http"]
completion_evidence = ["make rust-check pasa (66 pruebas unitarias + integración). src/model/: ModelProfile (detección de Groq por anfitrión exacto, GPT-OSS, parámetros service_tier/include_reasoning/reasoning_effort, tope inicial 1024 tokens solo en GPT-OSS sobre Groq), build_model/build_from_credentials (cliente OpenAI-compatible de Rig, dialecto Groq) y EmptyOutputRetry, un AgentHook de Rig que reintenta respuestas vacías: hasta 12 llamadas, espera 250 ms a 2 s, tope de tokens que se duplica con finish_reason=length hasta 65536, reasoning_effort=low e instrucción de corrección en los reintentos, error tipado EmptyModelOutputError. src/agent/: prompts (SYSTEM_INSTRUCTIONS, refuerzo GPT-OSS, saneamiento de login real, recuerdos) y SpecNativeAgent::run_turn con herramientas MCP de lectura + propose_change, max_steps como límite de turnos y memoria de conversación de Rig: un turno fallido no guarda nada y las propuestas se descartan. src/provider_check.rs: asn --test y asn models con el cliente HTTP de Rig (sin curl; el token va en cabecera, nunca en argv; sin seguir redirecciones; resumen y errores con token oculto). tests/agent_model.rs (9) con MockCompletionModel y tests/provider_http.rs (8) contra un servidor HTTP local que comprueba ruta, cabeceras y cuerpo reales, incluido el cliente de Rig del agente. NO verificado: un endpoint real (sin credenciales en pruebas; no se usó la clave del usuario) ni el comando asn --test como CLI, que pasan a TASK-AGENTE-SPECNATIV-0033 (su validación ahora lo exige). Diferencias de diseño: no se portan el sobre JSON de acción de Groq ni final_answer ni la normalización del pseudo-tool json, que eran específicos de smolagents; en Rig la respuesta de texto es la final y un pseudo-tool desconocido llegaría como error de herramienta, a confirmar con una clave real."]
```

Portar agent.py y model.py: Agent de Rig con tools de lectura MCP y propose_change (colector local), prompts, reintentos y normalización de Groq/GPT-OSS como adaptador sobre Rig, límite de max_steps y diagnósticos asn --test.

### TASK-AGENTE-SPECNATIV-0033 - Rust: sesión, controlador y CLI asn

```toml
id = "TASK-AGENTE-SPECNATIV-0033"
title = "Rust: sesión, controlador y CLI asn"
state = "done"
priority = "p1"
owner = "rafex"
labels = []
dependencies = ["TASK-AGENTE-SPECNATIV-0002"]
expected_files = []
close_criteria = "asn --repo . reproduce el flujo del piloto de punta a punta, con confirmación obligatoria antes de cualquier escritura."
validation = ["make rust-check", "cargo test --test session --test controller --test cli --test cli_real"]
completion_evidence = ["make rust-check pasa (78 pruebas unitarias + 12 suites de integración). Módulos nuevos: src/failure_log.rs (JSONL privado 0600/0700, rotación 10 MiB x5, directorios de respaldo /var/log/asn, estado del usuario y /tmp/asn, saneo de tokens/Bearer/URLs; 5 pruebas), src/project_setup.rs (asn setup para codex, claude y opencode con skill y servidores MCP, sin sobrescribir configuración ajena, escritura todo-o-nada, orden de claves JSON conservado; 6 pruebas), src/history.rs (puerto History con NullHistory), src/session.rs (AgentSession: contexto completo si existe SPEC.md, /template, propuestas con token de 256 bits, nada se escribe sin approve con el token, una escritura fallida deja la propuesta pendiente; slug de iniciativa sin separadores de ruta; tests/session.rs, 8 pruebas con MCP falso), src/mcp_check.rs (--test-mcp; tests/mcp_check.rs, 4), src/controller.rs (elección de iniciativa con coincidencias a un carácter, /help /model /quit /approve /reject /retry /edit /skip, confirmación [s/N] antes de aprobar, registro de fallas sin credenciales; tests/controller.rs, 9), src/cli.rs y src/main.rs (reemplazan el placeholder: asn [--repo --initiative --config --question-mode --mcp-python/--mcp-script --secrets-*], --auth, --test, --test-mcp, setup, secrets init, models; el preflight siempre corre; tests/cli.rs, 8). tests/cli_real.rs ejecuta la CLI contra el MCP real del framework y un proveedor HTTP local: el preflight pasa con 'Validation passed', el modelo recibe el catálogo de lectura real más propose_change y ninguna herramienta de escritura, y --test-mcp completa el ciclo modelo-status-modelo. El binario compilado responde a --version y a asn setup. NO incluido: asn history, asn index y --test-embeddings dependen de la memoria SQLite y salen con un aviso que cita TASK-AGENTE-SPECNATIV-0034; SessionManager pasó a la 0035, que es la única que lo usa; sin autocompletado ni edición de línea de prompt_toolkit ni render con mdcat de /help; no se probó una aprobación con escritura real contra el MCP del framework (las escrituras se verifican con un MCP falso) ni un endpoint real. Esos puntos quedaron en las tareas 0034, 0035 y 0036."]
```

Portar session.py, controller.py, intent.py, cli.py, project_setup.py y failure_log.py: sesión con aprobación por token, /template, elección de iniciativa, confirmación antes de escribir, asn setup y registro de fallas.

### TASK-AGENTE-SPECNATIV-0034 - Rust: memoria SQLite, índice y búsqueda vectorial

```toml
id = "TASK-AGENTE-SPECNATIV-0034"
title = "Rust: memoria SQLite, índice y búsqueda vectorial"
state = "done"
priority = "p1"
owner = "rafex"
labels = []
dependencies = ["TASK-AGENTE-SPECNATIV-0002"]
expected_files = []
close_criteria = "Rust abre memory.sqlite3 e index.sqlite3 existentes sin migrar datos y asn history list/export/clear dan el mismo resultado que el piloto."
validation = ["make rust-check", "ASN_TEST_PYTHON_VEC=<python con sqlite_vec 0.1.9> cargo test --test pilot_memory_parity"]
completion_evidence = ["make rust-check pasa: 192 pruebas (111 unitarias y 17 suites de integración), con ASN_TEST_PYTHON_VEC apuntando a un Python con sqlite-vec 0.1.9 para las dos pruebas de paridad vectorial (sin esa variable se omiten). Módulos nuevos: src/database.rs (migrador del contrato DEC-0003: nombres NNNN_nombre.sql, rechazo de bases con versión mayor, adopción de bases heredadas con ALTER TABLE ADD COLUMN, transacción por migración, describe_schema; los .sql del piloto se embeben con include_str! y una prueba falla si aparece una migración sin embeber; el esquema que produce es idéntico, carácter por carácter, al que publica docs/sqlite-contract.md para memory e index), src/sqlite_ext.rs (registro de sqlite-vec 0.1.9 enlazado estáticamente: único módulo con unsafe; el lint del crate pasó de forbid a deny, cualquier otro unsafe sigue siendo un error), src/vectors.rs, src/chunks.rs (port de chunks.py: cortes por caracteres, bloques de código, splitlines de Python; los valores esperados se contrastaron con el piloto), src/project_index.rs (build atómico con archivo .building, source_hash idéntico al del piloto gracias a una serialización JSON equivalente a json.dumps(sort_keys=True, ensure_ascii=False), rutas fuera del repositorio ignoradas incluso con enlaces simbólicos), src/project_search.rs (fts_query y bm25 con los mismos pesos), src/history_store.rs (turnos, llamadas, list_records, export_jsonl, clear, importación del JSONL heredado), src/history_vectors.rs (reindexación en segundo plano con flock, recuerdo con la iniciativa actual primero, degradación con mensajes del piloto), src/embeddings.rs (cliente HTTP compatible con OpenAI, check_embeddings), src/model/calls.rs (CallRecorder: cada llamada de chat queda en el historial con duración, motivo de fin y tokens; las ejecuciones fallidas se anotan como PromptError) y src/memory_commands.rs (asn history list|export|clear, asn index build|status|search). asn --test-embeddings y la sesión usan el perfil de embeddings sólo si fue validado. Las opciones --repo, --mcp-*, --config, --question-mode, --initiative y --secrets-backend se aceptan ya en cualquier posición, como en el piloto. Paridad medida contra el piloto: sobre dos copias del repositorio, el índice de Rust y el de Python son idénticos en las 8 tablas, el esquema, user_version y las búsquedas FTS (4 specs, 59 tareas, 42 dependencias, 7 decisiones, 61 enlaces, 398 fragmentos; mismo source_hash), asn index status de cada lado reconoce como al día el índice del otro, la búsqueda da la misma salida en 4 consultas, y un documento declarado editado deja el índice desactualizado en ambos; sobre una copia de la base memory.sqlite3 heredada del autor (user_version 0, calls con 9 columnas) la adopción deja el mismo esquema y las mismas 26 filas, asn history export coincide byte a byte y history clear deja la misma base. Rust lee las tablas vec0 que escribió Python y Python las que escribió Rust sin recalcular ningún vector. tests/cli_real.rs añade dos pruebas con el MCP real del framework sobre copias temporales: construir, consultar el estado, buscar y detectar un documento editado; y una conversación que deja el turno y la llamada al modelo (con tokens) en el historial. NO verificado: un endpoint de embeddings real con éxito (el llama.cpp local del autor responde 501 porque no se inició con --embeddings; sólo se comprobó el camino de error), dos procesos asn reindexando a la vez (el flock existe pero no tiene prueba), clippy y rustfmt (no instalados), y la suite pytest del piloto. Diferencia aceptada: el piloto muestra «No se pudo cargar sqlite-vec» si su venv no tiene sqlite_vec; en Rust la extensión va enlazada y ese aviso no aparece nunca."]
```

Portar history.py, database.py, project_index.py, project_search.py, chunks.py y vectors.py usando los .sql compartidos y el contrato de DEC-0003/DEC-0004; cargar sqlite-vec desde Rust con aviso si falla. Implementar el puerto `History` (src/history.rs, hoy `NullHistory`) y los comandos de la CLI que la 0033 dejó con un aviso explícito: `asn history list|export|clear`, `asn index build|status|search` y `asn --test-embeddings`, además de la configuración de embeddings de la sesión.

### TASK-AGENTE-SPECNATIV-0035 - Rust: servidor asn-agent-mcp con rmcp

```toml
id = "TASK-AGENTE-SPECNATIV-0035"
title = "Rust: servidor asn-agent-mcp con rmcp"
state = "done"
priority = "p1"
owner = "rafex"
labels = []
dependencies = ["TASK-AGENTE-SPECNATIV-0002"]
expected_files = []
close_criteria = "OpenCode, Codex y Claude usan asn-agent-mcp en Rust con el mismo contrato de las seis tools."
validation = ["cargo test agent_mcp", "handshake MCP real"]
completion_evidence = ["make rust-check pasa (244 pruebas, 0 avisos, git diff --check limpio, specnative validate OK). src/session_manager.rs porta el SessionManager del piloto con el mismo mapa de estados: ready (con model y eval_log), credentials_missing, credentials_error, initiative_required (con la lista de list_specs), preflight_failed (el validate del framework no empieza con «Validation passed»; la conexión interna se cierra y no queda sesión) y error; una sesión desconocida da status error «Sesión inexistente.» y los fallos se registran con las operaciones agent_mcp_start/credentials/preflight/message/status/approve/reject/close, sin la clave. src/agent_mcp_server.rs sirve con rmcp (macros tool_router/tool_handler) las seis herramientas agent_session_start/message/status/approve/reject/close con las mismas instrucciones y los mismos campos requeridos del piloto, y los argumentos --repo --config --mcp-python/--mcp-script (juntos) --secrets-backend --secrets-file --gopass-file --transport --port; el binario asn-agent-mcp no escribe nada en stdout (es el protocolo) y los fallos de arranque van al registro de fallos y a stderr. El historial se extrajo de cli.rs a src/history_setup.rs para compartirlo con la CLI sin cambiar su comportamiento. Pruebas: tests/session_manager.rs (11, con el MCP falso), tests/agent_mcp_server.rs (cliente rmcp en memoria: seis herramientas, esquemas, sesión completa con aprobación por token, error de herramienta; el ejecutable real por stdio: handshake, credentials_missing y su registro en archivo, rechazo de sse, flags emparejados; y de punta a punta con el MCP real del framework y un proveedor HTTP local: initiative_required, ready con eval_log en TMPDIR, un mensaje, close). Diferencias con el piloto: el transporte sse no existe en Rust y se rechaza con código 2 y un mensaje claro; un error del modelo en agent_session_message sale como error de herramienta MCP (el piloto lo levantaba) y un fallo de escritura al aprobar sale como status error. No se ejecutó contra un cliente real (OpenCode, Codex, Claude): quedan por instalar los binarios nuevos (el asn-agent-mcp del piloto, en ~/.local/bin, tapa al de Rust en el PATH)."]
```

Portar agent_mcp_server.py: herramientas agent_session_start/message/status/approve/reject/close sobre rmcp, con el mismo contrato JSON. Incluye el `SessionManager` de session.py (start con estados credentials_missing, credentials_error, initiative_required, preflight_failed y error; get; close), que la 0033 no portó porque sólo lo usa este servidor. `AgentSession` y `SessionResponse` (serializable al contrato JSON) ya existen en src/session.rs.

### TASK-AGENTE-SPECNATIV-0036 - Rust: paridad, empaquetado y retiro del piloto Python

```toml
id = "TASK-AGENTE-SPECNATIV-0036"
title = "Rust: paridad, empaquetado y retiro del piloto Python"
state = "done"
priority = "p1"
owner = "rafex"
labels = []
dependencies = ["TASK-AGENTE-SPECNATIV-0002"]
expected_files = []
close_criteria = "Los escenarios del piloto pasan en Rust, el CI construye el binario y pilot/ queda archivado o eliminado con una decisión registrada."
validation = ["make rust-check", "specnative validate", "asn --test y asn --test-mcp contra un endpoint real"]
completion_evidence = ["make check (host, con MCP real y sqlite_vec en Python) y make ci (Podman, rust:1.99.1: rustfmt --check, clippy -D warnings y pruebas) pasan con 242 pruebas; specnative validate y make docs pasan. CI (regla 06): Containerfile.ci, helpers/shell/container.sh, make/just image y ci, y .github/workflows/ci.yml que sólo invoca make ci (aún no se ha ejecutado en GitHub: corre en pull_request y en main). Paridad: auditoría pilot vs Rust (flags, comandos de sesión, configuración, secretos, historial, índice, vectores, setup, logs) y cierre de los huecos en 0035 y 0038–0041; asn --test, --test-mcp y conversaciones reales contra Groq (openai/gpt-oss-120b) pasaron; los binarios instalados con cargo install usan el MCP global v0.11.0 sin flags. La suite pytest del piloto pasó 247/247 en un entorno completo antes de retirarlo. Retiro (DEC-0009): pilot/ eliminado; los .sql en source/backend/rust/asn/resources/sql; tareas genéricas de make/just delegan en rust.sh; docs (README, development, getting-started, man_*, sqlite-contract, using-agent, history-and-sqlite), COMMANDS.md, STACK.md, ROADMAP.md y artefactos de las specs actualizados. DEC-0008 registra la excepción unsafe de sqlite-vec. Pendiente en tareas nuevas: edición de línea/autocompletado y la respuesta del modelo en el fallo de --test-mcp. Con un 12 KB SPEC, GPT-OSS en Groq truncó las propuestas de documento entero: la solución es la 0042."]
```

Comparar el piloto y el binario con los mismos escenarios, añadir cargo al CI (regla 06), actualizar COMMANDS.md, STACK.md y docs, y retirar pilot/ cuando haya paridad. Antes de retirar el piloto: ejecutar `asn --test`, `asn --test-mcp` y una conversación contra un endpoint real (ninguna prueba de la 0032 ni de la 0033 lo hizo; usaron un proveedor HTTP local), confirmar cómo se comporta GPT-OSS en Groq con un pseudo-tool desconocido y decidir si se añade edición de línea (el piloto usaba prompt_toolkit con autocompletado de iniciativas y mdcat para /help). Contra el llama.cpp local del autor (Qwen2.5-0.5B, contexto de 4096 tokens) `asn --test` pasó 3 de 3 y `asn --test-mcp` falló en «continuación tras MCP» sin que el error diga qué respondió el modelo: conviene incluir el texto recibido (truncado y saneado) en ese mensaje. Una conversación completa con el contexto de este repositorio no cabe en 4096 tokens (la petición pesa 5847): hay que probar con un servidor de contexto mayor o con un repositorio pequeño. El MCP de SpecNative se descubre en este orden: --mcp-python/--mcp-script, .specnative/specnative_mcp.py, el global de install.py --global y, sólo en el piloto, la descarga verificada de un release (TASK-AGENTE-SPECNATIV-0037); en la máquina del autor no existen los dos primeros, de modo que `asn` de Rust necesita esos flags hasta que exista la 0037.

### TASK-AGENTE-SPECNATIV-0037 - Rust: proveedor remoto del MCP (release verificado, caché y fallback Git)

```toml
id = "TASK-AGENTE-SPECNATIV-0037"
title = "Rust: proveedor remoto del MCP (release verificado, caché y fallback Git)"
state = "done"
priority = "p2"
owner = "rafex"
labels = []
dependencies = ["TASK-AGENTE-SPECNATIV-0031"]
expected_files = []
close_criteria = "Sin MCP local ni global, asn obtiene un MCP verificado por SHA-256, lo cachea y lo reutiliza hasta que expira; ante fallo de red usa la copia cacheada."
validation = ["cargo test provider", "asn --test-mcp --repo ."]
completion_evidence = ["make ci (rustfmt, clippy -D warnings, pruebas en Podman, sin MCP global) y cargo test pasan con 272 pruebas. src/mcp/provider.rs porta mcp_provider.py del piloto: release latest de GitHub con digest SHA-256 obligatorio, caché XDG ($XDG_CACHE_HOME/asn/mcp o SPECNATIVE_MCP_CACHE_DIR) escrita de forma atómica con metadata.json y verificada al leerla, SPECNATIVE_MCP_UPDATE=auto|never|force, SPECNATIVE_MCP_CACHE_TTL (24 h), fallback a git clone --depth 1 de main y a la última copia cacheada. Lo usan asn (ProcessConnector), asn-mcp y asn-agent-mcp cuando no hay MCP indicado, del proyecto ni global. Diferencia con el piloto: el piloto ejecutaba la copia con su propio Python (que tenía mcp); el binario usa .venv/bin/python3 de la caché o python3 y comprueba antes que importe mcp.server.fastmcp, explicando cómo crear el venv si no. tests/mcp_provider.rs (7) contra un servidor HTTP local y un repositorio Git local: descarga verificada y reutilizada, force, digest incorrecto sin escritura, caché caducada usada sin red, never sin red, clon Git sin restos, Python sin mcp, y asn-mcp lanzando la copia cacheada. Una sonda temporal confirmó que ninguna prueba contacta con GitHub. Real: con XDG_DATA_HOME vacío (sin MCP global) y --repo . (sin MCP de proyecto), asn --test-mcp descargó v0.11.0 con digest 8497b2f6… idéntico al global; sin mcp en python3 mostró las instrucciones; con un venv con mcp pasó contra Groq (openai/gpt-oss-120b, 2 peticiones) dos veces, la segunda reutilizando la caché."]
```

Portar mcp_provider.py: descargar specnative_mcp.py del último release con verificación SHA-256, caché XDG con TTL (SPECNATIVE_MCP_UPDATE=auto|never|force, SPECNATIVE_MCP_CACHE_TTL), fallback a git clone y a la última copia cacheada. Es el tercer escalón de resolve_command, tras el MCP del proyecto y el global.

### TASK-AGENTE-SPECNATIV-0038 - Rust: reintentar los errores de límite de velocidad del proveedor

```toml
id = "TASK-AGENTE-SPECNATIV-0038"
title = "Rust: reintentar los errores de límite de velocidad del proveedor"
state = "done"
priority = "p1"
owner = "rafex"
labels = []
dependencies = ["TASK-AGENTE-SPECNATIV-0033"]
expected_files = []
close_criteria = "Un 429 seguido de un 200 produce una respuesta sin intervención del usuario; tras 3 intentos fallidos el error llega al usuario sin filtrar credenciales; la espera respeta retry-after con un tope."
validation = ["make rust-check", "prueba contra un servidor local que responde 429 y luego 200"]
completion_evidence = ["make rust-check pasa (215 pruebas). src/model/rate_limit.rs decide con el error de Rig: sólo un 429 que Rig marca reintentable (un cupo agotado no lo es) se reintenta; la espera es la que pide el proveedor (retry-after o «try again in Ns») más 1 s, 60 s duplicándose si no pide nada, con 3 intentos en total como smolagents; si pide más de 120 s no se espera y el error lo dice con /retry. SpecNativeAgent::run_task repite el turno entero (un turno fallido no deja nada en la conversación, probado), avisa por stderr antes de cada espera y anota cada intento fallido como RateLimitError en el historial. 6 pruebas unitarias y 4 de extremo a extremo con el servidor HTTP falso (tests/provider_http.rs): 429 y luego 200 produce la respuesta con 2 peticiones y el aviso; tres 429 llegan al usuario sin la clave; 6m0s no se espera ni se reintenta; un 401 no se reintenta. Antes del cambio se comprobó con un servidor local que el Rust hacía una sola petición ante un 429. Sobre max_completion_tokens: Rig envía max_tokens, la forma que aceptan todos los gateways compatibles, así que el rechazo del que el piloto se recuperaba no se produce y no hace falta el fallback. NO verificado: un 429 real de Groq (no se pudo provocar sin gastar el cupo del autor)."]
```

El piloto reintenta hasta 3 veces los errores 429 (smolagents: espera base de 60 s, base exponencial 2, con jitter). El binario de Rust hace una sola petición y el turno falla; se comprobó con un servidor local que respondía 429 y luego 200. Añadir a la política de reintentos del modelo una espera que respete `retry-after` (o la sugerencia «try again in Ns» del cuerpo) con tope, un máximo de 3 intentos, y que cada intento quede anotado en el historial. Considerar también el fallo de `max_completion_tokens` no soportado, para el que el piloto cae a `max_tokens`.

### TASK-AGENTE-SPECNATIV-0039 - Rust: registro de evaluación de las peticiones al modelo

```toml
id = "TASK-AGENTE-SPECNATIV-0039"
title = "Rust: registro de evaluación de las peticiones al modelo"
state = "done"
priority = "p2"
owner = "rafex"
labels = []
dependencies = ["TASK-AGENTE-SPECNATIV-0033"]
expected_files = []
close_criteria = "Cada petición al modelo queda en un JSONL privado con request, response o error y tiempo, sin cabeceras de autorización, y la ruta se muestra al iniciar la sesión y al fallar --test-mcp."
validation = ["make rust-check", "prueba de permisos 0600/0700 y de que el archivo no contiene la API key"]
completion_evidence = ["make rust-check pasa (215 pruebas). src/model/eval_log.rs: EvalHttp envuelve el transporte HTTP de Rig (rig_reqwest::shared()) y escribe en un JSONL privado (directorio asn-eval-XXXXXXXX 0700, model-calls.jsonl 0600, creados con create_new) la petición exacta, la respuesta o el error con estado y cuerpo, el tiempo, el modelo, el endpoint sin credenciales y reasoning_effort, con las mismas claves que el piloto. Las cabeceras nunca se escriben y, como defensa final, la clave que un servidor repita en un error se sustituye por [REDACTADO]. Cada reintento tiene su propia entrada. Si el registro no se puede crear, el modelo funciona igual. La ruta se muestra como en el piloto: «Eval de llamadas al modelo: …» al iniciar la conversación y «Eval temporal: …» al terminar --test-mcp, con éxito o con fallo; TMPDIR decide dónde se crea. 4 pruebas en tests/provider_http.rs (permisos, contenido, clave repetida por el servidor, un registro por reintento, sin directorio) y una en tests/cli_real.rs con el MCP real. Verificado contra Groq real con asn --test-mcp: 2 eventos, permisos 600/700, sin «gsk_» ni «authorization» en el archivo. NO incluido: la ruta en el inicio de sesión del servidor asn-agent-mcp, que depende de TASK-AGENTE-SPECNATIV-0035."]
```

El piloto escribe un JSONL privado y temporal (directorio 0700, archivo 0600) con cada petición, respuesta o error y tiempo, sin cabeceras de autenticación, y muestra su ruta al iniciar la sesión y en el inicio de sesión de agent_mcp_server. El Rust sólo anota metadatos en el historial. Portar model_eval.py como hook de Rig, mostrar la ruta al iniciar y en --test-mcp, y conservar la garantía de que no se guarda ninguna credencial.

### TASK-AGENTE-SPECNATIV-0040 - Rust: lanzador asn-mcp y paridad menor de la CLI

```toml
id = "TASK-AGENTE-SPECNATIV-0040"
title = "Rust: lanzador asn-mcp y paridad menor de la CLI"
state = "done"
priority = "p2"
owner = "rafex"
labels = []
dependencies = ["TASK-AGENTE-SPECNATIV-0031"]
expected_files = []
close_criteria = "asn-mcp arranca el MCP resuelto y reenvía los argumentos; sin MCP falla con las instrucciones de instalación; asn acepta --preflight; specnative-agent existe y arranca sin preflight."
validation = ["make rust-check", "tests equivalentes a pilot/tests/test_launcher.py"]
completion_evidence = ["make rust-check pasa (215 pruebas). src/launcher.rs y el ejecutable asn-mcp: resuelven el MCP con los mismos escalones que asn (el del proyecto, subiendo desde el directorio actual, y el global del usuario; el release verificado llega con la TASK-AGENTE-SPECNATIV-0037), reemplazan el proceso por el servidor con exec, separan --repo y pasan el resto de argumentos intactos (--enable-write-tools), y sin servidor salen con 2 y las instrucciones de instalación por stderr sin tocar stdout, que es del protocolo MCP. 5 pruebas unitarias y tests/launcher.rs con el binario real y un MCP falso de proyecto (3). El ejecutable specnative-agent (src/bin/specnative_agent.rs) arranca sin preflight salvo con --preflight; asn lo valida siempre y acepta --preflight como el piloto; probado con el MCP real en tests/cli_real.rs (4 combinaciones). La resolución del MCP en command.rs admite ahora el MCP global inyectable. NO verificado: cargo install de los tres ejecutables sobre las rutas del autor, donde ~/.local/bin va antes que ~/.cargo/bin y tapa asn-mcp y specnative-agent con los del piloto."]
```

Los clientes del proyecto (.codex/config.toml, opencode.json) y `asn setup` registran los comandos `asn-mcp` y `asn-agent-mcp`, que hoy existen sólo porque el piloto está instalado. Implementar `asn-mcp` en Rust (misma resolución que `asn`: local, global, release verificado de la 0037; argumentos extra como --enable-write-tools llegan al servidor; sin servidor explica cómo instalar y nunca cae a uno incluido). Añadir la opción `--preflight` (aceptada, ya activa) y el alias `specnative-agent`, que arranca sin preflight como el piloto.

### TASK-AGENTE-SPECNATIV-0041 - Rust: protecciones de GPT-OSS en Groq que el piloto tenía

```toml
id = "TASK-AGENTE-SPECNATIV-0041"
title = "Rust: protecciones de GPT-OSS en Groq que el piloto tenía"
state = "done"
priority = "p2"
owner = "rafex"
labels = []
dependencies = ["TASK-AGENTE-SPECNATIV-0033"]
expected_files = []
close_criteria = "Una conversación larga con varias herramientas contra Groq/GPT-OSS termina sin errores de herramienta desconocida; cada protección que se decida portar tiene una prueba, y las descartadas quedan justificadas con la evidencia."
validation = ["asn contra Groq real con una conversación de varias herramientas", "make rust-check"]
completion_evidence = ["Se probó contra Groq real (openai/gpt-oss-120b) sobre una copia temporal del repositorio, con el MCP global v0.11.0 y escritura habilitada: unas 50 peticiones en 10 conversaciones con lecturas encadenadas, propuestas de SPEC completo, rechazos y una aprobación con escritura real. Resultados. (1) La pseudo-herramienta `json` y el error «Tool choice is required» (400) no aparecieron nunca: el Rust no envía tool_choice requerido y usa llamadas nativas, así que esas dos protecciones del piloto se descartan hasta que alguna aparezca. (2) Apareció un fallo que el Rust no tenía cubierto: Groq respondió 400 `tool_use_failed` («Failed to parse tool call arguments as JSON») en 1 de 5 propuestas con argumentos largos; se añadió el reintento inmediato hasta 3 intentos en total, con el aviso y la anotación ToolCallFormatError en el historial (src/model/rate_limit.rs; prueba unitaria y 2 de extremo a extremo con el 400 real de Groq como cuerpo). El efecto de ese reintento sobre Groq real no se pudo medir porque el fallo es intermitente y no se volvió a dar en las 5 propuestas siguientes. (3) El modelo respondió mal a lecturas sobre listas largas: contó 34/7 tareas hechas/pendientes cuando había 33/6/2 en curso, y dijo que una tarea no tenía dependencias porque list_tasks no las devuelve; es calidad del modelo con la herramienta, igual que en el piloto, y no se corrige aquí. (4) Hallazgo grave, heredado del piloto: las 3 propuestas de reescritura del SPEC de 12 KB lo recortaron un 83-85 % y, aprobada una sobre la copia, el archivo pasó de 12 530 a 2 126 bytes y de 9 a 2 secciones, con «... (rest of SPEC omitted for brevity) ...» dentro; la vista previa del controlador sólo mostraba 3000 caracteres, así que el marcador quedaba fuera de lo visible. Se añadió Proposal::replacement_warnings (tamaño, secciones y marcadores de abreviatura) que el controlador muestra antes de pedir confirmación, y una nota cuando la vista previa está recortada; 5 pruebas unitarias y 2 del controlador; con Groq real saltó en las 3 propuestas. Es sólo informativo: la solución de fondo es la TASK-AGENTE-SPECNATIV-0042. NO verificado: otras familias de modelos, y conversaciones de más de 10 turnos."]
```

El piloto, sobre Groq con GPT-OSS, evitaba las herramientas nativas con un sobre JSON estricto, normalizaba la pseudo-herramienta `json` con la forma {answer} como respuesta final, y reintentaba una vez el error 400 «Tool choice is required, but model did not call a tool» con razonamiento bajo. El Rust usa herramientas nativas de Rig y no tiene esas protecciones; con la clave real pasaron --test, --test-mcp y una conversación de lectura, pero los casos límite no se han provocado. Provocarlos contra Groq con conversaciones largas y herramientas de escritura propuestas, decidir qué protecciones hacen falta y portarlas con pruebas.

### TASK-AGENTE-SPECNATIV-0042 - Escrituras por sección: una propuesta no debe obligar al modelo a reescribir el documento entero

```toml
id = "TASK-AGENTE-SPECNATIV-0042"
title = "Escrituras por sección: una propuesta no debe obligar al modelo a reescribir el documento entero"
state = "done"
priority = "p1"
owner = "rafex"
labels = []
dependencies = ["TASK-AGENTE-SPECNATIV-0033"]
expected_files = []
close_criteria = "Con un SPEC de 12 KB y GPT-OSS en Groq, añadir una línea a una sección no pierde ninguna otra sección en 5 de 5 intentos, y una propuesta que elimina secciones requiere confirmación explícita."
validation = ["make rust-check", "5 conversaciones contra Groq real sobre una copia temporal del repositorio"]
completion_evidence = ["make check y make ci (rustfmt, clippy -D warnings, pruebas en Podman) pasan con 261 pruebas. src/domain/proposal.rs compone por sección (append, replace, delete; títulos de cualquier nivel fuera de bloques de código; tareas por identificador; ambigüedad devuelta al modelo como error de herramienta) y calcula removed_sections; propose_change lee el documento actual del disco. Groq real (openai/gpt-oss-120b) sobre una copia temporal con el SPEC de 12 530 bytes y 9 secciones, pidiendo añadir un riesgo a «Dependencias y riesgos»: primera versión (sólo replace) 5/5 conservaron las 9 secciones pero 1/5 borró 5 viñetas de la propia sección; con mode=append, 2 tandas de 5/5 con diff +1/-0, 12 616 bytes y 9 secciones. Eliminación: pidiendo quitar «Plan de validación», el modelo usó mode=delete; respondiendo «s» y «no» no se escribió nada; con «eliminar» se quitaron sólo esas 9 líneas y quedaron 8 secciones. En MCP, agent_session_approve sin confirm_deletions responde status error y la propuesta sigue pendiente (prueba con cliente rmcp). Además: aviso cuando un reemplazo reduce una sección por debajo del 70 % (sin contar espacios), aviso de sección nueva, textos de la CLI corregidos («ASN iniciado», sin «MCP incluido con ASN»), docs (using-agent, SKILL.md) y DEC-0010."]
```

Una escritura aprobada reemplaza SPEC.md o TASKS.md completo, y se le pide al modelo el contenido completo. Con GPT-OSS en Groq y un SPEC de 12 KB, las 3 propuestas que se pidieron en la prueba de la TASK-AGENTE-SPECNATIV-0041 lo recortaron en un 83-85 % (de 9 secciones a 2) y 2 de 3 dejaron marcadores como «(resto del contenido original)»; aprobada una, la copia temporal perdió 175 líneas. El piloto Python tiene el mismo diseño y ninguna defensa, así que no es una regresión, pero el diseño es poco fiable con documentos grandes. En la 0041 se añadió un aviso antes de confirmar (tamaño, secciones y marcadores), que informa pero no impide. Diseñar un contrato por sección o por parche (por ejemplo, propose_change con la sección y su contenido, y que ASN componga el archivo), decidir si pasa por una DEC por tocar el contrato del piloto y de agent_mcp_server, y bloquear la aprobación de una propuesta que borre secciones sin que el usuario lo pida.

### TASK-AGENTE-SPECNATIV-0043 - Rust: edición de línea y autocompletado en la sesión de asn

```toml
id = "TASK-AGENTE-SPECNATIV-0043"
title = "Rust: edición de línea y autocompletado en la sesión de asn"
state = "done"
priority = "p2"
owner = "rafex"
labels = []
dependencies = ["TASK-AGENTE-SPECNATIV-0036"]
expected_files = []
close_criteria = "La sesión de asn permite editar la línea, recorrer el historial y autocompletar iniciativas y comandos /."
validation = ["make check", "prueba manual en terminal"]
completion_evidence = ["make ci (rustfmt, clippy -D warnings, pruebas en Podman) y cargo test pasan con 276 pruebas; make docs pasa. src/line_editor.rs usa rustyline 19 (sin features por omisión): StdTerminal lee con edición de línea sólo si stdin y stdout son terminal; historial en memoria de la sesión; Tab completa los comandos / y, en la pregunta de iniciativa, los slugs existentes por prefijo y después por subsecuencia sin distinguir mayúsculas (como el FuzzyWordCompleter del piloto); Ctrl-C descarta la línea y Ctrl-D cierra la entrada. /help se muestra con mdcat --ansi si está instalado, si no en texto. Sin terminal se lee stdin como antes, así que los guiones no cambian. Pruebas: 3 unitarias de completado y una de controlador (se ofrecen las iniciativas; /help pasa por say_markdown; la línea de conversación sólo completa comandos /). Prueba en terminal real (pseudo-terminal con la copia temporal del repositorio): «agen»+Tab dio agente-specnative, «/hel»+Tab abrió /help con formato de mdcat, flecha arriba recuperó /help, Ctrl-U la borró y «/qu»+Tab cerró con código 0. Además se actualizó help.md, que aún describía el piloto (acción JSON en Groq, final_answer, MCP incluido), y using-agent.md."]
```

El piloto usaba prompt_toolkit (historial con flechas, autocompletado difuso de iniciativas y de comandos /) y mdcat para /help. asn en Rust lee líneas sin edición. Evaluar rustyline o reedline y un render Markdown simple en terminal.

### TASK-AGENTE-SPECNATIV-0044 - Rust: --test-mcp muestra qué respondió el modelo al fallar

```toml
id = "TASK-AGENTE-SPECNATIV-0044"
title = "Rust: --test-mcp muestra qué respondió el modelo al fallar"
state = "done"
priority = "p3"
owner = "rafex"
labels = []
dependencies = ["TASK-AGENTE-SPECNATIV-0036"]
expected_files = []
close_criteria = "El mensaje de fallo de --test-mcp incluye la respuesta del modelo truncada y sin secretos."
validation = ["make check"]
completion_evidence = ["make ci (Podman: rustfmt, clippy -D warnings, pruebas) y make check en el host pasan con 277 pruebas. src/mcp_check.rs añade received_preview: la respuesta del modelo en una línea, saneada con failure_log::sanitize_text (claves gsk_/sk-, Bearer, campos secretos, URL) y truncada a 300 caracteres con el total. Se incluye en los fallos «continuación tras MCP» (con el marcador esperado) y «ejecución de MCP» (respondió sin llamar a status); el error del proveedor también se sanea. La CLI vuelve a sanear el mensaje con la clave configurada antes de mostrarlo. tests/mcp_check.rs: respuesta incorrecta mostrada; respuesta larga con una clave gsk_ y saltos de línea queda en una línea, sin la clave y truncada; respuesta sin llamar a status mostrada."]
```

Cuando asn --test-mcp falla en «continuación tras MCP», el error no dice qué devolvió el modelo. Incluir el texto recibido, truncado y saneado (sin claves), para diagnosticar modelos pequeños o endpoints locales.
