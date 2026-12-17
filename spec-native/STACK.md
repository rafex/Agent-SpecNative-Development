# STACK.md

## Runtime

- **Producción**: Rust estable (toolchain fijada en `Containerfile.ci`, hoy 1.99.1), distribuido como binarios CLI locales (`asn`, `specnative-agent`, `asn-mcp`, `asn-agent-mcp`).
- **Piloto Python**: retirado (DEC-0007, DEC-0009); su código queda en el historial de Git.

## Frameworks y protocolos

- **Agente**: crate `asn` en `source/backend/rust/asn/`, Rust edition 2024, con `rig-core`/`rig-agent`/`rig-rmcp` fijados a `=0.47.2` (la serie 0.4x cambia de API entre minors) y `rmcp` 3.x. `Cargo.lock` se versiona.
- **MCP**: cliente por stdio hacia el servidor SpecNative del framework (el del proyecto, el global de `install.py --global` o el del último release, verificado por SHA-256 y cacheado); `asn-agent-mcp` expone el agente como servidor MCP por stdio con rmcp (el transporte sse del piloto no existe en Rust).
- **Modelo**: endpoint compatible con OpenAI, configurable por variables de entorno o archivo local.
- **Transporte**: CLI interactivo y stdio/JSON como frontera futura.

## Infraestructura

- **Persistencia canónica**: archivos del repositorio, principalmente `spec-native/`.
- **Memoria e historial local**: SQLite bajo `.specnative/agent/memory.sqlite3`, excluido de Git; conserva llamadas resumidas y turnos visibles.
- **Búsqueda vectorial**: extensión `sqlite-vec` 0.1.9 enlazada estáticamente en el binario; los embeddings se solicitan al endpoint compatible configurado.
- **CI**: `make ci` en contenedor (Podman preferido) con rustfmt, clippy `-D warnings` y las pruebas; GitHub Actions sólo invoca `make ci`.
- **Eval detallado**: JSONL privado en un directorio temporal; contiene requests/responses completos y duración, sin headers de autenticación.
- **Hosting**: local; no requerido.
## Integraciones

- **SpecNative MCP**: criticidad alta; expone contexto, lectura, validación y escrituras aprobadas por el controlador.
- **Proveedor de modelo**: reemplazable; cualquier API compatible con OpenAI Chat Completions.

## Restricciones

- Mantener pequeño el controlador y la lista de dependencias; fijar `sqlite-vec` al rango compatible pre-1.0.
- La extensión SQLite debe poder cargarse en las plataformas soportadas; si la carga falla, mantener historial SQL y reportar que la búsqueda vectorial no está disponible.
- No almacenar credenciales ni payloads completos del modelo en SQLite.
- La propuesta y la política de permisos deben poder portarse a Rig + rmcp.
