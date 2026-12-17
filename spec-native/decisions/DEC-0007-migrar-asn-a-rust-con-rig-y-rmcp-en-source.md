+++
doctype = "decision"
id = "DEC-0007"
title = "Migrar ASN a Rust con Rig y rmcp, en source/backend/rust/asn"
status = "accepted"
created_at = "2026-12-16"
owners = []
related_specs = ["SPEC-0001"]
related_tasks = ["TASK-AGENTE-SPECNATIV-0002"]
related_architecture = []
supersedes = []
tags = ["rust", "rig", "rmcp", "migracion", "asn"]
+++

# DEC-0007 - Migrar ASN a Rust con Rig y rmcp, en source/backend/rust/asn

## Contexto

El ROADMAP pospuso la migración hasta evaluar el piloto Python (smolagents). TASK-AGENTE-SPECNATIV-0002 pedía un núcleo Rust 'sin framework de agentes pesado' y con Cargo.toml en la raíz. Se decide migrar ahora el agente completo y usar las reglas de ether-rules (stack, repository-structure, build-tooling, agents-mcp, gitignore, secrets) para la estructura.

## Decisión

ASN se reescribe en Rust con Rig (capa LLM: Agent, Tool, proveedor agnóstico, vector stores) y rmcp (cliente MCP por stdio y servidor asn-agent-mcp). El crate vive en source/backend/rust/asn/ (regla 09) y la construcción pasa por Makefile -> helpers/mk -> helpers/shell/rust.sh (regla 01). El piloto Python en pilot/ se conserva como referencia ejecutable hasta alcanzar paridad. Se conserva el contrato: herramientas de solo lectura más propose_change, confirmación del usuario antes de escribir, escritura sólo por el controlador vía MCP, bases SQLite y esquemas .sql de DEC-0003, y el MCP global de DEC-0006. Se reemplaza la restricción 'sin framework de agentes pesado' de TASK-0002 por 'Rig como capa LLM'.

## Consecuencias

Se retira del ROADMAP la prohibición de migrar. El crate depende de Rig y rmcp, ambos pre-1.0: hay que fijar versiones exactas y cubrir con pruebas el contrato de propuesta. Los reintentos específicos de Groq/GPT-OSS del piloto (model.py) se reimplementan como un adaptador sobre Rig, no se copian. sqlite-vec debe cargarse como extensión desde Rust; si falla, se mantiene el aviso y el historial SQL. Mientras no haya paridad, pilot/ sigue siendo la referencia y los dos binarios conviven.
