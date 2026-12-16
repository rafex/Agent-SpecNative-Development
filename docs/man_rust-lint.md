---
title: rust-lint
description: Ejecuta clippy sobre el crate Rust.
tags: [referencia, asn, rust, desarrollo]
---

# rust-lint

Ejecuta `cargo clippy --all-targets -- -D warnings`. Falla de forma explícita si el componente `clippy` no está instalado.

```bash
make rust-lint
just rust-lint
make man TARGET=rust-lint
```

Delega en `helpers/shell/rust.sh --goal lint`, que opera sobre
`source/backend/rust/asn/Cargo.toml` y escribe un log de auditoría (regla 01).
