---
title: image
description: Construye la imagen de CI de ASN.
tags: [referencia, asn, ci, contenedores]
---

# image

Construye `asn-ci:local` desde `Containerfile.ci`: Rust con la toolchain fijada,
clippy, rustfmt, git, make y python3 (lo usan las pruebas con MCP falso).

```bash
make image
make image CONTAINER_RUNTIME=docker CI_IMAGE=asn-ci:dev
just image
make man TARGET=image
```

Delega en `helpers/shell/container.sh --action image`. Podman es el runtime
preferido; con Docker se avisa (regla 08). Escribe un log de auditoría (regla 01).
