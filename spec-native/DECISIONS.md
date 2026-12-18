# DECISIONS.md

Índice de decisiones persistentes del proyecto. Las decisiones canónicas viven
en `decisions/DEC-XXXX-<slug>.md`; no agregues contenido de decisión aquí.

## Cuando registrar aqui

Registrar una decision cuando cambie algo que futuras iniciativas
o agentes deban respetar:

- la arquitectura del sistema
- una convencion de codigo o de documentacion
- una tecnologia o dependencia base
- un tradeoff que condicione trabajo futuro

Ver `AGENTS.md` para entender la separacion semantica entre este
archivo y `SPEC.md`.

## Cuando leer este archivo

Antes de iniciar una nueva iniciativa, revisar si alguna decision
registrada condiciona el diseno o la implementacion.

## Decisiones

| ID | Estado | Título | Tags |
| --- | --- | --- | --- |
| [DEC-0001](./decisions/DEC-0001-credenciales-asn-globales-y-por-proyecto-con-sop.md) | accepted | Credenciales ASN globales y por proyecto con SOPS/age | asn, credentials, sops, age |
| [DEC-0002](./decisions/DEC-0002-contexto-por-niveles-y-capa-para-novatos-que.md) | accepted | Contexto por niveles y capa para novatos que sólo traduce | contexto, eficiencia, novatos, mcp |
| [DEC-0003](./decisions/DEC-0003-esquema-sql-en-archivos-compartidos-e-indice-del-proyecto.md) | accepted | Esquema SQL en archivos compartidos y un índice del proyecto reconstruible | sqlite, rust, migraciones, indice |
| [DEC-0004](./decisions/DEC-0004-busqueda-semantica-con-sqlite-vec-y-fts5.md) | accepted | Búsqueda semántica con sqlite-vec y FTS5 en el índice del proyecto | sqlite-vec, fts5, busqueda, embeddings |
| [DEC-0005](./decisions/DEC-0005-estrategia-de-embedding-jerarquica-documento-titulo-parrafo.md) | replaced | Estrategia de embedding jerárquica: documento, título y párrafo | sqlite-vec, embeddings, jerarquia, busqueda |
| [DEC-0006](./decisions/DEC-0006-el-agente-consume-el-mcp-global-que-despliega.md) | accepted | El agente consume el MCP global que despliega el framework | mcp, reutilizacion, framework |
| [DEC-0007](./decisions/DEC-0007-migrar-asn-a-rust-con-rig-y-rmcp-en-source.md) | accepted | Migrar ASN a Rust con Rig y rmcp, en source/backend/rust/asn | rust, rig, rmcp, migracion, asn |
| [DEC-0008](./decisions/DEC-0008-unsafe-code-deny-con-una-unica-excepcion-ffi.md) | accepted | unsafe_code=deny con una única excepción FFI para sqlite-vec | rust, seguridad, sqlite |
| [DEC-0009](./decisions/DEC-0009-retirar-el-piloto-python-asn-es-solo-el-crate.md) | accepted | Retirar el piloto Python: ASN es sólo el crate de Rust | rust, piloto, arquitectura |
| [DEC-0010](./decisions/DEC-0010-propuestas-por-seccion-asn-compone-el-documento.md) | accepted | Propuestas por sección: ASN compone el documento y protege la eliminación de secciones | agente, propuestas, contrato |
| [DEC-0011](./decisions/DEC-0011-busqueda-hibrida-por-omision-el-recorrido.md) | accepted | Búsqueda híbrida por omisión; el recorrido jerárquico queda como modo explícito | busqueda, embeddings, fts5, medicion |
