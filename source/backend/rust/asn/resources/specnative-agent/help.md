# Ayuda de ASN

ASN te ayuda a definir o refinar una iniciativa SpecNative. Escribe la idea con
tus propias palabras y responde las preguntas para aclarar problema, usuarios,
alcance y criterios de aceptación. La conversación por sí sola no cambia
archivos.

## Comandos de sesión

| Comando | Acción |
| --- | --- |
| `/help` | Mostrar esta ayuda. |
| `/template` | Listar las plantillas de spec disponibles. |
| `/template <nombre>` | Solicitar una plantilla por nombre; ASN muestra el alcance y pide confirmación antes de aplicarla. |
| `/model` | Mostrar el identificador del modelo cargado para esta sesión. |
| `/retry` | Reintentar el último mensaje si se agotaron los intentos del modelo. |
| `/edit` | Reemplazar el mensaje fallido; luego usa `/retry`. |
| `/skip` | Descartar el mensaje fallido y continuar la sesión. |
| `/approve` | Reintentar una aprobación cuya escritura o validación falló. |
| `/reject` | Descartar una propuesta pendiente cuya aplicación falló. |
| `/quit` o `/exit` | Cerrar la sesión. |

Al iniciar, escribe el slug de una iniciativa existente para ver sugerencias y
completarlo, o escribe uno nuevo. ASN busca slugs bajo `spec-native/specs/` y
`spec-native/tasks/`. Si el slug nuevo difiere por una sola letra de uno
existente, ASN lo advierte y pide confirmación antes de crear una iniciativa
distinta.

En una terminal interactiva, la línea se edita con las flechas, `Home`/`End` y
los atajos habituales (`Ctrl-A`, `Ctrl-E`, `Ctrl-U`, `Ctrl-W`); las flechas
arriba y abajo recorren lo escrito en la sesión y `Tab` completa los comandos `/`
y, al elegir iniciativa, los slugs existentes (por prefijo o por letras en orden:
`mapi` encuentra `migrar-api`). `Ctrl-C` descarta la línea y `Ctrl-D` cierra la
entrada. Si `mdcat` está instalado, esta ayuda se muestra con formato.

Cuando ASN tenga suficiente información, presentará una propuesta. Si el
documento ya existe, la propuesta cambia sólo una sección (la añade al final,
la reemplaza o la elimina) y ASN conserva el resto; la revisión muestra sólo la
sección afectada y avisa si un reemplazo la reduce mucho. Confirma sólo después
de revisarla; responder sí la aplica y cualquier otra respuesta la rechaza sin
modificar archivos. Si la propuesta elimina secciones, además hay que escribir
`eliminar`. Una propuesta pendiente debe resolverse antes de enviar otro
mensaje.

Si se agotan los intentos del modelo, ASN mantiene abierta la sesión y conserva
el mensaje fallido sólo en memoria durante esa sesión. Usa `/retry`, `/edit` o
`/skip`; mientras exista ese turno pendiente, ASN no acepta mensajes nuevos para
evitar perder el contexto. Cada `/retry` ejecuta el límite normal de intentos.
`/model` muestra el modelo cargado al iniciar; cambiar configuración requiere
iniciar una sesión nueva.

El modelo sólo usa herramientas de lectura del MCP de SpecNative. Para aplicar
la propuesta que confirmaste, ASN abre el MCP con `--enable-write-tools` sólo
para esa operación; esas herramientas nunca se ofrecen al modelo. La propuesta
se conserva si la escritura o validación falla: `/approve` vuelve a intentarlo
y `/reject` la descarta.

Las plantillas se aplican únicamente con `/template <nombre>` y después de una
confirmación explícita. Mencionarlas en una conversación normal no las ejecuta.

## Configuración y errores

Si falta el modelo o la credencial, configura `[agent].model` y `api_key_env` en
`agent.toml`, o usa `SPECNATIVE_AGENT_MODEL` y `OPENAI_API_KEY`. Ejecuta
`asn --auth` para guardar modelo y endpoint en TOML y cifrar sólo la API key.
Para endpoints compatibles alternativos,
configura también `SPECNATIVE_AGENT_API_BASE`.

Cada sesión conserva un eval local temporal con el cuerpo completo de cada
petición conversacional, la respuesta o error del proveedor y la duración. ASN
muestra la ruta al iniciar. Incluye el contexto enviado y puede contener datos
sensibles; el directorio tiene permisos privados y el sistema operativo elimina
los temporales según su política. No registra headers de autenticación ni el
token. `asn --test` no se incluye en este eval; `asn --test-mcp` sí genera
un eval del ciclo de diagnóstico.

Todos los proveedores usan tool calling nativo. GPT-OSS se detecta por el nombre
del modelo; en Groq ASN manda `include_reasoning=false` sólo para GPT-OSS y
`service_tier=auto` para cualquier modelo Groq (las opciones válidas se
configuran en `[agent].service_tier`). Un límite de velocidad (HTTP 429) se
reintenta hasta tres veces respetando `retry-after`. SQLite registra tokens
cacheados si el proveedor los devuelve. `asn --test` comprueba tool calling
antes de iniciar.

`asn --test-mcp --repo .` valida también el ciclo completo con el servidor
MCP configurado. Ofrece al modelo el catálogo real de herramientas MCP de sólo
lectura; la prueba pide que llame a `status` y que continúe con la respuesta.
Hace llamadas reales al modelo,
puede consumir cuota y muestra la etapa del error, el número de peticiones y la
ruta del eval temporal. Si un proveedor OpenAI-compatible devuelve una
respuesta vacía, ASN repite el mismo paso hasta 12 llamadas totales, sin
consumir pasos del agente. Usa backoff exponencial de 250 ms hasta 2 s y
`reasoning_effort=low` en los reintentos; parte de 1024 tokens y duplica el
límite cuando `finish_reason=length`, hasta 65 536. Si el endpoint rechaza
`max_completion_tokens`, ASN prueba `max_tokens`. Al agotarlos, detiene el
turno. El campo `reasoning` nunca se usa como respuesta.

Por defecto, SQLite guarda turnos visibles y metadatos resumidos de llamadas
por repositorio en `.specnative/agent/memory.sqlite3`; los requests/responses
completos del eval quedan en temporales privados. Administra los registros con
`asn history list`, `asn history export` y `asn history clear`. `asn index build` y `asn index status` mantienen un índice derivado de `spec-native/`. Configura
`[agent].embedding_model` o `SPECNATIVE_AGENT_EMBEDDING_MODEL` para los
embeddings; endpoint y clave pueden ser independientes mediante
`embedding_api_base`/`embedding_api_key_env`. Ejecuta `asn --test-embeddings`
para validar y habilitar el perfil. sqlite-vec reindexa en segundo plano y
conserva el historial SQL y el índice anterior ante fallos.

## Ayuda de desarrollo

Desde el repositorio del agente, `make help` o `just help` muestran las tareas
disponibles. Los comandos `make docs` y `make serve` construyen y sirven el sitio
de documentación local.
