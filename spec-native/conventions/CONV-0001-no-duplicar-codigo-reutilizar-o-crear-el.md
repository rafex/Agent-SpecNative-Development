+++
doctype = "convention"
id = "CONV-0001"
title = "No duplicar código: reutilizar, o crear el mecanismo para compartirlo"
status = "active"
created_at = "2026-12-16"
related_architecture = []
related_decisions = ["DEC-0002"]
tags = ["duplicacion", "reutilizacion", "mcp", "release"]
+++

# CONV-0001 - No duplicar código: reutilizar, o crear el mecanismo para compartirlo

## Justificación

El inventario de TASK-CONTEXTO-EFICIEN-0004 encontró un fork de 3 469 líneas del MCP del framework (81 de 102 funciones idénticas) que derivó de su origen, y los estados válidos de spec y tarea estaban definidos cuatro veces. Cada copia es doble mantenimiento, deriva silenciosa y un lugar más donde corregir los mismos errores.

## Regla

1. Antes de escribir una función o constante, buscarla en el repositorio y en los repositorios hermanos (search_graph o grep). Si existe, se reutiliza.
2. Está prohibido copiar y pegar código entre módulos o repositorios, y mantener un fork de un archivo.
3. Si el código vive en otro repositorio, se comparte con un mecanismo explícito, en este orden de preferencia: (a) un paquete importable con versión fijada; (b) un artefacto de release fijado por tag y verificado con SHA-256, obtenido en el build y no versionado en git. Nunca una copia editada a mano.
4. Si todavía no existe ese mecanismo, se crea antes que la funcionalidad que lo necesita, como tarea propia y con la decisión registrada con log_decision.
5. Única excepción: un archivo que se publica suelto y debe ser autónomo puede repetir un valor mínimo (una constante, nunca lógica), con un comentario que lo explique y una prueba que falle si las copias divergen. Ejemplo: SPEC_STATES y TASK_STATES en tools/specnative.py y tools/specnative_mcp.py.
6. Al cerrar una tarea y al revisar contra la spec se comprueba que no se añadió duplicación; el criterio de cierre debe poder demostrarlo.

## Consecuencias

Los cambios que tocan código compartido se hacen una sola vez, en su origen, y los consumidores lo reciben por el mecanismo de compartición. A cambio, hay que invertir en ese mecanismo (por ejemplo la copia del MCP generada en el build desde un release fijado) y en liberar el origen antes de actualizar al consumidor. Un build puede fallar si el release fijado no existe, lo que es preferible a divergir en silencio. La regla se verifica por revisión hasta que exista una guarda automática.
