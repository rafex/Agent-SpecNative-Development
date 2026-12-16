+++
doctype = "decision"
id = "DEC-0002"
title = "Contexto por niveles y capa para novatos que sólo traduce"
status = "accepted"
created_at = "2026-12-15"
owners = []
related_specs = ["SPEC-0002"]
related_tasks = ["TASK-CONTEXTO-EFICIEN-0001", "TASK-CONTEXTO-EFICIEN-0002", "TASK-CONTEXTO-EFICIEN-0006"]
related_architecture = []
supersedes = []
tags = ["contexto", "eficiencia", "novatos", "mcp"]
+++

# DEC-0002 - Contexto por niveles y capa para novatos que sólo traduce

## Contexto

Medición del 2026-12-15: un agente arranca con ~26 000 tokens (esquema MCP ~6 900, AGENTS.md ~2 100, context_snapshot con iniciativa ~17 200) y el framework exige vocabulario de arquitecto. Se buscaba eficiencia y acceso para novatos sin duplicar la fuente de verdad.

## Decisión

El contexto se entrega por niveles: brief() (L0), detalle de lo activo (L1) y detalle bajo demanda por referencia o tag (L2). context_snapshot respeta un presupuesto y lista siempre lo omitido. Cualquier interfaz simplificada para novatos (perfil starter, conversación llana de asn, herramientas por perfil) sólo traduce hacia los artefactos canónicos existentes y nunca guarda estado propio. Las vistas visuales son derivadas y de sólo lectura.

## Consecuencias

Se mantiene una verdad por documento. Toda mejora de eficiencia se valida con el script de medición, no a ojo. El detalle omitido exige una segunda llamada, por lo que el snapshot debe listar siempre las referencias. Las herramientas actuales siguen disponibles en el perfil completo para no romper a los usuarios expertos.
