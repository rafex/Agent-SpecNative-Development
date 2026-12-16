---
title: rust-format
description: Verifica el formato del crate Rust.
tags: [referencia, asn, rust, desarrollo]
---

# rust-format

Ejecuta `cargo fmt --check`. Falla de forma explícita si `rustfmt` no está instalado.

```bash
make rust-format
just rust-format
make man TARGET=rust-format
```

Delega en `helpers/shell/rust.sh --goal format`, que opera sobre
`source/backend/rust/asn/Cargo.toml` y escribe un log de auditoría (regla 01).
