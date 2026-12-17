+++
doctype = "decision"
id = "DEC-0009"
title = "Retirar el piloto Python: ASN es sólo el crate de Rust"
status = "accepted"
created_at = "2026-12-17"
owners = []
related_specs = ["SPEC-0001"]
related_tasks = ["TASK-AGENTE-SPECNATIV-0036"]
related_architecture = []
supersedes = []
tags = ["rust", "piloto", "arquitectura"]
+++

# DEC-0009 - Retirar el piloto Python: ASN es sólo el crate de Rust

## Contexto

La 0030–0035 y la 0038–0041 portaron a Rust todo lo que hacía el piloto (CLI, comandos de sesión, configuración, secretos, historial, índice, vectores, setup, registro de fallos, reintentos, eval, asn-mcp, specnative-agent y asn-agent-mcp), con pruebas y contra Groq real. Mantener dos implementaciones duplicaba el esquema SQLite y la documentación. El autor pidió retirar pilot/.

## Decisión

Se elimina pilot/ del repositorio (queda en el historial de Git). Los .sql pasan a source/backend/rust/asn/resources/sql/, la única definición del esquema. make/just build, test, check, install, run y clean delegan en helpers/shell/rust.sh; desaparecen setup y compile. Se quitan las pruebas que ejecutaban el código Python (paridad de vectores y lectura de secretos).

## Consecuencias

No hay descarga verificada del MCP (TASK-0037), ni edición de línea con autocompletado, ni render con mdcat: si no hay MCP local ni global, asn explica cómo instalar el global. Una instalación previa del piloto (uv tool, ~/.local/bin) sigue funcionando hasta desinstalarla y puede tapar a los binarios de Rust en el PATH. Las bases SQLite que escribió el piloto se leen sin migrar (mismo esquema).
