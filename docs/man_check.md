---
title: check
description: Ejecuta las validaciones locales combinadas.
tags: [referencia, asn, desarrollo]
---

# check

Ejecuta las pruebas, una compilación bloqueada y `git diff --check`.

```bash
make check
just check
```

Equivale a `make rust-check`. `make ci` añade formato y clippy dentro del
contenedor de CI.
