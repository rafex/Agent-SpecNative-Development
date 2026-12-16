---
title: rust-clean
description: Limpia los artefactos del crate Rust.
tags: [referencia, asn, rust, desarrollo]
---

# rust-clean

Elimina `target/` del crate con `cargo clean`.

```bash
make rust-clean
just rust-clean
make man TARGET=rust-clean
```

Delega en `helpers/shell/rust.sh --goal clean`, que opera sobre
`source/backend/rust/asn/Cargo.toml` y escribe un log de auditoría (regla 01).
