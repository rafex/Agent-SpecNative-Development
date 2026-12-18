---
title: asn
description: Referencia del CLI ASN, credenciales y configuración.
tags: [referencia, asn, agente]
---

# `asn`

## Propósito

Inicia el agente interactivo de SpecNative usando el repositorio actual como
destino. No requiere `Justfile` ni archivos de integración en el proyecto.

## Configuración

```bash
export SPECNATIVE_AGENT_MODEL="nombre-del-modelo"
export OPENAI_API_KEY="..."
# Opcional; usa los valores admitidos por el proveedor, por ejemplo low
export SPECNATIVE_AGENT_REASONING_EFFORT="low"
# Perfil opcional e independiente de embeddings
export SPECNATIVE_AGENT_EMBEDDING_MODEL="nomic-embed-text-v1.5"
export SPECNATIVE_AGENT_EMBEDDING_API_BASE="https://api.example.test/v1"
export SPECNATIVE_AGENT_EMBEDDING_API_KEY_ENV="EMBEDDINGS_API_KEY"
# Opcional para cualquier modelo de chat Groq
export SPECNATIVE_AGENT_SERVICE_TIER="auto"
```

Al iniciar, `asn` comprueba que el modelo y la API key estén disponibles. Si
faltan, indica las variables que se pueden exportar en el entorno de usuario o
sistema y recomienda `asn --auth`.

El esfuerzo de razonamiento puede configurarse en `[agent].reasoning_effort` de
`.specnative/agent.toml` o con `SPECNATIVE_AGENT_REASONING_EFFORT`; la variable
de entorno tiene prioridad. ASN pasa el valor configurado tanto al agente como
a `asn --test`. Para GPT-OSS, en cualquier proveedor, si no se define ASN usa
`low`; los demás modelos conservan el valor predeterminado del proveedor. Todos
los modelos usan tool calling nativo.

La memoria local está activa por defecto. `embedding_model` configura el modelo
que produce vectores. `embedding_api_base` y `embedding_api_key_env` permiten
usar endpoint y clave independientes; si se omiten, se reutilizan los valores
del chat. Si el endpoint no pide clave (un servidor local), declara
`embedding_no_api_key = true`, `SPECNATIVE_AGENT_EMBEDDING_NO_API_KEY=true` o
la opción `--embedding-no-api-key`: ASN no busca credencial y envía las
peticiones sin cabecera `Authorization`. Ejecuta `asn --test-embeddings` para validar la integración sin
imprimir la clave ni el vector. ASN registra la huella validada y sólo habilita
ese perfil. Al cambiarlo, vuelve a ejecutar la prueba; conserva el índice previo
y construye uno nuevo en segundo plano, y sólo activa el nuevo al terminar.
Para desactivar toda persistencia, configura
`SPECNATIVE_AGENT_HISTORY=false`.

La guía [Memoria e historial en SQLite](history-and-sqlite.md) documenta el
esquema, el ciclo de almacenamiento, la recuperación de contexto y los
diagramas Mermaid y D2.

```bash
asn --auth                  # credenciales globales del usuario
asn --auth --repo .         # credenciales para el proyecto actual
```

El asistente solicita el modelo, una API base opcional y una API key oculta.
Guarda el modelo y el endpoint en texto claro en `agent.toml`; sólo la API key
se cifra con SOPS/age. La configuración global vive en
`${XDG_CONFIG_HOME:-~/.config}/asn/agent.toml`, junto con la clave cifrada en
`agent.secrets.yaml`; la configuración de proyecto vive en
`.specnative/agent.toml` y `.specnative/agent.secrets.yaml`. La identidad age
se crea una vez en
`~/.age/asn-key.txt` con permisos privados. Si ya existe un archivo cifrado,
ASN pide confirmación antes de reemplazarlo.

Si faltan `sops` o `age`, ASN muestra cómo instalarlos para el sistema detectado
y termina sin instalar paquetes.

Para guardar las credenciales sin exportarlas en cada terminal, elige uno de
estos backends:

```bash
asn secrets init --repo . --backend sops
asn secrets init --repo . --backend gopass
```

`sops` usa `.specnative/agent.secrets.yaml` cifrado con age. ASN necesita los
binarios `sops` y `age`, y respeta `.sops.yaml` o `SOPS_AGE_RECIPIENTS`.
Descifra el documento sólo en memoria.

`gopass` usa `.specnative/agent.gopass.toml`, que contiene referencias y no
secretos. El comando de inicialización muestra los `gopass insert` necesarios.

Con el backend `auto` (predeterminado), ASN busca primero los secretos del
proyecto (SOPS y luego gopass), después el archivo SOPS del usuario y por
último las variables de entorno. Si detecta un archivo de secretos pero no
puede leerlo, termina con error y no cambia silenciosamente de backend.

También puedes seleccionar el backend por ejecución:

```bash
asn --repo . --secrets-backend sops
asn --repo . --secrets-backend gopass
asn --repo . --secrets-backend none
```

El repositorio debe tener contexto SpecNative válido. `asn` ejecuta el
preflight antes de iniciar el modelo y termina sin escribir si falla.

## Historial

SQLite conserva metadatos resumidos de llamadas y turnos visibles en
`.specnative/agent/memory.sqlite3`, fuera de Git. El eval que contiene los
requests y responses completos sigue en temporales privados.

```bash
asn history list --repo .
asn history export --repo . --output /tmp/asn-history.jsonl
asn history clear --repo .          # solicita confirmación
asn history clear --repo . --yes     # confirma sin interacción
```

## Índice del proyecto

Una segunda base, `.specnative/agent/index.sqlite3`, guarda una copia
consultable de `spec-native/`: specs, tareas, dependencias, decisiones y sus
vínculos. No es fuente de verdad (los Markdown lo siguen siendo): se reconstruye
entera y se puede borrar sin perder nada.

```bash
asn index build --repo .     # reconstruye el índice de forma atómica
asn index status --repo .    # termina con 0 si está al día y con 1 si no
asn index search "dependencias entre tareas" --repo .   # busca por palabras
asn index search "cómo se cancela una reserva" --mode meaning --repo .  # por significado
asn index eval source/backend/rust/asn/resources/search_eval/queries.json --repo .  # mide la búsqueda
```

Con un perfil de embeddings validado (`asn --test-embeddings`), `asn index build`
también vectoriza cada fragmento: el documento, sus títulos y sus párrafos. Los
vectores se guardan en una caché por hash del texto y perfil que sobrevive a las
reconstrucciones, así que reconstruir sin cambios no hace ninguna petición y un
documento editado sólo envía sus fragmentos nuevos. Si el endpoint falla, el
índice queda construido para buscar por palabras y el siguiente `build` continúa
desde lo que ya estaba en la caché.

`--mode` elige la búsqueda en `index search` e `index eval`: `words` (por
palabras), `hybrid` (palabras y significado fusionados por rangos recíprocos),
`meaning` (por significado: los documentos más cercanos, luego sus títulos y
luego sus párrafos) o `meaning-flat` (por significado, sólo entre los
párrafos). Sin `--mode` la búsqueda es híbrida si el índice tiene vectores de un
perfil validado y, si no, por palabras con un aviso. La medición que lo decidió
está en [Búsqueda en el índice del proyecto](semantic-search.md). Algunos modelos esperan una instrucción
delante de cada consulta; se configura con `[agent].embedding_query_prefix` o
`SPECNATIVE_AGENT_EMBEDDING_QUERY_PREFIX` y no se aplica a los documentos.

Un servidor local de llama.cpp sirve embeddings con `--embedding` (por ejemplo,
`llama-server -m Qwen3-Embedding-0.6B-Q8_0.gguf --embedding --pooling last --port
8081`). Configura `embedding_api_base = "http://127.0.0.1:8081/v1"` y
`embedding_no_api_key = true`:

```bash
export SPECNATIVE_AGENT_EMBEDDING_MODEL=qwen3-embedding
export SPECNATIVE_AGENT_EMBEDDING_API_BASE=http://127.0.0.1:8081/v1
export SPECNATIVE_AGENT_EMBEDDING_NO_API_KEY=true
asn --test-embeddings && asn index build
```

`asn index search` devuelve los párrafos que mejor coinciden, con su documento y
su título, sin abrir los archivos completos y sin llamar a ningún modelo. Cada
documento se guarda en tres niveles enlazados (el documento, sus títulos y los
párrafos de cada título) y la búsqueda por palabras recorre los párrafos. El
índice detecta también los cambios en el texto de los documentos, no sólo en sus
metadatos.

`asn index eval` mide la búsqueda con un conjunto de consultas en JSON. Cada
consulta indica los fragmentos que deberían salir: el documento y, si se quiere,
el comienzo de su ruta de títulos. El comando informa cuántas aciertan en el
primer resultado y entre los cinco primeros, el MRR y qué consultas fallaron. El
conjunto del proyecto está en `resources/search_eval/queries.json` del crate; sus
pruebas exigen al menos 20 consultas y que ninguna copie cuatro palabras
seguidas del documento que debe encontrar.

Se alimenta de `export_index(detailed=True)` del MCP del framework. Con un MCP
que aún no lo ofrece, indexa las specs y avisa de lo que falta.

Antes de iniciar una sesión puedes comprobar la URL, el modelo y el token con:

```bash
asn --test
asn --test-embeddings
asn --test --repo /ruta/al/proyecto
```

ASN resuelve las mismas credenciales que usa el agente y hace una única
petición corta de Chat Completions, sin iniciar el MCP ni el agente.
Si no configuras una API base, usa `https://api.openai.com/v1`; si la configuras,
añade `/chat/completions` (o conserva esa ruta si ya está completa). La petición
puede consumir una pequeña cantidad de cuota del proveedor. Usa el esfuerzo de
razonamiento configurado para el agente y un límite de 1024 tokens de respuesta,
para que modelos que razonan no agoten prematuramente el presupuesto. La prueba
incluye una herramienta requerida y valida que el proveedor devuelva la llamada
esperada; así detecta fallas de tool calling antes de abrir una sesión. El token
completo sólo viaja en el encabezado de la petición y no se imprime; las
redirecciones no se siguen, para que nunca llegue a otro anfitrión.

Antes de enviar la solicitud, `asn --test` muestra el método, el endpoint, el
modelo, el encabezado de autorización enmascarado y el cuerpo JSON. En el token
se ven sólo cuatro caracteres iniciales y finales; los tokens cortos se ocultan
por completo. El resumen también oculta credenciales embebidas, fragmentos y
valores de parámetros de la URL. Si responde HTTP 200 sin la herramienta
esperada, el error incluye el estado y metadatos disponibles, como
`finish_reason`, sin volcar la respuesta completa.

Un HTTP `401` suele indicar token incorrecto; `404` puede señalar una URL base o
un modelo que el proveedor no reconoce. Un error de conexión apunta a la URL,
DNS, TLS o red. Una validación correcta confirma que endpoint, modelo y token
aceptan una llamada a herramienta requerida.

Para consultar el catálogo que expone el proveedor:

```bash
asn models
asn models --repo /ruta/al/proyecto
```

Para cambiar de modelo, copia el ID que quieras usar del catálogo y configúralo
con `[agent].model` en `~/.config/asn/agent.toml` para el usuario o
`.specnative/agent.toml` para el repositorio. `SPECNATIVE_AGENT_MODEL` también
lo sobrescribe; `SPECNATIVE_AGENT_API_BASE` y `[agent].api_base` eligen el
endpoint. El entorno prevalece sobre el TOML, y la configuración del proyecto
prevalece sobre la global. No necesitas volver a autenticar: la API key se
mantiene en SOPS. ASN no mantiene una lista fija de IDs. El catálogo puede incluir modelos
no conversacionales; `asn --test`
comprueba que el ID seleccionado responda a una llamada requerida a herramienta.

ASN envía un `GET` autenticado a `/models` usando el mismo endpoint y
credenciales configurados para el agente. Con Groq consulta
`https://api.groq.com/openai/v1/models`, lista los identificadores devueltos y
señala si el modelo configurado aparece en el catálogo. El token no aparece en
argumentos, salida ni logs.
El comando devuelve código distinto de cero si falla la consulta o si el modelo
configurado no figura en la respuesta.

## Logs de fallas

ASN escribe fallas del CLI y de `asn-agent-mcp` como JSON Lines en
`asn-failures.jsonl`. Intenta primero `/var/log/asn`; en macOS continúa con
`~/Library/Logs/asn`, y en otros sistemas con
`${XDG_STATE_HOME:-~/.local/state}/asn/logs`. Si esas ubicaciones no permiten
escritura, usa `/tmp/asn`. Los archivos se rotan a 10 MiB con hasta cinco copias;
el directorio y los logs se limitan a permisos `0700` y `0600`.

Los eventos incluyen hora, operación, modelo, endpoint sanitizado y error; los
errores inesperados añaden traceback. No se guardan prompts, respuestas, cuerpos
de petición ni tokens. En MCP por stdio, los registros van a archivo; nunca a
stdout.

## Uso

```bash
asn --repo .
asn-mcp --repo .         # MCP SpecNative directo
asn-agent-mcp --repo .   # agente ASN para Codex, Claude u OpenCode
```

El comando canónico no depende de Just. Instálalo desde el repositorio del
agente con:

```bash
make install
```

`asn` busca el MCP local más cercano en `.specnative/specnative_mcp.py`,
subiendo por los directorios padre. Si no lo encuentra, usa el **MCP global** que
el framework instala una vez por usuario con `python3 install.py --global`
(`${XDG_DATA_HOME:-~/.local/share}/specnative`). Un MCP local encontrado que
falle no activa fallback. ASN no trae un servidor MCP propio. Si no existe ni
local ni global, descarga `specnative_mcp.py` del último release de SpecNative,
comprueba el SHA-256 que publica GitHub y lo guarda en
`${XDG_CACHE_HOME:-~/.cache}/asn/mcp` durante 24 horas. Si el release no está
disponible prueba con un `git clone --depth 1` del repositorio y, sin red, con
la última copia cacheada que siga íntegra. La copia descargada se lanza con
`.venv/bin/python3` de ese directorio si existe, o con `python3`; ese Python
necesita la librería `mcp` y, si le falta, ASN explica cómo crear el entorno. Si
nada funciona, termina con un mensaje que indica cómo instalar el MCP global.

| Variable | Efecto |
| --- | --- |
| `SPECNATIVE_MCP_UPDATE` | `auto` (por omisión) usa la caché vigente, `never` no descarga nunca y `force` descarga siempre. |
| `SPECNATIVE_MCP_CACHE_TTL` | Segundos de vigencia de la caché (86400). |
| `SPECNATIVE_MCP_CACHE_DIR` | Otro directorio para la caché. |

Para guardar los cambios que apruebas, el servidor debe ofrecer
`write_spec` y `write_tasks` (framework con `--enable-write-tools`); si no, ASN
lo dice y explica cómo actualizar.

Para preparar skills y configuraciones de cliente sin tocar el `Justfile`:

```bash
asn setup --repo . --clients all
```

Para compilar los binarios usa `make build` (`cargo build --locked`). Los clientes usan normalmente `asn-agent-mcp --repo .`; `asn-mcp --repo
.` queda disponible para diagnóstico.

Dentro de la sesión, `/template nombre` es la única forma de solicitar una
plantilla y siempre requiere confirmación explícita.

## Instalación

Desde el repositorio del agente ejecuta `make install`. Después, configura la
skill y el MCP del cliente que utilices; el proyecto consumidor no necesita
`Justfile`.
