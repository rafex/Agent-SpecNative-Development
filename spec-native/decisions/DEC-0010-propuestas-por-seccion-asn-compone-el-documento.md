+++
doctype = "decision"
id = "DEC-0010"
title = "Propuestas por sección: ASN compone el documento y protege la eliminación de secciones"
status = "accepted"
created_at = "2026-12-17"
owners = []
related_specs = ["SPEC-0001"]
related_tasks = ["TASK-AGENTE-SPECNATIV-0042"]
related_architecture = []
supersedes = []
tags = ["agente", "propuestas", "contrato"]
+++

# DEC-0010 - Propuestas por sección: ASN compone el documento y protege la eliminación de secciones

## Contexto

Una propuesta reemplazaba SPEC.md o TASKS.md entero y el modelo debía reproducirlo: con GPT-OSS en Groq y un SPEC de 12 KB, 3 de 3 propuestas lo recortaron un 83-85 % (TASK-0041). Con propuestas por sección en modo replace, 1 de 5 seguía perdiendo el contenido de la propia sección al «añadir una línea».

## Decisión

propose_change acepta section (título exacto o identificador de tarea) y mode append|replace|delete; section=complete queda para documentos nuevos. ASN lee el archivo actual y compone el documento completo, de modo que write_spec/write_tasks y el campo proposals[].content (el documento entero) no cambian. Las propuestas añaden change, mode, new_section y removed_sections. Una propuesta que quita secciones no se aplica sin confirmación explícita: en la CLI hay que escribir «eliminar»; en asn-agent-mcp, agent_session_approve necesita confirm_deletions=true.

## Consecuencias

Contrato MCP ampliado sólo con campos y un parámetro opcionales: los clientes anteriores siguen funcionando, pero no podrán aplicar propuestas que borran secciones sin enviar confirm_deletions. El modelo sigue viendo el documento completo en el contexto para conocer los títulos. Un reemplazo que reduce mucho una sección se avisa, no se bloquea.
