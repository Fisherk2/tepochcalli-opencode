"""Probe of the ES/EN FTS drift mechanism (Phase 6 · T4).

Why it exists
-------------
The T1 scale corpus (`tests/support/corpus.py`) uses a FIXED vocabulary of
~50 words with no morphological variation: in that corpus stemming cannot
change anything, so the criterion-3 recall measurement **cannot demonstrate**
the FTS drift with `language="English"` over Spanish text. This probe can:
a tiny vault (9 targets + 52 distractors) where each query uses an
inflected form its note does **not** contain as a token.

What it measures
----------------
For each `(query, expected note)` pair it publishes, with the SAME vault:

* rank of the expected file in the **FTS-only leg** (`query_type="fts"`,
BM25, depth 50) with the FTS index declared in **English** (the one
the flow declares: `app.py` → `declare_fts_index(column="text")`, default
`language="English"`) and, after rebuilding it with `language="Spanish"`, with the
**Spanish** index;
* whether the production **hybrid** (`LanceDBChunkReader.search`, ANN+FTS+RRF)
returns it in the top-5 under each configuration.

The last two pairs are English controls (`budgets`, `run`): they show the
price of the change (a Spanish stemmer stops joining the English forms).

Configuration window (verified, not from memory)
-------------------------------------------------
`lancedb==0.40.0` (the venv pin): `Table.create_fts_index(..., language: str
= "English", ...)` exists and `lancedb/index.py` maps `"es" → "Spanish"`
(`lang_mapping`); cocoindex 1.0.25 exposes it as `declare_fts_index(language=…)`
(`connectors/lancedb/_target.py`). A single FTS index governs the `text`
column: the config belongs to the INDEX, not the query.
"""

from __future__ import annotations

import asyncio
import os
import shutil
from pathlib import Path
from typing import Any

from corpus import RESOURCES_DIR
from model_cache import link_model_cache, resolve_model_cache

PROBE_TARGETS: tuple[tuple[str, str, str], ...] = (
    ("presupuestos", "presupuesto.md", "El presupuesto del ayuntamiento se revisa cada año."),
    ("evaluaciones", "evaluacion.md", "La evaluación del alumnado se publica en junio."),
    ("ciudades", "ciudad.md", "La ciudad cambia su normativa de residuos."),
    ("mociones", "mocion.md", "La moción vecinal se debate en el pleno."),
    ("países", "pais.md", "El país firma el acuerdo climático."),
    ("investigar", "investigacion.md", "El grupo investigó el origen del brote."),
    ("aprobadas", "aprobado.md", "El informe fue aprobado por unanimidad."),
    ("budgets", "budget.md", "The city budget was approved last week."),
    ("run", "running.md", "We are running the benchmark on the old laptop."),
)
"""`(query, expected file, file sentence with the OTHER form)`."""


def _expected(name: str) -> str:
    """Vault-relative `source_path` of the probe file (the index cites with the root)."""
    return f"{RESOURCES_DIR}/{name}"


PROBE_EN_CONTROLS = frozenset({_expected("budget.md"), _expected("running.md")})
"""The two English pairs: they measure what indexing with a Spanish stemmer costs."""

PROBE_DISTRACTORS = 52
"""Filler: without it (`top_k=5` over 9 rows) recall would be a ceiling and would measure

nothing.
"""

PROBE_FILLER = (
    "Nota de trabajo {i:02d} sobre archivos y carpetas del sistema. El proceso de "
    "lectura y escritura del ordenador usa la pantalla, el teclado y la ventana. "
    "Cada ejemplo y cada método produce un resultado, un valor o una lista del "
    "grupo de trabajo. Tiempo, lugar, mundo, vida, caso, parte y forma."
)

FTS_DEPTH = 50


def _docs() -> dict[str, str]:
    """Probe documents: one target per morphological pair + distinct distractors."""
    docs: dict[str, str] = {}
    for _, name, sentence in PROBE_TARGETS:
        docs[name] = f"# {name}\n\n{sentence} Documento de referencia del expediente."
    for index in range(PROBE_DISTRACTORS):
        docs[f"distractor-{index:02d}.md"] = f"# Distractor {index:02d}\n\n" + PROBE_FILLER.format(
            i=index
        )
    for query, name, _ in PROBE_TARGETS:
        if query.lower() in {token.lower() for token in docs[name].split()}:
            raise SystemExit(
                f"the probe does not discriminate: {query!r} is already a token of {name}"
            )
    return docs


def _fts_index(vault: Path) -> dict[str, Any]:
    """REAL state of the FTS index (name, columns, `language`) — read, not assumed."""
    import lancedb
    from tepochcalli_flow.layout import DB_RELPATH, TABLE_NAME

    table = lancedb.connect(str(vault / DB_RELPATH)).open_table(TABLE_NAME)
    fts = [cfg for cfg in table.list_indices() if cfg.index_type == "FTS"]
    if len(fts) != 1:
        # Two FTS indexes over the SAME column are ambiguous when querying
        # (`fts_columns` does not distinguish them): the probe requires exactly one.
        raise SystemExit(f"[probe] {len(fts)} FTS indexes on 'text': ambiguous measurement")
    details = fts[0].index_details or {}
    return {
        "name": fts[0].name,
        "columns": list(fts[0].columns),
        "language": details.get("language"),
        "stem": details.get("stem"),
        "remove_stop_words": details.get("remove_stop_words"),
    }


def _rebuild_fts(vault: Path, language: str) -> dict[str, Any]:
    """Replace the `text` FTS index with `language` (real pin API, not memory)."""
    import lancedb
    from tepochcalli_flow.layout import DB_RELPATH, TABLE_NAME

    table = lancedb.connect(str(vault / DB_RELPATH)).open_table(TABLE_NAME)
    # `name="text"` = the name cocoindex declares; with `replace=True` it
    # REPLACES it (with no name, lancedb creates a second `text_idx` index and leaves the
    # column with two configurations: ambiguous and not comparable).
    table.create_fts_index("text", name="text", language=language, replace=True)
    return _fts_index(vault)


def _arm(vault: Path, language: str, top_k: int) -> list[dict[str, Any]]:
    """Production hybrid + FTS-only leg for the 9 pairs, with the current index."""
    import lancedb
    from tepochcalli_flow.adapters.lancedb_reader import LanceDBChunkReader
    from tepochcalli_flow.config import load_config
    from tepochcalli_flow.layout import DB_RELPATH, TABLE_NAME
    from tepochcalli_mcp.backend import _read_embedder

    config = load_config(vault)
    config.apply_model_cache_env()
    reader = LanceDBChunkReader(vault / DB_RELPATH, embed=_read_embedder(config))

    async def run() -> list[dict[str, Any]]:
        db = await lancedb.connect_async(str(vault / DB_RELPATH))
        try:
            table = await db.open_table(TABLE_NAME)
            records: list[dict[str, Any]] = []
            for query, name, _ in PROBE_TARGETS:
                expected = _expected(name)
                hybrid = [chunk.source_path for chunk in await reader.search(query, top_k)]
                fts = await table.search(query, query_type="fts", fts_columns="text")
                rows = await fts.select(["source_path"]).limit(FTS_DEPTH).to_list()
                paths = [str(row["source_path"]) for row in rows]
                records.append(
                    {
                        "language": language,
                        "query": query,
                        "expected": expected,
                        "hybrid_hit": expected in hybrid,
                        "fts_rank": paths.index(expected) + 1 if expected in paths else None,
                    }
                )
            return records
        finally:
            db.close()  # type: ignore[no-untyped-call]

    return asyncio.run(run())


def _summary(arm: list[dict[str, Any]]) -> dict[str, Any]:
    """ES/EN count of hybrid hits and of pairs BM25 manages to rank."""
    es = [record for record in arm if record["expected"] not in PROBE_EN_CONTROLS]
    en = [record for record in arm if record["expected"] in PROBE_EN_CONTROLS]
    return {
        "es_hits": sum(record["hybrid_hit"] for record in es),
        "es_fts_ranked": sum(record["fts_rank"] is not None for record in es),
        "es_n": len(es),
        "en_hits": sum(record["hybrid_hit"] for record in en),
        "en_fts_ranked": sum(record["fts_rank"] is not None for record in en),
        "en_n": len(en),
    }


def run_probe(vault: Path, *, vault_root_env: str, top_k: int) -> dict[str, Any]:
    """Build the probe vault, measures English vs Spanish and returns the JSON block."""
    from tepochcalli_flow import app as flow_app

    os.environ[vault_root_env] = str(vault)
    if vault.exists():
        shutil.rmtree(vault)  # probe vault: rebuilt whole on every run
    (vault / RESOURCES_DIR).mkdir(parents=True)
    for name, text in _docs().items():
        (vault / RESOURCES_DIR / name).write_text(text, encoding="utf-8")
    link_model_cache(vault, resolve_model_cache())
    report = flow_app.refresh_blocking()
    expected = len(PROBE_TARGETS) + PROBE_DISTRACTORS
    if report.indexed != expected:
        raise SystemExit(f"[probe] indexed={report.indexed} != {expected}")

    # Explicit: the probe's index is that of THIS measurement (the flow declares it
    # in English; it is rebuilt so as not to depend on a previous state).
    english_index = _rebuild_fts(vault, "English")
    english = _arm(vault, "English", top_k)
    spanish_index = _rebuild_fts(vault, "Spanish")
    spanish = _arm(vault, "Spanish", top_k)
    return {
        "indexed": report.indexed,
        "rows_expected": expected,
        "top_k": top_k,
        "english_default": {"index": english_index, "records": english, **_summary(english)},
        "spanish": {"index": spanish_index, "records": spanish, **_summary(spanish)},
        "source": (
            "lancedb==0.40.0: Table.create_fts_index(language=...) + lancedb/index.py "
            "lang_mapping['es']='Spanish'; cocoindex 1.0.25: declare_fts_index(language=...)"
        ),
    }
