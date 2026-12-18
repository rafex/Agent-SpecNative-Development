# Búsqueda en el índice del proyecto

`asn index search` busca en los Markdown de `spec-native/` indexados por
`asn index build`. Hay cuatro modos (`--mode`):

| Modo | Qué hace |
|---|---|
| `words` | Por palabras: FTS5 sobre los párrafos, ordenado por bm25. |
| `hybrid` | Por palabras y por significado: los 50 primeros párrafos de cada lista, fusionados por rangos recíprocos (RRF, k = 60). |
| `meaning` | Por significado, recorriendo documento → títulos de esos documentos → párrafos de esos títulos (DEC-0005). |
| `meaning-flat` | Por significado, sólo entre los párrafos. |

**Sin `--mode`, la búsqueda es híbrida** si hay un perfil de embeddings
validado (`asn --test-embeddings`) y el índice tiene sus vectores. Si no, se
busca por palabras con un aviso que dice por qué; si el endpoint falla con una
consulta, esa consulta también va por palabras. `asn index eval` sigue la misma
regla.

## Medición (TASK-BUSQUEDA-SEMANT-0005)

Conjunto: las 26 consultas de `resources/search_eval/queries.json`, redactadas
con otras palabras que los documentos (ninguna copia cuatro palabras seguidas).
Índice: este repositorio, 467 fragmentos (18 documentos, 145 secciones, 304
párrafos). Modelo: Qwen3-Embedding-0.6B Q8_0 en llama.cpp local (`--embedding
--pooling last`, dimensión 1024), con la instrucción de consulta
`Instruct: Given a question about a software project, retrieve the passage of
its documents that answers it\nQuery: `. Un acierto es un resultado del
documento esperado y, si se indica, bajo el título esperado.

| Estrategia | Acierto @1 | Acierto @5 | MRR@5 |
|---|---|---|---|
| Palabras (FTS5) | 11/26 | 19/26 | 0,542 |
| Plano: párrafos | 11–12/26 | 21/26 | 0,593–0,612 |
| Plano: un fragmento por sección | 14/26 | 21/26 | 0,651 |
| Plano: secciones y párrafos juntos | 11/26 | 20/26 | 0,565 |
| Jerárquica, documento = título y esquema de títulos, 4 docs / 8 títulos | 13/26 | 18/26 | 0,596 |
| Jerárquica, documento = título y esquema, 8 / 16 | 12/26 | 21/26 | 0,615 |
| Jerárquica, documento = título y comienzo del texto, 4 / 8 | 10/26 | 11/26 | 0,404 |
| Jerárquica, documento = centroide de sus párrafos, 4 / 8 | 13/26 | 18/26 | 0,596 |
| Jerárquica, documento = centroide, 8 / 16 | 13/26 | 20/26 | 0,622 |
| Párrafo + 0,5 · su sección | 14/26 | 20/26 | 0,641 |
| **Híbrida RRF: palabras + párrafos** | **14–15/26** | **21–22/26** | **0,642–0,657** |
| Híbrida RRF: palabras + (párrafo + 0,5 · sección) | 15/26 | 21/26 | 0,667 |

Los rangos son la diferencia entre `asn index eval` (tablas `vec0`) y el script
de medición (búsqueda exacta en memoria): hay párrafos con el mismo texto y los
empates se ordenan distinto. Con 26 consultas, una o dos de diferencia no es
significativa; las conclusiones se apoyan en las diferencias grandes.

Lo que dicen las cifras:

- **Significado mejora a palabras**, sobre todo entre los cinco primeros (19 →
  21–22). Las consultas con otras palabras son justo las que FTS5 pierde.
- **El recorrido jerárquico no supera al plano.** Con 4 documentos el primer
  paso descarta el documento correcto en varias consultas (18/26 en @5); con 8
  se recupera, pero sólo empata con el plano. Representar al documento con el
  comienzo de su texto es claramente peor (11/26): en los `TASKS.md` largos ese
  comienzo habla de las primeras tareas y no del resto. El centroide de los
  párrafos no cambia nada con 4 documentos.
- **La fusión híbrida es la mejor o empata con la mejor** en las tres métricas,
  y no tiene ningún peso ajustado sobre estas consultas (k = 60 es el valor
  habitual). La variante con «párrafo + 0,5 · sección» da algo más de MRR, pero
  ese 0,5 se eligió mirando este mismo conjunto, así que no se adopta.

## Decisión

Ver DEC-0011, que reemplaza a DEC-0005. Por omisión, búsqueda híbrida (palabras + párrafos por
significado, RRF) cuando hay vectores; si no, palabras. El recorrido jerárquico
y el plano quedan como modos explícitos (`meaning`, `meaning-flat`) para volver
a medir con otro modelo o con más documentos. Los tres niveles se siguen
vectorizando: la caché hace que mantenerlos sólo cueste en la primera
construcción, y sin ellos no se podría repetir esta medición.

## Repetir la medición

```bash
asn --test-embeddings && asn index build
asn index eval source/backend/rust/asn/resources/search_eval/queries.json --mode words
asn index eval source/backend/rust/asn/resources/search_eval/queries.json --mode hybrid
# Todas las variantes de la tabla (requiere numpy y un endpoint sin clave):
ASN_EVAL_QUERY_PREFIX="$SPECNATIVE_AGENT_EMBEDDING_QUERY_PREFIX" \
  python3 source/backend/rust/asn/resources/search_eval/strategies.py \
  . source/backend/rust/asn/resources/search_eval/queries.json /tmp/asn-eval-cache.json
```

La primera construcción con vectores de este repositorio, en CPU, hizo 391
peticiones en 27 minutos; las siguientes, sin cambios, ninguna (3,9 s).
