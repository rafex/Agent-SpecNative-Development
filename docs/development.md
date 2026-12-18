---
title: Desarrollo
description: Prepara ASN, ejecuta cambios y valida el trabajo con SpecNative.
tags: [guia, desarrollo, onboarding]
---

# Desarrollo

ASN es un crate de Rust en `source/backend/rust/asn/` (Rig para el agente, rmcp
para MCP y SQLite con `sqlite-vec` enlazado). El piloto Python se retiró
(DEC-0009); su código sigue en el historial de Git.

## Preparar el entorno

Necesitas Rust estable con `cargo` y, para probar contra el MCP real, el
framework SpecNative: el MCP global (`python3 install.py --global`) o el
checkout hermano `../SpecNative-Development`.

```bash
make build
make install    # instala los cuatro ejecutables en ~/.cargo/bin
```

Configura `SPECNATIVE_AGENT_MODEL` y `OPENAI_API_KEY` (y, opcionalmente,
`SPECNATIVE_AGENT_API_BASE`) o usa `asn --auth` si vas a probar una
conversación real:

```bash
just run --repo .
just batch
```

ASN guarda por defecto historial local en `.specnative/agent/memory.sqlite3`.
Para probar recuperación semántica, configura `SPECNATIVE_AGENT_EMBEDDING_MODEL`
y, si el proveedor de chat no expone embeddings,
`SPECNATIVE_AGENT_EMBEDDING_API_BASE` y `SPECNATIVE_AGENT_EMBEDDING_API_KEY_ENV`
(o `SPECNATIVE_AGENT_EMBEDDING_NO_API_KEY=true` si el endpoint no pide clave).
Verifica el perfil con `asn --test-embeddings`. El eval completo de cada llamada
permanece en archivos temporales privados.

## Flujo de trabajo SpecNative

Antes de tocar código:

1. Lee `spec-native/SESSION.md` o llama `resume()`; si está inactiva, consulta la
   iniciativa y sus tareas.
2. Revisa la spec activa y la tarea asignada en
   `spec-native/specs/<iniciativa>/SPEC.md` y
   `spec-native/tasks/<iniciativa>/TASKS.md`.
3. Lee sólo el contexto técnico necesario y sigue
   `spec-native/workflows/IMPLEMENTATION.md`.
4. Implementa en cambios pequeños y conserva la semántica de los documentos
   canónicos. Registra decisiones persistentes mediante el MCP de SpecNative.
5. Actualiza el estado de la tarea por MCP y aporta evidencia real al marcarla
   como terminada. Haz checkpoint al pausar.

## Validar

```bash
make check      # pruebas, compilación bloqueada y git diff --check
make ci         # formato, clippy y pruebas en el contenedor de CI
```

Algunas pruebas necesitan herramientas externas y se omiten sin ellas: el MCP
real (`.specnative/.venv/bin/python` con `mcp` y el script del framework, o
`ASN_TEST_MCP_PYTHON`/`ASN_TEST_MCP_SCRIPT`), `sops`/`age` y un Python con
`sqlite_vec` 0.1.9 en `ASN_TEST_PYTHON_VEC`. La guía completa de comandos está
en `spec-native/COMMANDS.md`. No cierres una tarea con validaciones fallidas o
sin evidencia.

## Documentación local

Las páginas y manuales editables están en `docs/`; la configuración del sitio
y sus dependencias están en `.config/mkdocs/`.
