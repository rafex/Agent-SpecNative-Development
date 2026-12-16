+++
doctype = "decision"
id = "DEC-0003"
title = "Esquema SQL en archivos compartidos y un índice del proyecto reconstruible"
status = "accepted"
created_at = "2026-12-16"
owners = []
related_specs = ["SPEC-0003"]
related_tasks = ["TASK-BASE-SQLITE-0001", "TASK-BASE-SQLITE-0004"]
related_architecture = []
supersedes = []
tags = ["sqlite", "rust", "migraciones", "indice"]
+++

# DEC-0003 - Esquema SQL en archivos compartidos y un índice del proyecto reconstruible

## Contexto

El agente migrará de Python a Rust. Su esquema SQLite está escrito como cadenas en history.py, con ALTER TABLE condicional por PRAGMA table_info, y la base real del autor es heredada (user_version 0, faltan 4 columnas en calls). Además el agente lee specs y tareas completas porque no hay un índice consultable.

## Decisión

El esquema de cada base vive en archivos .sql numerados, una carpeta por base, y se versiona con PRAGMA user_version; un migrador de unas pocas líneas lo aplica y está descrito en un contrato para que Rust lo reimplemente sin leer Python. Las bases heredadas se adoptan añadiendo las columnas que faltan, derivadas del esquema base. Se crean dos bases separadas: memory.sqlite3 (datos del usuario, persistente) e index.sqlite3 (derivada de spec-native/, desechable y reconstruible de forma atómica). El índice se alimenta de export_index() del framework, ampliado de forma aditiva con tareas y decisiones, para no parsear los Markdown otra vez.

## Consecuencias

Rust abre las mismas bases sin migrar datos y sin reescribir el esquema. Hay dos archivos en lugar de uno, pero borrar el índice nunca pierde información. El índice completo depende de un MCP que exporte tareas: hasta TASK-CONTEXTO-EFICIEN-0004 el fork no lo hace y el índice degrada con aviso. Cumple CONV-0001: ni esquema ni parsers se copian.
