---
title: ci
description: Ejecuta la CI de ASN dentro de un contenedor.
tags: [referencia, asn, ci, contenedores]
---

# ci

Construye la imagen de CI y ejecuta dentro del contenedor los targets de
`CI_GOALS` (por defecto `rust-format rust-lint rust-check`) con el repositorio
montado en `/workspace`.

```bash
make ci
make ci CI_GOALS="rust-check"
just ci
make man TARGET=ci
```

Delega en `helpers/shell/container.sh --action ci`. Los artefactos van a
`source/backend/rust/asn/target/ci` y el registro de cargo a un volumen
(`asn-ci-cargo-registry`). `.github/workflows/ci.yml` sólo invoca este target (regla 06).

Las pruebas que necesitan el MCP real del framework o `sqlite_vec` en Python se
omiten dentro del contenedor; ejecútalas en local con `make rust-check`.
