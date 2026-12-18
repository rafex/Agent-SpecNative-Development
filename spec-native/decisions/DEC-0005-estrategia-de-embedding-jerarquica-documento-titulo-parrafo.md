+++
doctype = "decision"
id = "DEC-0005"
title = "Estrategia de embedding jerárquica: documento, título y párrafo"
status = "replaced"
created_at = "2026-12-16"
owners = []
related_specs = ["SPEC-0004"]
related_tasks = ["TASK-BUSQUEDA-SEMANT-0002", "TASK-BUSQUEDA-SEMANT-0004", "TASK-BUSQUEDA-SEMANT-0005"]
related_architecture = []
supersedes = []
tags = ["sqlite-vec", "embeddings", "jerarquia", "busqueda"]
+++

# DEC-0005 - Estrategia de embedding jerárquica: documento, título y párrafo

## Contexto

DEC-0004 eligió sqlite-vec y FTS5 en el índice del proyecto y proponía vectorizar fragmentos planos por sección. El usuario definió una estrategia propia, nueva, que sustituye al fragmento plano.

## Decisión

Cada documento se vectoriza en tres niveles enlazados por padre: el documento como clave de entrada, sus títulos dentro del documento y, por último, los párrafos de cada título. La búsqueda va de lo grueso a lo fino: primero los documentos más cercanos a la consulta, luego los títulos de esos documentos y luego los párrafos de esos títulos, y devuelve párrafos con su título y su documento. FTS5 queda como búsqueda por palabras sobre los párrafos. El documento se representa con su título, el esquema de sus títulos y el comienzo de su texto hasta el límite del modelo; esa representación es la primera variante a medir.

## Consecuencias

Se vectoriza más de una vez cada texto (documento, título y párrafo), así que el número de vectores y las llamadas al endpoint crecen y la caché por hash de texto y huella pasa a ser parte del diseño. Hace falta una tabla vec0 por nivel y huella, y el esquema guarda un nivel y un padre por fragmento. Al ser una estrategia nueva no hay cifras previas: la tarea de medición la compara con un fragmento plano y con FTS5 antes de activar nada por defecto, y el texto que representa al documento queda como parámetro a ajustar con esas cifras.
