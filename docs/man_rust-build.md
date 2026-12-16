---
title: rust-build
description: Compila el binario asn en Rust.
tags: [referencia, asn, rust, desarrollo]
---

# rust-build

Compila el crate `asn` con `Cargo.lock` fijo. Usa `RUST_RELEASE=1` para el perfil release.

```bash
make rust-build
just rust-build
make man TARGET=rust-build
```

Delega en `helpers/shell/rust.sh --goal build`, que opera sobre
`source/backend/rust/asn/Cargo.toml` y escribe un log de auditoría (regla 01).
