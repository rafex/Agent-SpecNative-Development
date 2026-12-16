---
title: rust-check
description: Valida el crate Rust antes de integrar.
tags: [referencia, asn, rust, desarrollo]
---

# rust-check

Ejecuta las pruebas, una compilación bloqueada y `git diff --check`.

```bash
make rust-check
just rust-check
make man TARGET=rust-check
```

Delega en `helpers/shell/rust.sh --goal check`, que opera sobre
`source/backend/rust/asn/Cargo.toml` y escribe un log de auditoría (regla 01).
