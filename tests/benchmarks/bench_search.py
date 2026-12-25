"""Bench `search` <500 ms p95 (criterion 3) + measured PER-STAGE budget — T7.

Protocol source of truth: **specs/spec-mcp-server.md §Latency budget**
(measurement point = tool-call received → serialized response,
query embed included; stage table: embed ≤120 · ANN+FTS ≤200 ·
assembly ≤30 · IPC ≤150 · total ≤500) and **tasks/todo.md T7** (AC: p95 <500 ms
over a 100-file fixture publishing n and the percentile method).

What it measures and what it does not
-------------------------------------
* **stdio phase (the criterion-3 figure):** ONE child server
`python -m tepochcalli_mcp` over real stdio; the parent times the COMPLETE
client call (`client_ms`, from `call_tool` to parsed payload) and reads
the `took_ms` the handler reports inside. BOTH p95s are published:
`p95_client_ms` (gate door: includes IPC, the real experience) and
`p95_server_took_ms` (the spec's measurement point, inside the handler).
ONE warm-up call BEFORE the 20 samples: the server's FIRST search
builds the reader + MiniLM inside the child (seconds) — the spec
excludes the process cold start from the measurement, just as bench_delta
excludes the cold index.
* **stage phase (per-stage budget):** runs IN THE DRIVER with the
SAME components as the composition root (`build_embedder(config)` +
`LanceDBChunkReader` + real `tools/search.py` handler + `_VaultSearchBackend`
for the index state), instrumented from OUTSIDE — without touching `flow/`
nor `mcp/`. Each stage states its method and its margin in the published JSON:

* **embed — DIRECT MEASUREMENT.** `_timed_embed` wraps the real
text→vector callable and times the call INSIDE the worker thread
(`asyncio.to_thread`, the same context as production). Margin: ~µs of the
two `perf_counter` reads + the wrapper; the thread hop is NOT counted
(it stays outside the window).
* **ANN+FTS — DIFFERENCE within the same call** (`chunks_ms −
embed_ms`, both taken in the reader's `search`). That includes LanceDB
connection open/close, the hybrid query, `to_list`, the mapping to
`CitedChunk` and — honestly — the embed thread's scheduling wait
(possible ms under load). Margin: ~µs of clock; it is an estimate by
difference, not a timing of LanceDB's internal query (which would
require instrumenting `flow/`, forbidden in T7).
* **assembly — DIFFERENCE + direct JSON**: `handler_ms − chunks_ms −
index_models_ms` (validation, seams, `apply_budget`, dict assembly) plus
`json_ms` measured DIRECTLY over `tepochcalli_mcp.tools.json_result`
(the real `content[0].text`). Margin: includes the handler's fixed overhead
(µs-ms) and the `asyncio.run` per iteration — attributed to this stage on
purpose.
* **IPC — client − server DIFFERENCE per stdio call**
(`client_ms − took_ms`). Includes SDK dispatch, JSON-RPC framing,
pipes, the server-side SERIALIZATION (it happens before the client
sees the response) and ±0.5 ms of `took_ms` quantization (integer).

Percentile definition (nearest-rank, stated on purpose)
--------------------------------------------------------
p95 by nearest-rank: `sorted_samples[ceil(0.95 * n) - 1]` (helper
`_nearest_rank_p` REUSED from `bench_delta.py`). With **n = 20**, `ceil(19)
= 19` ⇒ the p95 is the **19th ordered value** (the second largest of 20).
Consequences for outliers, learned painfully at n=10 (where p95
collapsed to the maximum): with n=20 **a single isolated spike does NOT
determine the p95**, but the TWO slowest runs weigh in (the 19th counts in full). The
20 raw samples of each stage are published so the reader can judge.

Reproduction (every knob, fixed by default)
------------------------------------------
* Deterministic corpus: `WORDS` + `_corpus_text` from `bench_delta.py` (SAME
vocabulary/sizes as the sibling bench) for **100 files** md/txt — the
AC says “100-file fixture”; the indexer is the SAME entrypoint used by
T2's 100-chunk fixture (`refresh_blocking()` of the flow in an
isolated subprocess), no other one is invented.
* 20 deterministic queries (`QUERIES`) rotated per run; `top_k=5` (the
contract default and the one TRD §6 criterion 3 cites).
* Process: ONE driver subprocess (isolated global cocoindex environment,
`bench_delta` pattern) that indexes, measures over stdio and measures stages; the parent
only orchestrates and reports.
* Model: `tepochcalli_flow.config` defaults (no `tepochcalli.toml`),
SYMLINK cache to the cache resolved by `model_cache` (external `HF_HOME` >
`~/.cache/huggingface`), offline if the snapshot is already cached.

Idempotency guarantees (never dirties the repo)
-----------------------------------------------
* Vault under `/tmp/opencode/tepochcalli-t1-spike/bench-search/` (deleted at
the end unless `--keep`); `tests/fixtures/` untouched.
* `obsidian-workspace/.tepochcalli/{db,models}` (payload) is NOT created: the parent
verifies it at the end and aborts if they existed (same seal as bench_delta).

Usage (via Justfile recipes — the command gatekeeper):
just bench-search              # local: 20 runs, nearest-rank p95, stages
just bench-search --smoke      # CI: 1 run with a generous threshold, NO percentile
just bench-search --keep       # keep the temporary vault for inspection

Smoke mode (`--smoke`) — the ONLY `search` gate that can run in CI
------------------------------------------------------------------
`--smoke` indexes the SAME 100-file corpus (the AC premise) and runs
ONE single stdio search with a **generous 5000 ms threshold** (~10× margin
over the expected) and computes NO percentile at all: the real p95 above is a
documented LOCAL measurement and never runs in CI (same discipline as
`bench_delta.py --smoke` and the T3 anti-flake rule: the suite's assertions
do not depend on the clock). The stage phase does not run in smoke either.

Marked `slow`: if pytest collected this file (outside `testpaths`), the
`pytestmark` below deselects it under the default `-m 'not
slow'` filter — in the correctness suite NOTHING in this file runs.
"""

from __future__ import annotations

import argparse
import asyncio
import json
import os
import platform
import random
import shutil
import subprocess
import sys
import tempfile
import time
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from bench_delta import WORDS, _corpus_text, _host_block, _nearest_rank_p  # noqa: E402
from model_cache import link_model_cache, offline_env, resolve_model_cache  # noqa: E402

pytestmark = pytest.mark.slow
"""If pytest collects this file, it never runs without `-m slow` (see docstring)."""

SEED = 20261026
"""Corpus seed: with this integer the files and queries are identical."""

N_FILES = 100
"""md/txt corpus size (T7 AC: “100-file fixture”)."""

N_RUNS = 20
"""Budget runs (frozen methodology: n=20, nearest-rank)."""

TOP_K = 5
"""`top_k` of the calls: the contract default (TRD §6 criterion 3)."""

BUDGET_MS = 500
"""Gate 3: p95 (nearest-rank, n=20) of the CLIENT call < 500 ms."""

STAGE_BUDGETS_MS: dict[str, float] = {
    "embed": 120.0,
    "ann_fts": 200.0,
    "assembly": 30.0,
    "ipc": 150.0,
}
"""Stage table of spec-mcp-server §Latency budget (p95)."""

SMOKE_RUNS = 1
"""Runs of `--smoke` mode (CI gate): ONE search, no percentile."""

SMOKE_BUDGET_MS = 5000
"""Generous smoke threshold ~10× (catches order-of-magnitude regressions)."""

BENCH_DIR = Path("/tmp/opencode/tepochcalli-t1-spike/bench-search")
"""Temporary vaults of the bench (btrfs/NVMe, outside the repo)."""

REPO_ROOT = Path(__file__).resolve().parents[2]

PAYLOAD_DB = REPO_ROOT / "obsidian-workspace" / ".tepochcalli" / "db"
PAYLOAD_MODELS = REPO_ROOT / "obsidian-workspace" / ".tepochcalli" / "models"

NONET_DIR = Path(__file__).resolve().parents[1] / "support" / "nonet"
"""Zero-network canary (`sitecustomize.py`) — goes to the child server's PYTHONPATH."""

VAULT_ROOT_ENV = "TEPOCHCALLI_VAULT_ROOT"
"""Flow vault env (contract of `tepochcalli_flow.app.VAULT_ROOT_ENV`).

Local constant so the PARENT does not import `app` (it drags in cocoindex); the
driver asserts equality with the real name — if the contract changed, the
bench bursts instead of pointing at a phantom vault.
"""

QUERIES: list[str] = [
    f"{WORDS[index]} {WORDS[(index + 7) % len(WORDS)]} y {WORDS[(index * 3) % len(WORDS)]}"
    for index in range(N_RUNS)
]
"""20 deterministic queries over the corpus vocabulary (rotation per run)."""


def _emit(obj: dict[str, Any]) -> None:
    """Print one JSON record per line (the parent parses it; stdout is JSON only)."""
    print(json.dumps(obj), flush=True)


def _swap_free_kb() -> int | None:
    """Return the current SwapFree (kB) — swap pressure that would inflate the p95 (T10 lesson)."""
    for line in Path("/proc/meminfo").read_text(encoding="utf-8").splitlines():
        if line.startswith("SwapFree:"):
            return int(line.split()[1])
    return None


def _stdio_phase(vault: Path, queries: list[str]) -> tuple[dict[str, Any], list[dict[str, Any]]]:
    """REAL stdio measurement phase: client → child server → payload (includes IPC).

    Returns `(warm, calls)`: the warm-up call —outside the
    samples, it builds the reader and loads MiniLM inside the child— and one record
    per run with `client_ms` (client clock), `took_ms` (the HANDLER's clock
    inside the payload), `results_n`, `truncated` and `top_paths`.
    Any `is_error` aborts the bench: measuring errors does not measure `search`.

    Parametrized by `queries` (Phase 6 T4 reuses it with n=100 sampled from the
    scale corpus); this bench's driver passes it its 20 `QUERIES`.
    """
    from mcp import ClientSession, StdioServerParameters
    from mcp.client.stdio import stdio_client

    env = {**os.environ, VAULT_ROOT_ENV: str(vault)}
    pythonpath = [str(NONET_DIR)]
    if existing := os.environ.get("PYTHONPATH"):
        pythonpath.append(existing)
    env["PYTHONPATH"] = os.pathsep.join(pythonpath)

    warm_record: dict[str, Any] = {}
    calls: list[dict[str, Any]] = []

    async def go() -> None:
        params = StdioServerParameters(
            command=sys.executable, args=["-P", "-m", "tepochcalli_mcp"], env=env
        )
        async with stdio_client(params) as (read, write):
            async with ClientSession(read, write) as session:
                await session.initialize()
                warm = await session.call_tool("search", {"query": queries[0], "top_k": TOP_K})
                if warm.is_error:
                    raise SystemExit(
                        f"[warm] the server replied with an error: {warm.content[0].text}"
                    )
                warm_payload = json.loads(warm.content[0].text)
                if "error" in warm_payload:
                    raise SystemExit(f"[warm] search failed: {warm_payload}")
                warm_record.update(
                    {
                        "client_ms": None,
                        "took_ms": warm_payload["took_ms"],
                        "results_n": len(warm_payload["results"]),
                    }
                )
                for index, query in enumerate(queries):
                    t0 = time.perf_counter()
                    result = await session.call_tool("search", {"query": query, "top_k": TOP_K})
                    client_ms = round((time.perf_counter() - t0) * 1000)
                    payload = json.loads(result.content[0].text)
                    if result.is_error or "error" in payload:
                        raise SystemExit(f"[call {index}] search failed: {payload}")
                    calls.append(
                        {
                            "i": index,
                            "query": query,
                            "client_ms": client_ms,
                            "took_ms": payload["took_ms"],
                            "results_n": len(payload["results"]),
                            "truncated": payload["truncated"],
                            "top_paths": [
                                str(chunk["source_path"]) for chunk in payload["results"]
                            ],
                        }
                    )

    asyncio.run(go())
    return warm_record, calls


def _stage_phase(vault: Path, queries: list[str]) -> tuple[dict[str, Any], list[dict[str, Any]]]:
    """PER-STAGE budget measured in-process — see methods and margins in the docstring.

    Returns `(stage_meta, stages)`: index rows and one record per run
    with the raw intervals from which the parent derives embed/ANN+FTS/
    assembly. No internal instrumentation: only wrappers over the SAME
    objects the composition root builds (`flow/` and `mcp/` untouched).
    Parametrized by `queries` (Phase 6 T4 reuses it with n=100).
    """
    from tepochcalli_flow.adapters.lancedb_reader import LanceDBChunkReader
    from tepochcalli_flow.config import load_config
    from tepochcalli_flow.layout import DB_RELPATH
    from tepochcalli_flow.ports import CitedChunk
    from tepochcalli_mcp.backend import _read_embedder, _VaultSearchBackend
    from tepochcalli_mcp.tools import json_result
    from tepochcalli_mcp.tools import search as search_handler

    config = load_config(vault)
    config.apply_model_cache_env()
    real_embed = _read_embedder(config)
    embed_calls: list[float] = []

    def _timed_embed(text: str) -> list[float]:
        """Real embed timed DIRECTLY (same window as production)."""
        started = time.perf_counter()
        try:
            return real_embed(text)
        finally:
            embed_calls.append((time.perf_counter() - started) * 1000)

    reader = LanceDBChunkReader(vault / DB_RELPATH, embed=_timed_embed)
    real_backend = _VaultSearchBackend(vault, config)
    last: dict[str, float] = {}

    class _TimedBackend:
        """`SearchBackend` with the SAME components as `server`, timed from outside."""

        @property
        def expected_model(self) -> str:
            """Delegates to the composition root's real backend."""
            return real_backend.expected_model

        async def index_models(self) -> set[str]:
            """Index state (same `_select` seam) with its interval."""
            started = time.perf_counter()
            try:
                return await real_backend.index_models()
            finally:
                last["index_models"] = (time.perf_counter() - started) * 1000

        async def cited_chunks(
            self, query: str, top_k: int, path_filter: str | None
        ) -> list[CitedChunk]:
            """Reader's read (embed + ANN+FTS) with its FULL interval."""
            started = time.perf_counter()
            try:
                return await reader.search(query, top_k, path_filter)
            finally:
                last["chunks"] = (time.perf_counter() - started) * 1000

    backend = _TimedBackend()

    def _run(query: str) -> dict[str, object]:
        """One run of the real handler + its `json_result`; returns the intervals."""
        embed_calls.clear()
        t0 = time.perf_counter()
        payload = asyncio.run(
            search_handler.search(
                query,
                TOP_K,
                None,
                backend_factory=lambda: backend,
                embedder_available=lambda: True,  # R1 proven (T6/T2)
            )
        )
        handler_ms = (time.perf_counter() - t0) * 1000
        if "error" in payload:
            raise SystemExit(f"[stage] search failed: {payload}")
        t0 = time.perf_counter()
        json_result(payload)
        json_ms = (time.perf_counter() - t0) * 1000
        return {
            "handler_ms": handler_ms,
            "json_ms": json_ms,
            "chunks_ms": last["chunks"],
            "index_models_ms": last["index_models"],
            "embed_ms": embed_calls[-1],
            "took_ms": payload["took_ms"],
        }

    _run(queries[0])  # warm: driver model loading OUTSIDE the samples
    rows = asyncio.run(reader.count_rows())
    stages = [{"i": index, **_run(query)} for index, query in enumerate(queries)]
    return {"chunks_indexed": rows}, stages


def _driver(vault: Path, smoke: bool) -> None:
    """Run in the subprocess: 100-file corpus → index → stdio phase → stages.

    `smoke=True` makes ONE single stdio call (no stages nor percentile); the
    default runs the AC's full 20-run protocol.
    """
    from tepochcalli_flow import app as flow_app

    assert VAULT_ROOT_ENV == flow_app.VAULT_ROOT_ENV, (
        "the bench's local env diverged from the flow contract"
    )
    runs = SMOKE_RUNS if smoke else N_RUNS
    resources = vault / "00-resources"
    resources.mkdir(parents=True, exist_ok=True)
    rng = random.Random(SEED)
    for index in range(N_FILES):
        name = f"nota-{index:02d}." + ("md" if index % 2 == 0 else "txt")
        (resources / name).write_text(_corpus_text(index, rng), encoding="utf-8")

    swap_start = _swap_free_kb()
    _emit({"kind": "start", "python": platform.python_version(), "pid": os.getpid()})

    wall = time.perf_counter()
    report = flow_app.refresh_blocking()
    index_wall_ms = round((time.perf_counter() - wall) * 1000)
    if report.locked:
        raise SystemExit("[index] refresh unexpectedly locked=True")
    if report.scanned != N_FILES:
        raise SystemExit(f"[index] scanned={report.scanned} != {N_FILES}")
    if report.indexed != N_FILES:
        # AC premise: the 100 files REALLY indexed — a per-file failure
        # absorbed into `skipped` (F-T7-2 lesson) cannot pass unnoticed.
        raise SystemExit(
            f"[index] indexed={report.indexed} != {N_FILES} (skipped={report.skipped})"
        )
    _emit(
        {
            "kind": "index",
            "scanned": report.scanned,
            "indexed": report.indexed,
            "skipped": report.skipped,
            "elapsed_ms": report.elapsed_ms,
            "wall_ms": index_wall_ms,
        }
    )

    warm_record, calls = _stdio_phase(vault, QUERIES[:runs])
    _emit({"kind": "warm", **warm_record})
    for record in calls:
        _emit({"kind": "call", **record})
    if not smoke:
        meta, stages = _stage_phase(vault, QUERIES)
        _emit({"kind": "stage_meta", **meta})
        for record in stages:
            _emit({"kind": "stage", **record})
    _emit(
        {
            "kind": "done",
            "swap_free_kb_start": swap_start,
            "swap_free_kb_end": _swap_free_kb(),
        }
    )


def _p95_block(samples: list[float], budget: float) -> dict[str, Any]:
    """Stage block: nearest-rank p95 (n=20), budget and verdict."""
    p95 = _nearest_rank_p(samples, 0.95)
    return {
        "p95_ms": round(p95, 1),
        "budget_ms": budget,
        "pass": p95 < budget,
        "samples": [round(sample, 1) for sample in samples],
        "min": round(min(samples), 1),
        "max": round(max(samples), 1),
    }


def _parent(keep_vault: bool, out_path: Path | None, smoke: bool) -> int:
    """Orchestrates: temporary vault → driver → verdict → published JSON + summary."""
    runs = SMOKE_RUNS if smoke else N_RUNS
    BENCH_DIR.mkdir(parents=True, exist_ok=True)
    vault = Path(tempfile.mkdtemp(prefix="bench-search-", dir=BENCH_DIR))
    try:
        cache = resolve_model_cache()
        models_link = link_model_cache(vault, cache)
        host = _host_block(vault)
        env = {
            **os.environ,
            VAULT_ROOT_ENV: str(vault),
            "HF_HOME": str(models_link),
            "SENTENCE_TRANSFORMERS_HOME": str(models_link),
            **offline_env(cache),
        }
        env.pop("COCOINDEX_DB", None)
        bench_start = datetime.now(UTC)
        cmd = [sys.executable, str(Path(__file__).resolve()), "--driver", str(vault)]
        proc = subprocess.run(
            cmd + (["--smoke"] if smoke else []),
            env=env,
            capture_output=True,
            text=True,
            timeout=3600,
            check=False,
        )
        if proc.returncode != 0:
            print(proc.stderr[-8000:], file=sys.stderr)
            raise SystemExit(f"the bench driver failed (rc={proc.returncode})")

        index_record: dict[str, Any] = {}
        warm_record: dict[str, Any] = {}
        calls: list[dict[str, Any]] = []
        stages: list[dict[str, Any]] = []
        stage_meta: dict[str, Any] = {}
        done: dict[str, Any] = {}
        for line in proc.stdout.splitlines():
            stripped = line.strip()
            if not stripped.startswith("{"):
                continue
            record = json.loads(stripped)
            kind = record["kind"]
            if kind == "index":
                index_record = record
            elif kind == "warm":
                warm_record = record
            elif kind == "call":
                calls.append(record)
            elif kind == "stage":
                stages.append(record)
            elif kind == "stage_meta":
                stage_meta = record
            elif kind == "done":
                done = record
        if len(calls) != runs:
            raise SystemExit(f"expected {runs} calls, got {len(calls)}")
        if not smoke and len(stages) != N_RUNS:
            raise SystemExit(f"expected {N_RUNS} stage runs, got {len(stages)}")

        client = [float(record["client_ms"]) for record in calls]
        took = [float(record["took_ms"]) for record in calls]
        ipc = [client_ms - took_ms for client_ms, took_ms in zip(client, took, strict=True)]
        percentile_definition = (
            "nearest-rank: sorted[ceil(0.95*n)-1]; with n=20 it is the 19th "
            "ordered value (second largest) — an isolated outlier does not determine it, "
            "but the 2 slowest runs weigh in"
        )

        stages_block: dict[str, Any] = {}
        if smoke:
            verdict = "PASS" if client[0] < SMOKE_BUDGET_MS else "FAIL"
            p95_client: int | None = None
            p95_took: int | None = None
        else:
            embed = [float(record["embed_ms"]) for record in stages]
            ann_fts = [float(record["chunks_ms"]) - float(record["embed_ms"]) for record in stages]
            assembly = [
                float(record["handler_ms"])
                - float(record["chunks_ms"])
                - float(record["index_models_ms"])
                + float(record["json_ms"])
                for record in stages
            ]
            methods = {
                "embed": (
                    "DIRECT: perf_counter around the build_embedder(config) callable "
                    "inside the worker thread (same context as production); margin ~µs, "
                    "the thread hop stays outside the window"
                ),
                "ann_fts": (
                    "DIFFERENCE chunks_ms − embed_ms within the SAME reader.search(): "
                    "includes connection open, hybrid query, to_list, mapping to "
                    "CitedChunk and the embed thread's scheduling wait; margin "
                    "clocks ~µs — does NOT break down LanceDB's internal query (would require "
                    "instrumenting flow/, forbidden in T7)"
                ),
                "assembly": (
                    "DIFFERENCE handler_ms − chunks_ms − index_models_ms (validation, "
                    "seams, apply_budget, dict) + json_ms MEASURED DIRECTLY over "
                    "tools.json_result; includes the handler's fixed overhead and the "
                    "asyncio.run per iteration"
                ),
                "ipc": (
                    "DIFFERENCE client_ms − took_ms per stdio call: SDK dispatch, "
                    "JSON-RPC framing, pipes, server-side serialization and ±0.5 ms of "
                    "took_ms quantization (integer)"
                ),
            }
            samples = {
                "embed": embed,
                "ann_fts": ann_fts,
                "assembly": assembly,
                "ipc": ipc,
            }
            stages_block = {
                name: {
                    "method": methods[name],
                    **_p95_block(values, STAGE_BUDGETS_MS[name]),
                }
                for name, values in samples.items()
            }
            p95_client = _nearest_rank_p(client, 0.95)
            p95_took = _nearest_rank_p(took, 0.95)
            verdict = (
                "PASS"
                if p95_client < BUDGET_MS and all(block["pass"] for block in stages_block.values())
                else "FAIL"
            )

        payload_created = [str(path) for path in (PAYLOAD_DB, PAYLOAD_MODELS) if path.exists()]
        if payload_created:
            raise SystemExit(f"the payload was contaminated: {payload_created}")

        result: dict[str, Any] = {
            "metric": (
                f"smoke search CI: 1 run vs generous threshold {SMOKE_BUDGET_MS} ms "
                "(no percentile, no stages)"
                if smoke
                else "criterion 3: p95 search client (nearest-rank, n=20) vs 500 ms + stages"
            ),
            "verdict": verdict,
            "budget_ms": SMOKE_BUDGET_MS if smoke else BUDGET_MS,
            "n": None if smoke else N_RUNS,
            "percentile_definition": None if smoke else percentile_definition,
            "p95_client_ms": p95_client,
            "p95_server_took_ms": p95_took,
            "samples_client_ms": client,
            "samples_server_took_ms": took,
            "samples_ipc_ms": [round(value, 1) for value in ipc],
            "stages": stages_block,
            "stage_measurement": (
                None
                if smoke
                else {
                    "note": (
                        "embed and IPC ~direct; ANN+FTS and assembly are estimates by "
                        "DIFFERENCE — method and margin in each block, see docstring"
                    ),
                    "spec_table_ms": STAGE_BUDGETS_MS,
                }
            ),
            "index": index_record,
            "warm": warm_record,
            "chunks_indexed": stage_meta.get("chunks_indexed"),
            "results_n_min": min(int(record["results_n"]) for record in calls),
            "host": host,
            "swap": done,
            "seed": SEED,
            "n_files": N_FILES,
            "top_k": TOP_K,
            "bench_started_utc": bench_start.isoformat(),
            "deviation_from_trd_reference_host": (
                "TRD §6 sets a clean 8GB SSD VM as reference; this measurement is on the "
                "development host (see host block) — declared as a deviation"
            ),
        }
        out_path = out_path or BENCH_DIR / (
            f"bench-search-{bench_start.strftime('%Y%m%dT%H%M%SZ')}.json"
        )
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_path.write_text(json.dumps(result, indent=2), encoding="utf-8")

        if smoke:
            print(f"=== smoke search (1 run, generous threshold) — {verdict} ===")
            print(
                f"client: {client[0]} ms < {SMOKE_BUDGET_MS} ms "
                "(no percentile: the p95 is a local measurement, never CI)"
            )
        else:
            print(f"=== bench search criterion 3 — {verdict} ===")
            print(f"p95 client (nearest-rank, n=20, 19th value): {p95_client} ms < {BUDGET_MS} ms")
            print(f"p95 server took_ms (the spec's measurement point): {p95_took} ms")
            print(
                "stages (p95 / budget): "
                + " · ".join(
                    f"{name} {block['p95_ms']}/{block['budget_ms']} ms"
                    + ("" if block["pass"] else " ❌")
                    for name, block in stages_block.items()
                )
            )
            print(f"20 samples client (ms): {[round(value) for value in client]}")
            print(f"20 samples ipc (ms): {result['samples_ipc_ms']}")
            print(
                f"chunks indexed: {result['chunks_indexed']} · "
                f"results_n min: {result['results_n_min']}"
            )
        print(
            f"initial index: {index_record.get('elapsed_ms')} ms "
            f"(scanned={index_record.get('scanned')}, indexed={index_record.get('indexed')}, "
            f"skipped={index_record.get('skipped')})"
        )
        print(f"swap free: {done.get('swap_free_kb_start')} → {done.get('swap_free_kb_end')} kB")
        print(f"JSON report: {out_path}")
        return 0 if verdict == "PASS" else 1
    finally:
        if keep_vault:
            print(f"temporary vault kept at: {vault}")
        else:
            shutil.rmtree(vault, ignore_errors=True)


def main() -> int:
    """CLI: `--driver` runs the measurement in the subprocess; default orchestrates and reports."""
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--driver", type=Path, help=argparse.SUPPRESS)
    parser.add_argument("--keep", action="store_true", help="keep the temporary vault")
    parser.add_argument("--out", type=Path, default=None, help="path of the result JSON")
    parser.add_argument(
        "--smoke",
        action="store_true",
        help="CI gate: 1 search with a generous threshold (5000 ms); "
        "does NOT compute p95 or stages",
    )
    args = parser.parse_args()
    if args.driver is not None:
        _driver(args.driver, args.smoke)
        return 0
    return _parent(args.keep, args.out, args.smoke)


if __name__ == "__main__":
    raise SystemExit(main())
