# Agent-SpecNative-Development

Agente interactivo local para definir iniciativas SpecNative.

## Desarrollo

```bash
make check
make install
```

ASN está escrito en Rust (`source/backend/rust/asn/`, con Rig y rmcp) y usa el
MCP de SpecNative por stdio. Sus documentos de diseño permanecen en el
repositorio del proyecto que se pasa con `--repo`. El piloto Python se retiró
(DEC-0009).

## Comando `asn`

La interfaz principal es `asn` (Agent Spec Native). `make install` compila e
instala los ejecutables en `~/.cargo/bin`:

```bash
make install
cd /ruta/al/proyecto
asn
```

Se instalan `asn`, `specnative-agent` (nombre anterior), `asn-mcp` y
`asn-agent-mcp`. `~/.cargo/bin` debe estar en el `PATH`.

Para preparar un proyecto sin modificar su `Justfile`:

```bash
asn setup --repo . --clients all
```

Esto agrega las skills y registra `asn-agent-mcp` junto con `asn-mcp` en Codex,
Claude y OpenCode. El agente usa primero `asn-agent-mcp`; `asn-mcp` queda para
diagnóstico y operaciones avanzadas. Ambos buscan primero
`.specnative/specnative_mcp.py` en el proyecto y sus padres.

ASN no incluye servidor MCP propio: usa el del framework. Orden de búsqueda:
`--mcp-python`/`--mcp-script`, el `.specnative/specnative_mcp.py` del proyecto y
el **MCP global** que instala el framework una vez por usuario
(`python3 install.py --global`, queda en
`${XDG_DATA_HOME:-~/.local/share}/specnative`). Si no hay ninguno, `asn-mcp`
descarga el MCP del último release verificando su SHA-256 y lo cachea en
`~/.cache/asn/mcp` (con un `git clone` y la última copia cacheada como
respaldo); si tampoco puede, explica cómo instalar el global. Para
guardar los cambios aprobados ASN necesita un framework con herramientas de
escritura (`--enable-write-tools`); con uno más antiguo avisa y dice cómo
actualizarlo.

Los clientes con skills usan `asn-mcp --repo .` directamente y no requieren
`Justfile`.
