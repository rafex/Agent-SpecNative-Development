"""Mide estrategias de búsqueda sobre el índice real (TASK-BUSQUEDA-SEMANT-0005).

Uso: python3 strategies.py REPO QUERIES.json CACHE.json

Lee los fragmentos y la caché de embeddings de REPO/.specnative/agent/index.sqlite3 (hace falta
un `asn index build` con perfil probado), vectoriza las consultas y las variantes del texto del
documento contra un endpoint compatible con OpenAI y calcula acierto@1, acierto@5 y MRR@5 con la
misma regla que `asn index eval`. Los vectores pedidos se guardan en CACHE.json.

Variables: ASN_EVAL_ENDPOINT (por omisión http://127.0.0.1:8081/v1/embeddings), ASN_EVAL_MODEL
y ASN_EVAL_QUERY_PREFIX (el mismo prefijo que embedding_query_prefix). Sin clave: pensado para
un servidor local. Requiere numpy.
"""
import json
import os
import re
import sqlite3
import sys
import urllib.request
from pathlib import Path

import numpy as np

REPO = Path(sys.argv[1])
QUERIES = json.loads(Path(sys.argv[2]).read_text(encoding="utf-8"))["queries"]
CACHE = Path(sys.argv[3])
PREFIX = os.environ.get("ASN_EVAL_QUERY_PREFIX", "")
ENDPOINT = os.environ.get("ASN_EVAL_ENDPOINT", "http://127.0.0.1:8081/v1/embeddings")
MODEL = os.environ.get("ASN_EVAL_MODEL", "qwen3-embedding")
TOP = 5

cache = json.loads(CACHE.read_text()) if CACHE.exists() else {}


def embed(text):
    if text not in cache:
        body = json.dumps({"model": MODEL, "input": text}).encode()
        req = urllib.request.Request(ENDPOINT, body, {"Content-Type": "application/json"})
        with urllib.request.urlopen(req, timeout=600) as resp:
            cache[text] = json.load(resp)["data"][0]["embedding"]
        CACHE.write_text(json.dumps(cache))
    v = np.array(cache[text], dtype=np.float32)
    return v / np.linalg.norm(v)


db = sqlite3.connect(REPO / ".specnative/agent/index.sqlite3")
fp = db.execute("SELECT value FROM meta WHERE key='vector_fingerprint'").fetchone()[0]
vec = {h: np.frombuffer(b, dtype="<f4") for h, b in db.execute(
    "SELECT text_hash, vector FROM embeddings WHERE fingerprint=?", (fp,))}
rows = db.execute("SELECT id, level, parent_id, doc_path, heading, text, text_hash FROM chunks").fetchall()
C = {r[0]: dict(id=r[0], level=r[1], parent=r[2], path=r[3], heading=r[4], text=r[5],
                v=vec[r[6]] / np.linalg.norm(vec[r[6]])) for r in rows}
by_level = {lv: [c for c in C.values() if c["level"] == lv] for lv in ("document", "heading", "paragraph")}
doc_of = {}
for c in C.values():
    p = c
    while p["parent"]:
        p = C[p["parent"]]
    doc_of[c["id"]] = p["id"]

WORD = re.compile(r"\w+")


def fts(q, k=50):
    words = list(dict.fromkeys(WORD.findall(q)))
    expr = " OR ".join(f'"{w}"' for w in words)
    return [r[0] for r in db.execute(
        "SELECT c.id FROM chunks_fts JOIN chunks c ON c.id = chunks_fts.rowid WHERE chunks_fts MATCH ? "
        "ORDER BY bm25(chunks_fts, 5.0, 1.0) LIMIT ?", (expr, k))]


def knn(qv, items, k, vec_of=lambda c: c["v"]):
    if not items:
        return []
    m = np.stack([vec_of(c) for c in items])
    order = np.argsort(-(m @ qv))[:k]
    return [items[i]["id"] for i in order]


# Variantes del vector que representa a un documento.
def centroid(doc_id):
    vs = [c["v"] for c in by_level["paragraph"] if doc_of[c["id"]] == doc_id] or [C[doc_id]["v"]]
    v = np.mean(vs, axis=0)
    return v / np.linalg.norm(v)


def body_start(doc):
    text = (REPO / doc["path"]).read_text(encoding="utf-8")
    text = re.sub(r"^\+\+\+.*?\+\+\+\s*", "", text, flags=re.S)
    return f"{doc['heading']}\n{text[:1500]}"


DOC_VECTORS = {
    "esquema": {d["id"]: d["v"] for d in by_level["document"]},
    "centroide": {d["id"]: centroid(d["id"]) for d in by_level["document"]},
    "inicio": {d["id"]: embed(body_start(d)) for d in by_level["document"]},
}


def hierarchical(qv, docs="esquema", dk=4, hk=8):
    dv = DOC_VECTORS[docs]
    chosen = set(knn(qv, by_level["document"], dk, lambda c: dv[c["id"]]))
    heads = knn(qv, [c for c in by_level["heading"] if c["parent"] in chosen], hk)
    return knn(qv, [c for c in by_level["paragraph"] if c["parent"] in set(heads)], 50)


def rrf(*lists, k=60):
    score = {}
    for ranked in lists:
        for i, cid in enumerate(ranked):
            score[cid] = score.get(cid, 0) + 1 / (k + i + 1)
    return sorted(score, key=lambda cid: -score[cid])


def section_boost(qv, w=0.5):
    # Párrafo puntuado con su propio vector y el de su sección.
    hv = {h["id"]: h["v"] for h in by_level["heading"]}
    ps = by_level["paragraph"]
    s = np.array([p["v"] @ qv + w * (hv[p["parent"]] @ qv if p["parent"] in hv else 0) for p in ps])
    return [ps[i]["id"] for i in np.argsort(-s)[:50]]


STRATEGIES = {
    "palabras (FTS5)": lambda q, qv: fts(q),
    "plano: párrafos": lambda q, qv: knn(qv, by_level["paragraph"], 50),
    "plano: un fragmento por sección": lambda q, qv: knn(qv, by_level["heading"], 50),
    "plano: secciones y párrafos": lambda q, qv: knn(qv, by_level["heading"] + by_level["paragraph"], 50),
    "jerárquica, doc=esquema, 4/8": lambda q, qv: hierarchical(qv),
    "jerárquica, doc=esquema, 8/16": lambda q, qv: hierarchical(qv, dk=8, hk=16),
    "jerárquica, doc=inicio del texto, 4/8": lambda q, qv: hierarchical(qv, "inicio"),
    "jerárquica, doc=centroide, 4/8": lambda q, qv: hierarchical(qv, "centroide"),
    "jerárquica, doc=centroide, 8/16": lambda q, qv: hierarchical(qv, "centroide", 8, 16),
    "párrafo + 0,5·sección": lambda q, qv: section_boost(qv),
    "híbrido RRF: palabras + párrafos": lambda q, qv: rrf(fts(q), knn(qv, by_level["paragraph"], 50)),
    "híbrido RRF: palabras + párrafo+sección": lambda q, qv: rrf(fts(q), section_boost(qv)),
}


def matches(exp, c):
    return c["path"] == exp["path"] and c["heading"].startswith(exp.get("heading") or "")


qvs = [embed(PREFIX + q["query"]) for q in QUERIES]
print(f"{'estrategia':44} @1     @5     MRR@5")
for name, run in STRATEGIES.items():
    ranks = []
    for q, qv in zip(QUERIES, qvs):
        top = run(q["query"], qv)[:TOP]
        exp = q["expected"]
        ranks.append(next((i + 1 for i, cid in enumerate(top) if any(matches(e, C[cid]) for e in exp)), None))
    h1 = sum(r == 1 for r in ranks)
    h5 = sum(r is not None for r in ranks)
    mrr = sum(1 / r for r in ranks if r) / len(ranks)
    print(f"{name:44} {h1:2}/{len(ranks)}  {h5:2}/{len(ranks)}  {mrr:.3f}")
