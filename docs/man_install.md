---
title: install
description: Instala los comandos ASN como herramientas de usuario.
tags: [referencia, asn, instalacion]
---

# install

Instala `asn`, `specnative-agent`, `asn-mcp` y `asn-agent-mcp` en
`~/.cargo/bin` con `cargo install --path source/backend/rust/asn --locked`.

```bash
make install
just install
```

`~/.cargo/bin` debe estar en el `PATH`. Si el piloto Python retirado sigue instalado
(`~/.local/bin/asn`, de `uv tool`), sus ejecutables tienen prioridad cuando
`~/.local/bin` va antes en el `PATH`: desinstálalo con
`uv tool uninstall specnative-agent-pilot` o renombra sus enlaces.

ASN usa el MCP del framework: el del proyecto (`.specnative/specnative_mcp.py`)
o el global que instala `python3 install.py --global`; sin ninguno de los dos,
descarga y verifica el del último release (ver `man_asn`). Actualizar el
framework no requiere reinstalar ASN.

Para integrar un proyecto con Codex, Claude y OpenCode sin usar Just:

```bash
asn setup --repo /ruta/al/proyecto --clients all
```

Las credenciales pueden configurarse por proyecto sin variables de entorno:

```bash
asn secrets init --repo /ruta/al/proyecto --backend sops
asn secrets init --repo /ruta/al/proyecto --backend gopass
```
