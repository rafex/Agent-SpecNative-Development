# SPEC.md

```toml
artifact_type = "spec"
id            = "SPEC-0002"
state         = "active"
owner         = "rafex"
created_at    = "2026-12-15"
updated_at    = "2026-12-15"
replaces      = "none"
related_tasks = ["TASK-CONTEXTO-EFICIEN-0001", "TASK-CONTEXTO-EFICIEN-0002", "TASK-CONTEXTO-EFICIEN-0003", "TASK-CONTEXTO-EFICIEN-0004", "TASK-CONTEXTO-EFICIEN-0005", "TASK-CONTEXTO-EFICIEN-0006"]
related_decisions = ["DEC-0002"]
artifacts     = ["../SpecNative-Development/tools/specnative_mcp.py", "../SpecNative-Development/Template-Project-Agents-AI/AGENTS.md", "pilot/src/specnative_pilot/mcp_server.py"]
validation    = ["python3 measure_context.py", "pytest -q pilot/tests", "specnative validate"]
```

## Resumen

Reducir el costo de contexto con que un agente arranca una sesión SpecNative y
hacer el framework utilizable por personas que no son arquitectos de TI,
conservando los mismos artefactos canónicos.

## Problema

Hoy el framework está pensado para arquitectos con mucho conocimiento previo, y
el agente paga un costo alto antes de empezar a trabajar. Medición del
2026-12-15 (tokens estimados como caracteres/4; sirve para comparar, no como
cifra exacta):

| Concepto | Tokens aprox. |
|---|---|
| Esquema del MCP (33 tools, 12 prompts, 13 resources) | 6 900 |
| `AGENTS.md` | 2 100 |
| `context_snapshot()` sin iniciativa | 2 600 |
| `context_snapshot("agente-specnative")` | 17 200 |
| Arranque típico con una iniciativa activa | ~26 000 |

- La spec y las tareas de la iniciativa son ~14 600 de los 17 200 tokens del
  snapshot y se vuelcan completas.
- `AGENTS.md` repite la tabla de herramientas que el MCP ya publica.
- El MCP existe en dos copias casi idénticas (framework y fork del agente, unas
  120 líneas de diferencia sobre ~3 450).
- Para empezar hay que conocer el vocabulario (initiative, DEC/ARCH/CONV,
  perfiles `context/spec/team/platform`) y el único archetype built-in es
  `java-hexagonal`.

## Objetivo

Un agente arranca con una iniciativa activa usando una fracción del contexto
actual y pide el detalle sólo cuando lo necesita. Una persona sin experiencia
en arquitectura puede iniciar un proyecto con tres artefactos y sin aprender el
vocabulario completo. Los artefactos y su semántica no cambian.

## Alcance

Incluye:

- Contexto por niveles: `brief()` (L0), detalle de lo activo (L1) y detalle
  bajo demanda por referencia o tag (L2).
- `context_snapshot` con presupuesto de tokens.
- `AGENTS.md` mínimo del template que enruta y no duplica el esquema del MCP.
- Una sola implementación del MCP, la del framework, consumida por el agente.
- Superficie de herramientas por perfil.
- Perfil de instalación `starter` y conversación en lenguaje llano en `asn`.
- Un script de medición reproducible usado como prueba de aceptación.

Excluye:

- Vistas visuales o dashboard (se evaluarán después con el índice generado).
- Cambiar el formato de specs, tareas o decisiones existentes.
- Instalar SpecNative en el repositorio del framework.
- Un modelo de tokenización exacto.

## Requisitos funcionales

- RF-1: `brief()` devuelve proyecto, iniciativa activa, tarea en curso y
  siguiente acción, y no incluye cuerpos de spec ni de tareas.
- RF-2: `context_snapshot(initiative, budget_tokens)` respeta el presupuesto,
  prioriza tareas no `done`, resume lo omitido y lista las referencias para
  pedirlo con `read_spec` o `read_context_artifact`.
- RF-3: El `AGENTS.md` del template enruta a `brief()` y a `spec-native/` sin
  tabla de herramientas.
- RF-4: El agente usa el MCP que el framework despliega (el global que instala
  `install.py --global`) y no mantiene un fork ni una copia. La versión no se
  fija en el agente: exige por capacidad las herramientas que necesita
  (DEC-0006).
- RF-5: Un perfil de herramientas reducido expone sólo las operaciones básicas;
  el perfil completo sigue disponible.
- RF-6: El perfil `starter` instala sólo PRODUCT, SPEC y TASKS más lo mínimo
  para que el agente funcione.
- RF-7: `asn` conduce el flujo de `starter` sin exigir los términos DEC, ARCH,
  CONV ni "initiative" al usuario.

## Requisitos no funcionales

- RNF-1: La medición es reproducible con un solo comando y reporta tokens por
  concepto.
- RNF-2: Los cambios son retrocompatibles: repositorios existentes siguen
  pasando `specnative validate` y `context_snapshot()` sin argumentos conserva
  su contrato o lo documenta como cambiado.
- RNF-3: La capa para novatos sólo traduce; no crea una segunda fuente de
  verdad (ver DEC-0002).

## Criterios de aceptación

Las metas siguen siendo propuestas hasta confirmar la línea base en la TASK-0001.

- Given un repo con iniciativa activa, When se pide `context_snapshot` con el
  presupuesto por defecto, Then pesa ≤ 4 000 tokens (hoy ~17 200).
- Given el template, When se mide `AGENTS.md`, Then pesa ≤ 700 tokens (hoy ~2 100).
- Given una sesión nueva, When el agente llama a `brief()`, Then recibe ≤ 400 tokens.
- Given el perfil `basic`, When se lista el esquema del MCP, Then expone sólo las
  herramientas y prompts que el `AGENTS.md` del template manda usar (12 tools y
  3 prompts) y su esquema pesa menos de la mitad del completo. La meta original
  era ≤ 8 tools; se ajustó el 2026-12-15 porque con 8 el `AGENTS.md` nombraría
  herramientas inexistentes en el perfil.
- Given un repo existente, When se actualiza el framework, Then
  `specnative validate` sigue pasando.
- Given una persona sin conocimientos de SpecNative, When ejecuta `asn` con el
  perfil `starter`, Then obtiene PRODUCT, SPEC y TASKS válidos sin usar los
  términos DEC, ARCH ni CONV.

## Dependencias y riesgos

- El framework y el agente están en repositorios distintos; el cambio en el
  framework debe publicarse antes de fijar su versión en el agente.
- Riesgo: un resumen automático omite algo que la tarea necesitaba. Mitigación:
  el snapshot lista siempre las referencias omitidas.
- Riesgo: la capa de novatos esconde conceptos y diverge de los artefactos.
  Mitigación: DEC-0002; sólo traduce.
- La sesión activa de TASK-AGENTE-SPECNATIV-0029 no se toca; esta iniciativa no
  usa `checkpoint` hasta que esa sesión termine.

## Plan de ejecución

1. TASK-0001: medición reproducible dentro del framework.
2. TASK-0002: `brief()` y snapshot con presupuesto.
3. TASK-0003: `AGENTS.md` mínimo.
4. TASK-0004: un solo MCP.
5. TASK-0005: herramientas por perfil.
6. TASK-0006: perfil `starter` y conversación llana.

## Plan de validación

- El script de medición corre antes y después de cada tarea y su salida se
  registra como evidencia.
- Pruebas unitarias nuevas por cada herramienta cambiada.
- `specnative validate` sobre el template y sobre este repo.
