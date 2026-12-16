---
title: rust-test
description: Ejecuta las pruebas del crate Rust.
tags: [referencia, asn, rust, desarrollo]
---

# rust-test

Ejecuta `cargo test --locked` sobre el crate `asn`.

```bash
make rust-test
just rust-test
make man TARGET=rust-test
```

Delega en `helpers/shell/rust.sh --goal test`, que opera sobre
`source/backend/rust/asn/Cargo.toml` y escribe un log de auditoría (regla 01).
