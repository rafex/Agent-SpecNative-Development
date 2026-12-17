+++
doctype = "decision"
id = "DEC-0004"
title = "Búsqueda semántica con sqlite-vec y FTS5 en el índice del proyecto"
status = "accepted"
created_at = "2026-12-16"
owners = []
related_specs = ["SPEC-0004", "SPEC-0003"]
related_tasks = ["TASK-BUSQUEDA-SEMANT-0001", "TASK-BUSQUEDA-SEMANT-0004"]
related_architecture = []
supersedes = []
tags = ["sqlite-vec", "fts5", "busqueda", "embeddings"]
+++

# DEC-0004 - Búsqueda semántica con sqlite-vec y FTS5 en el índice del proyecto

## Contexto

Se quiere buscar en los documentos de spec-native/ por significado para devolver fragmentos y no documentos completos. La memoria ya usa sqlite-vec y la extensión carga en el entorno del agente (v0.1.9, FTS5 disponible). Las alternativas eran vectores como BLOB comparados en el agente, libSQL con vectores nativos, sqlite-vss y sólo FTS5. El corpus actual es pequeño (3 specs, 45 tareas, 3 decisiones).

## Decisión

Se usa sqlite-vec, que ya existe en el proyecto, tiene crate de Rust y mantiene todo en SQLite estándar. Va en index.sqlite3, que es derivado y reconstruible, y no en la memoria. Se combina con FTS5 porque los identificadores se encuentran mejor por palabras. Los embeddings se guardan en una caché por hash de texto y huella del perfil para que reconstruir el índice no vuelva a pagar los ya calculados. Se extraen sólo las primitivas vectoriales compartidas, no el worker de reindexado de la memoria. Se mide primero FTS5 solo y los vectores se activan por defecto sólo si la medición con un modelo real lo justifica.

## Consecuencias

Una sola implementación de las primitivas (CONV-0001). El texto de los documentos sale a un endpoint de embeddings sólo si el usuario configura y prueba un perfil. La caché de embeddings tiene costo de recalcular si se borra el índice. Las tablas vec0 quedan fuera de user_version, como en la memoria, y Rust debe cargar sqlite-vec y tener FTS5. Existe el riesgo de que a esta escala FTS5 baste; la tarea de medición lo dirá antes de activar nada por defecto.
