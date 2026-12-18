+++
doctype = "decision"
id = "DEC-0011"
title = "Búsqueda híbrida por omisión; el recorrido jerárquico queda como modo explícito"
status = "accepted"
created_at = "2026-12-18"
owners = []
related_specs = ["SPEC-0004"]
related_tasks = ["TASK-BUSQUEDA-SEMANT-0005"]
related_architecture = []
supersedes = ["DEC-0005"]
tags = ["busqueda", "embeddings", "fts5", "medicion"]
+++

# DEC-0011 - Búsqueda híbrida por omisión; el recorrido jerárquico queda como modo explícito

## Contexto

DEC-0005 fijó vectorizar documento, títulos y párrafos y buscar de lo grueso a lo fino, a reserva de medirlo. TASK-BUSQUEDA-SEMANT-0005 lo midió con 26 consultas redactadas con otras palabras, Qwen3-Embedding-0.6B en llama.cpp local y el índice de este repositorio (docs/semantic-search.md). Palabras: 11/26 en el primer resultado, 19/26 entre los cinco primeros, MRR@5 0,542. Párrafos planos por significado: 11–12, 21, 0,59–0,61. Jerárquica con 4 documentos y 8 títulos: 13, 18, 0,596; con 8 y 16: 12, 21, 0,615. Representar al documento con el comienzo de su texto: 10, 11, 0,404. Híbrida por fusión de rangos recíprocos de palabras y párrafos: 14–15, 21–22, 0,642–0,657.

## Decisión

Sin --mode, asn index search y asn index eval usan la búsqueda híbrida: los 50 primeros párrafos por palabras (FTS5) y los 50 más cercanos por significado, fusionados por rangos recíprocos con k = 60, siempre que haya un perfil de embeddings validado y el índice tenga sus vectores. Si no, o si el endpoint falla con una consulta, se busca por palabras y se avisa por qué. El recorrido jerárquico (meaning) y el plano (meaning-flat) quedan como modos explícitos. Se siguen vectorizando los tres niveles con la caché por hash y huella de DEC-0005. No se adopta ningún peso ajustado sobre el propio conjunto de evaluación.

## Consecuencias

La búsqueda por omisión depende de que el endpoint de embeddings responda a cada consulta, con palabras como respaldo silencioso salvo por el aviso. Mantener los tres niveles cuesta vectores y una primera construcción más lenta, a cambio de poder repetir la medición con otro modelo o más documentos. Con 26 consultas, diferencias de una o dos no son significativas; si el conjunto crece o cambia el modelo, se vuelve a medir con resources/search_eval/strategies.py antes de cambiar el valor por omisión.
