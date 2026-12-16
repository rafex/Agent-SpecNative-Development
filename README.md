# Agent-SpecNative-Development

Piloto local de un agente interactivo para definir iniciativas SpecNative.

## Desarrollo del piloto

```bash
make setup
make check
```

El piloto usa `smolagents` y el MCP local por stdio. Sus documentos de diseño
permanecen en el repositorio del proyecto que se pasa con `--repo`.

## Comando `asn`

La interfaz principal es `asn` (Agent Spec Native). `make setup` sólo prepara
el entorno de desarrollo; `make install` instala los comandos ejecutables:

```bash
make install
cd /ruta/al/proyecto
asn
```

Una instalación de usuario usa `~/.local/bin`; con privilegios usa
`/usr/local/bin`. Si `~/.local/bin` no está en `PATH`, ejecuta `uv tool
update-shell` o añádelo manualmente. ASN instala `asn`, `asn-mcp` y
`asn-agent-mcp`.

Para preparar un proyecto sin modificar su `Justfile`:

```bash
asn setup --repo . --clients all
```

Esto agrega las skills y registra `asn-agent-mcp` junto con `asn-mcp` en Codex,
Claude y OpenCode. El agente usa primero `asn-agent-mcp`; `asn-mcp` queda para
diagnóstico y operaciones avanzadas. Ambos buscan primero
`.specnative/specnative_mcp.py` en el proyecto y sus padres.

ASN no incluye servidor MCP propio: usa el del framework. Orden de búsqueda:
el de `.specnative/specnative_mcp.py` en el proyecto, el **MCP global** que
instala el framework una vez por usuario (`python3 install.py --global`, queda en
`${XDG_DATA_HOME:-~/.local/share}/specnative`) y, si no hay ninguno, una copia del
último release que ASN descarga fuera del entorno de `uv` verificando su SHA-256
(o clonando el repositorio si el release falla). Si tampoco hay red, `asn-mcp`
termina con un mensaje que explica cómo instalar el global. Para guardar los
cambios aprobados ASN necesita un framework con herramientas de escritura
(`--enable-write-tools`); con uno más antiguo avisa y dice cómo actualizarlo. La copia remota se
guarda en `${XDG_CACHE_HOME:-~/.cache}/asn/mcp` durante 24 horas. Se puede
controlar con:

```bash
SPECNATIVE_MCP_UPDATE=never asn-mcp --repo .
SPECNATIVE_MCP_UPDATE=force asn-mcp --repo .
SPECNATIVE_MCP_CACHE_TTL=3600 asn-mcp --repo .
```

Para generar wheel y sdist usa `make build`; internamente ejecuta `uv build`.
Los clientes con skills usan `asn-mcp --repo .` directamente y no requieren
`Justfile`.
