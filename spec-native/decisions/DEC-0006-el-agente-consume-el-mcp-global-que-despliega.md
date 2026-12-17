+++
doctype = "decision"
id = "DEC-0006"
title = "El agente consume el MCP global que despliega el framework"
status = "accepted"
created_at = "2026-12-16"
owners = []
related_specs = ["SPEC-0002"]
related_tasks = ["TASK-CONTEXTO-EFICIEN-0004", "TASK-CONTEXTO-EFICIEN-0008"]
related_architecture = []
supersedes = []
tags = ["mcp", "reutilizacion", "framework"]
+++

# DEC-0006 - El agente consume el MCP global que despliega el framework

## Contexto

TASK-CONTEXTO-EFICIEN-0004 planeaba quitar el fork de mcp_server.py reemplazándolo por una copia incluida en el wheel, generada en el build desde un release fijado con SHA-256. Al revisar el instalador se vio que el framework ya despliega un MCP global por usuario (install.py --global, en el directorio de datos del usuario, con su propio venv) y que su migración considera heredado el servidor por proyecto. El usuario pidió que el agente use el servidor desplegado en el framework para reutilizarlo y no quiere el fork.

## Decisión

El agente no lleva ningún servidor MCP ni copia: el lanzador usa el del proyecto si existe, después el MCP global que instaló el framework, después el release verificado que ya sabía descargar, y si no hay ninguno termina con instrucciones para instalar el global. Las escrituras aprobadas se hacen en un segundo proceso del mismo servidor iniciado con --enable-write-tools, de modo que el servidor que ve el modelo sigue sin herramientas de escritura. La versión no se fija en el agente: se exige por capacidad (write_spec, write_tasks) y, si falta, se informa cómo actualizar. La ubicación del runtime global se copia del instalador como convención de ruta, con una prueba que falla si divergen.

## Consecuencias

Se elimina el fork de 3469 líneas y con él la duplicación y su deriva. El agente deja de funcionar sin red y sin servidor instalado, pero lo dice con un mensaje accionable; ya no hay un servidor interno de último recurso. Mientras el release con herramientas de escritura no exista (TASK-CONTEXTO-EFICIEN-0008), un framework v0.9.0 no permite que el agente guarde cambios aprobados, por lo que la rama no debe fusionarse antes del release. Queda como deuda que mcp_provider.py repite una función del instalador (descargar el release) y conserva un clon de main sin verificar. Sustituye la parte de copia incluida de DEC-0002.
