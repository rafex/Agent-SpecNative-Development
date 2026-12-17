---
title: build
description: Compila los binarios de ASN.
tags: [referencia, asn, desarrollo]
---

# build

Compila `asn`, `specnative-agent`, `asn-mcp` y `asn-agent-mcp` con `Cargo.lock`
fijo. `RUST_RELEASE=1` compila en modo release.

```bash
make build
make build RUST_RELEASE=1
just build
```

Equivale a `make rust-build`; delega en `helpers/shell/rust.sh --goal build`.
