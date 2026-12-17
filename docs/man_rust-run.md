---
title: rust-run
description: Ejecuta asn en Rust.
tags: [referencia, asn, rust, desarrollo]
---

# rust-run

Ejecuta el binario con `cargo run`. En Just los argumentos se pasan tras el nombre de la receta: `just rust-run --repo .`.

```bash
make rust-run
just rust-run
make man TARGET=rust-run
```

Delega en `helpers/shell/rust.sh --goal run`, que opera sobre
`source/backend/rust/asn/Cargo.toml` y escribe un log de auditoría (regla 01).
