---
title: test
description: Ejecuta las pruebas de ASN.
tags: [referencia, asn, desarrollo]
---

# test

Ejecuta `cargo test --locked` sobre `source/backend/rust/asn`.

```bash
make test
just test
```

Las pruebas con el MCP real del framework usan `.specnative/.venv/bin/python` y
`../SpecNative-Development/tools/specnative_mcp.py`, o `ASN_TEST_MCP_PYTHON` y
`ASN_TEST_MCP_SCRIPT`; sin ellos se omiten. Las de búsqueda vectorial con Python
necesitan `ASN_TEST_PYTHON_VEC` (un Python con `sqlite_vec` 0.1.9).
