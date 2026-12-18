"""Scale bench of criterion 3 (10k/1k, n=100) + ES/EN FTS drift — Phase 6 T4.

Lines: 501-700 justified (one-shot measurement tool, like its sibling
`bench_search.py`); most of it is the protocol docstring and the published JSON.

What it measures (over the T1 corpus: 10 000 md + 1 000 PDF, verified by
manifest, copied to its own vault — the T1 corpus is **never** touched in
situ — and with the index built ONCE in the `index` phase):

* **Criterion 3 at scale:** `p95_client_ms` (real-stdio client clock,
includes IPC: the deciding figure) and `p95_server_took_ms` (handler), with
**n = 100 queries sampled from the corpus**, `top_k=5` and
**nearest-rank** percentile `sorted[ceil(0.95·n)-1]` (n=100 ⇒ the 95th ordered value).
* **Per-stage table** (embed / ANN+FTS / assembly / IPC) with method and margin:
the four formulas are those of `_stage_phase` in `bench_search.py`, with 100
samples instead of 20.
* **ES/EN FTS drift:** `recall@5` of the SAME 100 queries with the FTS leg
active (hybrid ANN+FTS+RRF, the production path) against **ANN only**, plus
the rank of the source file in the **FTS-only leg** (BM25), which is what
gives the mechanism resolution.
* **Mechanism probe** (`probe`, see `tests/support/fts_probe.py`): the scale
corpus has no morphological variation, so by itself it cannot
demonstrate the English stemming drift over Spanish; the probe can, with inflected pairs
and two English controls.

Threshold: `docs/TRD.md` §6.2 (T0/CP-0): drift = ES recall drop **> 10 %
relative**. Not renegotiated here; if it does not trigger, it is still published.

How the FTS leg is turned off: **the pure ANN query is built INSIDE the
bench** (same table, same embedder, same connection per call). No
keyword is added to the adapter and neither the MCP contract nor the
`ChunkReader` port is touched (ADR-005); the comparison isolates exactly the FTS/RRF leg.

Phases (one foreground call per phase; nothing in the background)::

just python-bench-search-scale --phase prepare   # verify corpus + copy to the vault
just python-bench-search-scale --phase index     # ONE cold indexing (~10 min)
just python-bench-search-scale --phase queries   # n=100 over stdio (client + took)
just python-bench-search-scale --phase stages    # n=100 per stage, in-process
just python-bench-search-scale --phase legs      # hybrid vs ANN vs FTS-only
just python-bench-search-scale --phase probe     # ES/EN morphological probe
just python-bench-search-scale --phase report    # joins everything → archived JSON
just python-bench-search-scale --phase all       # all seven in order (30+ min)

Each phase writes `<WORK_DIR>/<phase>.json`; `report` archives the unified JSON
in `docs/acceptance/search-scale.json`. The vault is **stable across
phases**: both recall arms are measured over the SAME index, without re-indexing.

Does not run in CI nor in `just ci` (not `test_*`), does not re-materialize the corpus if
the manifest verifies, and aborts if `obsidian-workspace/.tepochcalli/{db,models}`
appeared (the payload does not get contaminated).
"""

from __future__ import annotations

import argparse
import asyncio
import json
import os
import random
import shutil
import subprocess
import sys
import time
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "support"))

from bench_delta import _host_block, _nearest_rank_p  # noqa: E402
from bench_search import (  # noqa: E402
    STAGE_BUDGETS_MS,
    TOP_K,
    VAULT_ROOT_ENV,
    _p95_block,
    _stage_phase,
    _stdio_phase,
)
from corpus import (  # noqa: E402
    DEFAULT_MD_FILES,
    DEFAULT_PDF_FILES,
    DEFAULT_SEED,
    MANIFEST_NAME,
    RESOURCES_DIR,
    Manifest,
    materialize_or_verify,
    verify,
)
from model_cache import link_model_cache, offline_env, resolve_model_cache  # noqa: E402

BUDGET_MS = 500
"""Criterion 3: p95 (nearest-rank, n=100) of the CLIENT call < 500 ms."""

N_QUERIES = 100
"""Queries sampled from the corpus (TRD §6.1 protocol, criterion 3)."""

QUERY_WORDS = 12
"""Words per query: one sentence from the source file (the PDF, if shorter)."""

QUERY_SEED = 20261112
"""Seed of the query sampling (deterministic: the 100 are published in the JSON)."""

DRIFT_MAX_RELATIVE_DROP = 0.10
"""T0/CP-0 threshold (`docs/TRD.md` §6.2): ES recall drop > 10 % relative."""

FTS_DEPTH = 50
"""Depth at which the source file is searched in the FTS-only leg."""

CORPUS_ROOT = Path("/tmp/opencode/phase6-corpus")
"""T1 corpus (btrfs/NVMe): VERIFIED and copied; neither written nor deleted."""

WORK_DIR = Path("/tmp/opencode/t4-scale")
VAULT = WORK_DIR / "vault"
"""Bench vault with `.tepochcalli/db/` — stable across phases."""

PROBE_VAULT = WORK_DIR / "probe-vault"
"""Tiny vault of the morphological probe (rebuilt, not measured twice)."""

REPO_ROOT = Path(__file__).resolve().parents[2]
DIAGNOSIS_JSON = REPO_ROOT / "docs" / "acceptance" / "search-scale.json"
"""Acceptance evidence (not diagnostics): `docs/acceptance/README.md` sets the split."""

PAYLOAD_DB = REPO_ROOT / "obsidian-workspace" / ".tepochcalli" / "db"
PAYLOAD_MODELS = REPO_ROOT / "obsidian-workspace" / ".tepochcalli" / "models"


def _emit(obj: dict[str, Any]) -> None:
    """Print a JSON object (a phase's stdout: JSON only)."""
    print(json.dumps(obj, indent=2, ensure_ascii=False), flush=True)


def _work(name: str) -> Path:
    return WORK_DIR / f"{name}.json"


def _save(name: str, payload: dict[str, Any]) -> None:
    WORK_DIR.mkdir(parents=True, exist_ok=True)
    _work(name).write_text(json.dumps(payload, indent=2, ensure_ascii=False), encoding="utf-8")


def _load(name: str) -> dict[str, Any]:
    path = _work(name)
    if not path.is_file():
        raise SystemExit(f"falta {path}: corre antes `--phase {name}`")
    return json.loads(path.read_text(encoding="utf-8"))


def _vm_hwm_kib() -> int:
    """Peak RSS of the process ITSELF (`VmHWM`, kernel high-water mark)."""
    for line in Path("/proc/self/status").read_text().splitlines():
        if line.startswith("VmHWM:"):
            return int(line.split()[1])
    return 0


def _sample_queries(manifest: Manifest, n: int, seed: int, words: int) -> list[dict[str, Any]]:
    """Sample `n` queries of `words` words from DISTINCT corpus files.

    Deterministic with `seed`: shuffles the manifest sorted by path and takes the
    first `n` usable files (≥4 body words). The title
    (`# Nota 00042` / `Informe PDF 00042`) is discarded so the query does not
    contain the file's unique identifier. The PDF text is extracted with
    the index's OWN extractor (`parsers.extract_text`), not a copy.
    """
    from tepochcalli_flow.parsers import extract_text

    rng = random.Random(seed)
    pool = sorted(manifest.files, key=lambda entry: entry.path)
    rng.shuffle(pool)
    queries: list[dict[str, Any]] = []
    for entry in pool:
        if len(queries) == n:
            break
        path = CORPUS_ROOT / entry.path
        text = path.read_text(encoding="utf-8") if entry.kind == "md" else extract_text(path)
        tokens = [
            token for token in text.split() if not token.startswith("#") and not token.isdigit()
        ]
        if len(tokens) < 4:
            continue
        width = min(words, len(tokens))
        start = rng.randrange(len(tokens) - width + 1)
        queries.append(
            {
                "query": " ".join(tokens[start : start + width]),
                "source_path": entry.path,
                "kind": entry.kind,
                "lang": "es",
                "words": width,
            }
        )
    if len(queries) != n:
        raise SystemExit(f"el corpus solo dio {len(queries)} consultas usables de {n}")
    return queries


def _phase_prepare() -> dict[str, Any]:
    """Verify the T1 corpus, copies its `00-resources/` to the vault and samples the 100 queries."""
    started = time.monotonic()
    manifest, reused = materialize_or_verify(
        CORPUS_ROOT,
        md_count=DEFAULT_MD_FILES,
        pdf_count=DEFAULT_PDF_FILES,
        seed=DEFAULT_SEED,
    )
    WORK_DIR.mkdir(parents=True, exist_ok=True)
    if VAULT.exists():
        copied = False
    else:
        shutil.copytree(CORPUS_ROOT / RESOURCES_DIR, VAULT / RESOURCES_DIR)
        shutil.copy2(CORPUS_ROOT / MANIFEST_NAME, VAULT / MANIFEST_NAME)
        copied = True
    problems = verify(VAULT, manifest)
    if problems:
        raise SystemExit(f"el vault del bench no coincide con el corpus: {problems[:5]}")
    models_link = VAULT / ".tepochcalli" / "models"
    if copied:
        link_model_cache(VAULT, resolve_model_cache())
    if not models_link.exists():
        raise SystemExit(f"falta el cache de modelo en {models_link} (recrea el vault)")
    queries = _sample_queries(manifest, N_QUERIES, QUERY_SEED, QUERY_WORDS)
    return {
        "phase": "prepare",
        "elapsed_ms": round((time.monotonic() - started) * 1000),
        "corpus": {
            "root": str(CORPUS_ROOT),
            "reused": reused,
            "seed": manifest.seed,
            "generator_version": manifest.generator_version,
            "totals": manifest.to_dict()["totals"],
            "tree_sha256": manifest.tree_sha256,
        },
        "vault": str(VAULT),
        "vault_copied": copied,
        "vault_verified": len(problems) == 0,
        "models_cache": str(models_link.resolve()),
        "query_seed": QUERY_SEED,
        "query_words": QUERY_WORDS,
        "queries": queries,
    }


def _phase_index() -> dict[str, Any]:
    """ONE cold indexing of the vault (Phase 1 `refresh_blocking`) + row count."""
    from tepochcalli_flow import app as flow_app
    from tepochcalli_flow.adapters.lancedb_reader import LanceDBChunkReader
    from tepochcalli_flow.layout import DB_RELPATH

    assert os.environ.get(VAULT_ROOT_ENV) == str(VAULT), (
        "the index phase must run with the bench vault in TEPOCHCALLI_VAULT_ROOT"
    )
    expected = DEFAULT_MD_FILES + DEFAULT_PDF_FILES
    swap_start = _swap_free_kb()
    wall = time.perf_counter()
    report = flow_app.refresh_blocking()
    wall_ms = round((time.perf_counter() - wall) * 1000)
    if report.locked:
        raise SystemExit("[index] refresh inesperadamente locked=True")
    if report.scanned != expected:
        raise SystemExit(f"[index] scanned={report.scanned} != {expected}")
    if report.indexed != expected:
        # Criterion premise: the corpus REALLY indexed; a per-file failure
        # absorbed into `skipped` (F-T7-2 lesson) would invalidate the measurement.
        raise SystemExit(
            f"[index] indexed={report.indexed} != {expected} (skipped={report.skipped})"
        )
    rows = asyncio.run(LanceDBChunkReader(VAULT / DB_RELPATH, embed=lambda text: []).count_rows())
    if rows < expected:
        raise SystemExit(f"[index] filas={rows} < {expected} ficheros: índice incompleto")
    return {
        "phase": "index",
        "elapsed_ms": report.elapsed_ms,
        "wall_ms": wall_ms,
        "scanned": report.scanned,
        "indexed": report.indexed,
        "skipped": report.skipped,
        "rows": rows,
        "roots": list(report.roots),
        "rss_peak_kib": _vm_hwm_kib(),
        "swap_free_kb_start": swap_start,
        "swap_free_kb_end": _swap_free_kb(),
    }


def _phase_queries() -> dict[str, Any]:
    """Run the 100 queries over REAL stdio: `client_ms` (includes IPC) and the handler's.

    `took_ms`.
    """
    queries = _load("prepare")["queries"]
    warm, calls = _stdio_phase(VAULT, [item["query"] for item in queries])
    return {"phase": "queries", "n": len(calls), "warm": warm, "calls": calls}


def _phase_stages() -> dict[str, Any]:
    """Per-stage budget with 100 samples (`_stage_phase` of `bench_search.py`)."""
    queries = _load("prepare")["queries"]
    meta, stages = _stage_phase(VAULT, [item["query"] for item in queries])
    return {"phase": "stages", "meta": meta, "stages": stages}


def _phase_legs() -> dict[str, Any]:
    """Measure the three legs over the SAME index: hybrid (production), ANN-only and FTS-only.

    * **hybrid:** `LanceDBChunkReader.search` — the exact path the
    server uses (embeddings + ANN+FTS + RRF), with no IPC.
    * **ANN-only:** `nearest_to(vector)` over the SAME table, with the same
    embedder and connection opened/closed per call; no `nearest_to_text`.
    * **FTS-only:** `query_type="fts"`, depth 50, to know where the
    source file ranks when only BM25 scores it.
    """
    import lancedb
    from tepochcalli_flow.adapters.lancedb_reader import LanceDBChunkReader
    from tepochcalli_flow.config import load_config
    from tepochcalli_flow.layout import DB_RELPATH, TABLE_NAME
    from tepochcalli_mcp.backend import _read_embedder

    queries = _load("prepare")["queries"]
    config = load_config(VAULT)
    config.apply_model_cache_env()
    embed = _read_embedder(config)
    reader = LanceDBChunkReader(VAULT / DB_RELPATH, embed=embed)

    async def run() -> list[dict[str, Any]]:
        db = await lancedb.connect_async(str(VAULT / DB_RELPATH))
        try:
            table = await db.open_table(TABLE_NAME)
            records: list[dict[str, Any]] = []
            for item in queries:
                query = item["query"]
                started = time.perf_counter()
                hybrid = [chunk.source_path for chunk in await reader.search(query, TOP_K)]
                hybrid_ms = round((time.perf_counter() - started) * 1000, 1)
                vector = await asyncio.to_thread(embed, query)
                started = time.perf_counter()
                ann_rows = await (
                    table.query().nearest_to(vector).select(["source_path"]).limit(TOP_K).to_list()
                )
                ann_ms = round((time.perf_counter() - started) * 1000, 1)
                fts = await table.search(query, query_type="fts", fts_columns="text")
                fts_rows = await fts.select(["source_path"]).limit(FTS_DEPTH).to_list()
                records.append(
                    {
                        **item,
                        "hybrid_paths": hybrid,
                        "ann_paths": [str(row["source_path"]) for row in ann_rows],
                        "fts_paths": [str(row["source_path"]) for row in fts_rows],
                        "hybrid_ms": hybrid_ms,
                        "ann_ms": ann_ms,
                    }
                )
            return records
        finally:
            db.close()  # type: ignore[no-untyped-call]  # close() unannotated in lancedb 0.40.0

    return {"phase": "legs", "n_rows": len(queries), "queries": asyncio.run(run())}


def _phase_probe() -> dict[str, Any]:
    """Probe of the ES/EN FTS drift mechanism over a tiny vault (see `fts_probe`)."""
    from fts_probe import run_probe

    return {
        "phase": "probe",
        **run_probe(PROBE_VAULT, vault_root_env=VAULT_ROOT_ENV, top_k=TOP_K),
    }


def _recall(records: list[dict[str, Any]], key: str) -> dict[str, Any]:
    """`recall@5` and MRR of the source file within `records[*][key]`."""
    hits = 0
    reciprocal = 0.0
    for record in records:
        paths = record[key]
        if record["source_path"] in paths:
            hits += 1
            reciprocal += 1.0 / (paths.index(record["source_path"]) + 1)
    total = len(records)
    return {
        "recall_at_5": round(hits / total, 4),
        "hits": hits,
        "n": total,
        "mrr": round(reciprocal / total, 4),
    }


def _phase_report() -> dict[str, Any]:
    """Join the phases, applies thresholds and archives the evidence JSON."""
    prepare = _load("prepare")
    index = _load("index")
    queries = _load("prepare")["queries"]
    calls = _load("queries")["calls"]
    stage_payload = _load("stages")
    legs = _load("legs")["queries"]
    probe = _load("probe")
    if len(calls) != len(queries) or len(legs) != len(queries):
        raise SystemExit("n de consultas inconsistente entre fases")

    client = [float(record["client_ms"]) for record in calls]
    took = [float(record["took_ms"]) for record in calls]
    ipc = [client_ms - took_ms for client_ms, took_ms in zip(client, took, strict=True)]
    stages = stage_payload["stages"]
    samples = {
        "embed": [float(record["embed_ms"]) for record in stages],
        "ann_fts": [float(record["chunks_ms"]) - float(record["embed_ms"]) for record in stages],
        "assembly": [
            float(record["handler_ms"])
            - float(record["chunks_ms"])
            - float(record["index_models_ms"])
            + float(record["json_ms"])
            for record in stages
        ],
        "ipc": ipc,
    }
    stages_block = {
        name: _p95_block(values, STAGE_BUDGETS_MS[name]) for name, values in samples.items()
    }
    # The handler reads the index state on EVERY call (`index_models`); the
    # spec table has no row for that, so it is published apart: without
    # it the four stages do not reconcile with the measured total.
    index_state = [float(record["index_models_ms"]) for record in stages]
    index_state_p95 = round(_nearest_rank_p(index_state, 0.95), 1)
    stages_block["index_state"] = {
        "method": (
            "DIRECTA: `_VaultSearchBackend.index_models` (lectura del estado del índice) "
            "por llamada; NO está en la tabla de presupuesto de spec-mcp-server"
        ),
        "p95_ms": index_state_p95,
        "budget_ms": None,
        "pass": None,
        "min": round(min(index_state), 1),
        "max": round(max(index_state), 1),
    }
    p95_client = _nearest_rank_p(client, 0.95)
    p95_took = _nearest_rank_p(took, 0.95)
    latency_pass = p95_client < BUDGET_MS and all(
        block["pass"] for name, block in stages_block.items() if name != "index_state"
    )
    reconciliation = {
        "stage_p95_sum_ms": round(
            sum(block["p95_ms"] for block in stages_block.values() if block["budget_ms"]), 1
        ),
        "plus_index_state_p95_ms": round(index_state_p95, 1),
        "total_vs_p95_client_ms": p95_client,
        "note": "las cuatro etapas de la spec + `index_state` reconstruyen el total cliente",
    }

    def arm(key: str, source: list[dict[str, Any]]) -> dict[str, Any]:
        """`recall@5`/MRR of `source[*][key]` against the expected `source_path`."""
        rows = [{"source_path": r["source_path"], "paths": r[key]} for r in source]
        return _recall(rows, "paths")

    server = [
        {"source_path": q["source_path"], "paths": c["top_paths"]}
        for q, c in zip(queries, calls, strict=True)
    ]
    server_recall = _recall(server, "paths")
    hybrid_recall = arm("hybrid_paths", legs)
    ann_recall = arm("ann_paths", legs)
    fts_ranks = [
        r["fts_paths"].index(r["source_path"]) + 1 if r["source_path"] in r["fts_paths"] else None
        for r in legs
    ]

    def by_kind(kind: str, key: str) -> dict[str, Any]:
        """`recall@5` restricted to queries of one source kind (md | pdf)."""
        rows = [
            {"source_path": r["source_path"], "paths": r[key]} for r in legs if r["kind"] == kind
        ]
        return _recall(rows, "paths")

    fts_block = {
        "ranked_top_5": sum(rank is not None and rank <= TOP_K for rank in fts_ranks),
        "ranked_top_50": sum(rank is not None for rank in fts_ranks),
        "not_found_in_50": sum(rank is None for rank in fts_ranks),
        "n": len(fts_ranks),
        "mean_rank_when_found": round(
            sum(rank for rank in fts_ranks if rank is not None)
            / max(1, sum(rank is not None for rank in fts_ranks)),
            1,
        ),
    }
    ann_recall_at_5 = float(ann_recall["recall_at_5"])
    hybrid_recall_at_5 = float(hybrid_recall["recall_at_5"])
    if ann_recall_at_5 == 0:
        drift: dict[str, Any] = {
            "relative_drop": None,
            "exceeds_threshold": False,
            "reason": (
                "recall ANN-only = 0: la caída RELATIVA no está definida y la pierna FTS "
                "solo puede sumar; se publica el recall absoluto de cada brazo"
            ),
        }
    else:
        relative_drop = (ann_recall_at_5 - hybrid_recall_at_5) / ann_recall_at_5
        drift = {
            "relative_drop": round(relative_drop, 4),
            "exceeds_threshold": relative_drop > DRIFT_MAX_RELATIVE_DROP,
            "reason": f"umbral T0/CP-0: caída relativa > {DRIFT_MAX_RELATIVE_DROP:.0%}",
        }

    payload_created = [str(path) for path in (PAYLOAD_DB, PAYLOAD_MODELS) if path.exists()]
    if payload_created:
        raise SystemExit(f"el payload fue contaminado: {payload_created}")
    result = {
        "metric": "criterio 3 a escala (10k md + 1k pdf) + deriva FTS ES/EN — Phase 6 T4",
        "verdict": "PASS" if latency_pass else "FAIL",
        "budget_ms": BUDGET_MS,
        "n": len(client),
        "percentile_definition": (
            "nearest-rank: sorted[ceil(0.95*n)-1]; con n=100 es el 95º valor ordenado"
        ),
        "p95_client_ms": p95_client,
        "p95_server_took_ms": p95_took,
        "samples_client_ms": [round(value) for value in client],
        "samples_server_took_ms": [round(value) for value in took],
        "samples_ipc_ms": [round(value, 1) for value in ipc],
        "stages": stages_block,
        "stage_measurement": {
            "note": (
                "embed e IPC ~directos; ANN+FTS y ensamblado son estimaciones por DIFERENCIA "
                "(método y margen por etapa en cada bloque y en bench_search.py)"
            ),
            "spec_table_ms": STAGE_BUDGETS_MS,
            "chunks_indexed": stage_payload["meta"]["chunks_indexed"],
        },
        "recall": {
            "hybrid_server": server_recall,
            "hybrid_in_process": hybrid_recall,
            "ann_only_in_process": ann_recall,
            "fts_leg": fts_block,
            "hybrid_by_kind": {
                "md": by_kind("md", "hybrid_paths"),
                "pdf": by_kind("pdf", "hybrid_paths"),
            },
            "ann_by_kind": {"md": by_kind("md", "ann_paths"), "pdf": by_kind("pdf", "ann_paths")},
            "hybrid_also_fts_top5": sum(r["source_path"] in r["fts_paths"][:TOP_K] for r in legs),
        },
        "reconciliation": reconciliation,
        "drift": {
            **drift,
            "threshold_relative_drop": DRIFT_MAX_RELATIVE_DROP,
            "arms": "mismo corpus, mismas 100 consultas, MISMO índice (sin reindexar entre brazos)",
        },
        "probe": probe,
        "index": index,
        "corpus": prepare["corpus"],
        "queries": queries,
        "host": _host_block(VAULT),
        "query_seed": QUERY_SEED,
        "query_words": QUERY_WORDS,
        "top_k": TOP_K,
        "generated_utc": datetime.now(UTC).isoformat(),
        "commands": [f"just python-bench-search-scale --phase {name}" for name in PHASES],
    }
    DIAGNOSIS_JSON.parent.mkdir(parents=True, exist_ok=True)
    DIAGNOSIS_JSON.write_text(json.dumps(result, indent=2, ensure_ascii=False), encoding="utf-8")
    return result


def _swap_free_kb() -> int | None:
    """Return the current SwapFree (kB) — swap pressure would inflate the p95 (T10 lesson)."""
    for line in Path("/proc/meminfo").read_text(encoding="utf-8").splitlines():
        if line.startswith("SwapFree:"):
            return int(line.split()[1])
    return None


PHASES: dict[str, Any] = {
    "prepare": _phase_prepare,
    "index": _phase_index,
    "queries": _phase_queries,
    "stages": _phase_stages,
    "legs": _phase_legs,
    "probe": _phase_probe,
    "report": _phase_report,
}


def _measure_env() -> None:
    """Env of the measurement phases: bench vault + model cache + offline."""
    models = VAULT / ".tepochcalli" / "models"
    os.environ[VAULT_ROOT_ENV] = str(VAULT)
    os.environ["HF_HOME"] = str(models)
    os.environ["SENTENCE_TRANSFORMERS_HOME"] = str(models)
    os.environ.update(offline_env(resolve_model_cache()))
    os.environ.pop("COCOINDEX_DB", None)


def _run_all() -> int:
    """Run the seven phases in order, each in its own process and in the foreground."""
    payload = _phase_prepare()  # in the parent: there is no model symlink to resolve yet
    _save("prepare", payload)
    _emit(payload)
    _measure_env()
    for name in ("index", "queries", "stages", "legs", "probe", "report"):
        print(f"=== fase {name} ===", flush=True)
        subprocess.run([sys.executable, str(Path(__file__).resolve()), "--phase", name], check=True)
    return 0


def main() -> int:
    """CLI: `--phase <phase>` runs one phase; `--phase all` chains them."""
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument(
        "--phase", required=True, choices=[*PHASES, "all"], help="fase del bench a correr"
    )
    args = parser.parse_args()
    if args.phase == "all":
        return _run_all()
    if args.phase != "prepare":
        _measure_env()
    payload = PHASES[args.phase]()
    _save(args.phase, payload)
    _emit(payload)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
