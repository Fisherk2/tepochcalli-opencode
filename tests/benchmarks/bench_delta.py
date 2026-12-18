"""Bench Δ indexing <30 s (phase metric M1, T10) — 20 runs, nearest-rank p95.

Protocol source of truth: **docs/TRD.md §6 criterion 2** — “Runs ×20:
touch/create 1-50 md files in `00-resources/`, then `index_refresh()`;
record `elapsed_ms`”; pass = **p95 < 30 000 ms**; “Large PDFs excluded and
reported separately”.

What it measures and what it does not
------------------------------------
* Measures the **warm** Δ of a corpus of **50** small md/txt files under
`00-resources/` of a **temporary vault** (`/tmp/opencode/...`, btrfs/NVMe):
the initial (cold) indexing, which includes loading the model, runs and is
reported, but **stays OUTSIDE the 20 budget samples** — the M1 budget is the
refresh Δ, not cold start.
* **PDFs excluded from the budget and reported separately (M5 hand-off):** this
bench does NOT ingest PDFs nor load Docling. The PDF cost is quoted from the
T7 measurement (not estimated here): 30-page PDF = **49-51 s warm**
(≈1.6-1.7 s/page, RSS 2048-2189 MiB); cold Docling model load =
**29-37 s**. Never mix that figure with this bench's md/txt p95.
* Measurement point: `RefreshReport.elapsed_ms` of `refresh_blocking()`
(spec-mcp-server §Tool `index_refresh`) — `time.monotonic()` inside the
entrypoint, refresh lock + update included (spec-mcp-server §latency).
Cross-checked with an external wall clock (`wall_ms`) as a sanity check.

Percentile definition (nearest-rank, stated on purpose)
--------------------------------------------------------
p95 by nearest-rank: `sorted_samples[ceil(0.95 * n) - 1]`. With **n = 20**,
`ceil(19) = 19` ⇒ the p95 is the **19th ordered value** (the second largest of
20). Consequences for outliers, learned painfully at n=10 (where p95
collapsed to the maximum): with n=20 **a single isolated spike does NOT
determine the p95** — the maximum can be anything and the p95 stays the 19th; BUT
the TWO slowest runs weigh in (the 19th counts in full), so a high p95
always means “at least two slow runs”, not a single run's sigh.
The 20 raw samples are reported so the reader can judge them.

Reproducibility (every knob, fixed by default)
----------------------------------------------
* Deterministic corpus: fixed vocabulary + `random.Random(SEED)`, sizes
1 500-4 000 bytes, ES/EN mix, alternating md/txt.
* Modification spread: run `i` (0-idx) rewrites
`1 + (i * 49) // 19` files (the first ones in canonical order): linear
ramp 1→50, deterministic.
* Modified content: version paragraph with the run index ⇒ new content
hash ⇒ real re-parse + re-embed (Δ semantics of
spec-rag-engine §Incremental semantics).
* Model: `paraphrase-multilingual-MiniLM-L12-v2` via the defaults of
`tepochcalli_flow.config` (no `tepochcalli.toml` ⇒ defaults), cpu device,
model cache as a SYMLINK to the cache resolved by `model_cache` (`HF_HOME`
external > T1 spike if it exists > `~/.cache/huggingface`; T6/T9 pattern:
HF_HOME at the symlink inside the temporary vault; never the repo — T11).
* Process: ONE subprocess for the 21 passes (global cocoindex environment,
T8 pattern); successive passes IN THE SAME process and vault work (T8 probe).

Idempotency guarantees (never dirties the repo)
-----------------------------------------------
* Vault under `/tmp/opencode/tepochcalli-t1-spike/bench/` (temporary tmp-dir,
deleted at the end unless `--keep`); `tests/fixtures/` untouched.
* `obsidian-workspace/.tepochcalli/{db,models}` (payload) is NOT created: the parent
verifies this at the end and aborts if they existed.

Usage (Phase 1 reference host; see the TRD clean-VM deviation in the
report):
cd obsidian-workspace/.tepochcalli
UV_PROJECT_ENVIRONMENT=venv uv run python ../../tests/benchmarks/bench_delta.py
UV_PROJECT_ENVIRONMENT=venv uv run python ../../tests/benchmarks/bench_delta.py --smoke

Smoke mode (`--smoke`) — the ONLY Δ gate that runs in CI
----------------------------------------------------------
`--smoke` runs ONE single Δ run (rewrites 10 of the 50 files ⇒
real, non-trivial re-parse + re-embed) with a generous 60 000 ms threshold and
does NOT compute any percentile: the M1 p95 above is a LOCAL measurement
documented (TRD §6) and never runs in CI (tasks/todo.md → T11 AC: “1-run smoke Δ
with a generous threshold; the p95 does not run in CI”). Without `--smoke`,
the default behaviour is EXACTLY that of T10 — 20 runs, nearest-rank p95
< 30 000 ms — so the published numbers stay reproducible.
"""

from __future__ import annotations

import argparse
import json
import math
import os
import platform
import random
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from model_cache import link_model_cache, offline_env, resolve_model_cache  # noqa: E402

SEED = 20261022
"""Corpus seed: with this integer the corpus and the changes are identical."""

N_FILES = 50
"""md/txt corpus size (TRD §6: “1-50 files” ⇒ 50-file corpus)."""

N_RUNS = 20
"""Budget runs (TRD §6: “Runs ×20”)."""

BUDGET_MS = 30_000
"""M1 gate: p95 (nearest-rank, n=20) < 30 000 ms."""

SMOKE_RUNS = 1
"""Runs of `--smoke` mode (CI gate): ONE single Δ, no percentile."""

SMOKE_MODIFIED_FILES = 10
"""Files rewritten by the smoke run (out of 50): a real, non-trivial Δ."""

SMOKE_BUDGET_MS = 10_000
"""Smoke threshold, bounded to a ~8x margin over the local measurement (1261 ms
per Δ pass FYI: a reasonable margin on the shared CI runner): it catches
order-of-magnitude regressions without letting the gate pass with 60 s of
slack, which would no longer catch regressions. The real M1 gate (p95 < 30 000 ms)
remains a documented LOCAL measurement (TRD §6) and does NOT run in CI (T11)."""

BENCH_DIR = Path("/tmp/opencode/tepochcalli-t1-spike/bench")
"""Where the bench's temporary vaults live (btrfs/NVMe, outside the repo).

TEMPORARY directory — created with `mkdir -p` on any host; it is not a
cache requirement (the model cache is resolved by `model_cache`, T11).
"""

REPO_ROOT = Path(__file__).resolve().parents[2]

PAYLOAD_DB = REPO_ROOT / "obsidian-workspace" / ".tepochcalli" / "db"
PAYLOAD_MODELS = REPO_ROOT / "obsidian-workspace" / ".tepochcalli" / "models"

WORDS = (
    "notas citas offsets índice lancedb cocoindex chunking vacío daemon "
    "puerto stdio mcp busqueda semantica embeddings modelo local cpu cache "
    "vault obsidian recursos revisión salida agente flujo delta refresh "
    "incremental fences heading párrafo documento texto fuente confianza "
    "prompt inyección seguridad bash script workflow phase checkpoint "
    "medida percentil latencia presupuesto gateway parser marcado listas "
    "tablas unicode nfd normalización identidad fila tabla índice ann fts "
).split()


def _corpus_text(i: int, rng: random.Random) -> str:
    """Deterministic ~1.5-4 KB body for file no. `i` (ES/EN mix)."""
    target = rng.randint(1_500, 4_000)
    title = f"Nota {i:02d}"
    lines = [f"# {title}", ""]
    size = len(title) + 4
    para = 0
    while size < target:
        para += 1
        if para % 4 == 0:
            lines.append(f"## Sección {para // 4}")
            lines.append("")
        words = [rng.choice(WORDS) for _ in range(rng.randint(40, 90))]
        # Capitalized sentence + final period: plausible text for the parser.
        body = " ".join(words)
        body = body[0].upper() + body[1:] + "."
        lines.append(body)
        lines.append("")
        size += len(body) + 4 + 40
    return "\n".join(lines)


def _driver(vault: Path, smoke: bool) -> None:
    """Run in the subprocess: initial indexing + the Δ runs, emits JSON per line.

    `smoke=True` runs ONE single run rewriting `SMOKE_MODIFIED_FILES`
    files; the default is T10's 20-run ramp, byte-identical
    (the published numbers stay reproducible).
    """
    from tepochcalli_flow import app as flow_app

    runs = SMOKE_RUNS if smoke else N_RUNS
    rng = random.Random(SEED)
    resources = vault / "00-resources"
    resources.mkdir(parents=True, exist_ok=True)
    names: list[str] = []
    for i in range(N_FILES):
        name = f"nota-{i:02d}." + ("md" if i % 2 == 0 else "txt")
        (resources / name).write_text(_corpus_text(i, rng), encoding="utf-8")
        names.append(name)

    # Swap + loadavg sampler: if the host comes under swap pressure during the
    # bench, the p95 would be inflated and it must be possible to PROVE it (T10 finding).
    swap_free: list[int] = []
    stop = threading.Event()

    def _sample() -> None:
        while not stop.is_set():
            for line in Path("/proc/meminfo").read_text().splitlines():
                if line.startswith("SwapFree:"):
                    swap_free.append(int(line.split()[1]))
                    break
            time.sleep(0.25)

    sampler = threading.Thread(target=_sample, daemon=True)
    sampler.start()

    def _emit(obj: dict[str, Any]) -> None:
        print(json.dumps(obj), flush=True)

    def _refresh(tag: str, modified: int) -> None:
        wall_start = time.monotonic()
        report = flow_app.refresh_blocking()
        wall_ms = int((time.monotonic() - wall_start) * 1000)
        _emit(
            {
                "kind": "refresh",
                "tag": tag,
                "modified_files": modified,
                "report": {
                    "scanned": report.scanned,
                    "indexed": report.indexed,
                    "skipped": report.skipped,
                    "elapsed_ms": report.elapsed_ms,
                    "locked": report.locked,
                },
                "wall_ms": wall_ms,
                "loadavg": list(os.getloadavg()),
            }
        )
        if report.locked:
            raise SystemExit(f"[{tag}] refresh inesperadamente locked=True")
        if report.scanned != N_FILES:
            raise SystemExit(f"[{tag}] scanned={report.scanned} != {N_FILES}")
        if tag != "initial" and report.indexed != modified:
            raise SystemExit(f"[{tag}] indexed={report.indexed} != ficheros modificados={modified}")

    _emit({"kind": "start", "python": platform.python_version(), "pid": os.getpid()})
    _refresh("initial", N_FILES)
    for i in range(runs):
        if smoke:
            k = SMOKE_MODIFIED_FILES  # Real Δ over 10 of the 50 files
        else:
            k = 1 + (i * (N_FILES - 1)) // (N_RUNS - 1)  # deterministic linear ramp 1→50
        for j in range(k):  # the first k in canonical order
            path = resources / names[j]
            base = path.read_text(encoding="utf-8")
            path.write_text(
                base + f"\n\n## Actualización (corrida {i})\n\n"
                f"Reescritura determinista de la corrida {i} sobre el fichero {j} "
                "para forzar re-parse y re-embed de SU contenido.\n",
                encoding="utf-8",
            )
        _refresh(f"run-{i:02d}", k)
    stop.set()
    sampler.join(timeout=2)
    _emit(
        {
            "kind": "done",
            "swap_free_kb_samples": len(swap_free),
            "swap_free_kb_min": min(swap_free) if swap_free else None,
        }
    )


def _nearest_rank_p(samples_ms: list[int], p: float) -> int:
    """Nearest-rank percentile: `sorted[ceil(p*n) - 1]` (1-idx ⇒ no. ceil(p*n))."""
    ordered = sorted(samples_ms)
    return ordered[math.ceil(p * len(ordered)) - 1]


def _host_block(vault: Path) -> dict[str, Any]:
    """Host and vault-fs description: everything observed, nothing estimated."""
    cpu_model = "?"
    for line in Path("/proc/cpuinfo").read_text().splitlines():
        if line.startswith("model name"):
            cpu_model = line.split(":", 1)[1].strip()
            break
    meminfo: dict[str, int] = {}
    for line in Path("/proc/meminfo").read_text().splitlines():
        key, _, rest = line.partition(":")
        if key in ("MemTotal", "SwapTotal", "SwapFree"):
            meminfo[key] = int(rest.split()[0])
    df = subprocess.run(
        ["df", "-T", str(vault)], capture_output=True, text=True, check=True
    ).stdout.splitlines()
    return {
        "cpu_model": cpu_model,
        "cpu_count_logical": os.cpu_count(),
        "mem_total_kb": meminfo.get("MemTotal"),
        "swap_total_kb": meminfo.get("SwapTotal"),
        "swap_free_kb_at_start": meminfo.get("SwapFree"),
        "vault_filesystem": df[1].split()[1] if len(df) > 1 else "?",
        "vault_device": df[1].split()[0] if len(df) > 1 else "?",
        "platform": platform.platform(),
    }


def _parent(keep_vault: bool, out_path: Path | None, smoke: bool) -> int:
    runs = SMOKE_RUNS if smoke else N_RUNS
    budget_ms = SMOKE_BUDGET_MS if smoke else BUDGET_MS
    BENCH_DIR.mkdir(parents=True, exist_ok=True)
    vault = Path(tempfile.mkdtemp(prefix="bench-delta-", dir=BENCH_DIR))
    try:
        cache = resolve_model_cache()
        models_link = link_model_cache(vault, cache)

        host = _host_block(vault)
        env = {
            **os.environ,
            "TEPOCHCALLI_VAULT_ROOT": str(vault),
            "HF_HOME": str(models_link),
            "SENTENCE_TRANSFORMERS_HOME": str(models_link),
            # No network only if the resolved cache already has the model (T11): when
            # cold (clean runner) the driver downloads ONCE to the CI cache.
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
            raise SystemExit(f"el driver del bench falló (rc={proc.returncode})")

        refreshes: list[dict[str, Any]] = []
        done: dict[str, Any] = {}
        for line in proc.stdout.splitlines():
            stripped = line.strip()
            if not stripped.startswith("{"):
                continue
            record = json.loads(stripped)
            if record["kind"] == "refresh":
                refreshes.append(record)
            elif record["kind"] == "done":
                done = record
        if len(refreshes) != runs + 1:
            raise SystemExit(f"esperaba {runs + 1} refreshes, llegaron {len(refreshes)}")

        initial = refreshes[0]
        cycles = refreshes[1:]
        samples = [c["report"]["elapsed_ms"] for c in cycles]
        wall_samples = [c["wall_ms"] for c in cycles]
        if smoke:
            # No percentile in smoke mode: the p95 is a local measurement (TRD §6).
            verdict = "PASS" if samples[0] < budget_ms else "FAIL"
            p95: int | None = None
        else:
            p95 = _nearest_rank_p(samples, 0.95)
            verdict = "PASS" if p95 < budget_ms else "FAIL"

        mem_after = {}
        for line in Path("/proc/meminfo").read_text().splitlines():
            key, _, rest = line.partition(":")
            if key == "SwapFree":
                mem_after["swap_free_kb_at_end"] = int(rest.split()[0])

        # Payload-cleanliness check (T10 idempotency guarantee).
        payload_created = [str(p) for p in (PAYLOAD_DB, PAYLOAD_MODELS) if p.exists()]
        if payload_created:
            raise SystemExit(f"el payload fue contaminado: {payload_created}")

        result = {
            "metric": (
                f"smoke Δ CI: 1 corrida vs umbral generoso {budget_ms} ms (sin percentil)"
                if smoke
                else "M1 Δ indexación p95 (nearest-rank, n=20) vs 30000 ms"
            ),
            "verdict": verdict,
            "budget_ms": budget_ms,
            # `p95_ms`/`percentile_definition` only in T10 mode: the p95
            # is never computed nor reported in the CI run (T11 AC).
            **(
                {
                    "p95_ms": p95,
                    "percentile_definition": (
                        "nearest-rank: sorted[ceil(0.95*n)-1]; con n=20 es el 19º valor "
                        "ordenado (segundo mayor) — un outlier aislado no lo determina"
                    ),
                }
                if not smoke
                else {}
            ),
            "stats_ms": {
                "min": min(samples),
                "median": sorted(samples)[len(samples) // 2],
                "mean": sum(samples) // len(samples),
                "max": max(samples),
            },
            "samples_ms": samples,
            "wall_ms_samples": wall_samples,
            "samples_detail": [
                {
                    "run": c["tag"],
                    "modified_files": c["modified_files"],
                    "elapsed_ms": c["report"]["elapsed_ms"],
                    "indexed": c["report"]["indexed"],
                }
                for c in cycles
            ],
            "initial_cold_ms": initial["report"]["elapsed_ms"],
            "initial_report": initial["report"],
            "host": host,
            "swap_during_run_kb": {
                "min_free": done.get("swap_free_kb_min"),
                "samples": done.get("swap_free_kb_samples"),
                **mem_after,
            },
            "bench_started_utc": bench_start.isoformat(),
            "seed": SEED,
            "n_files": N_FILES,
            "n_runs": runs,
            "pdf_policy": (
                "PDFs EXCLUIDOS del presupuesto Δ y del bench mismo (sin Docling). "
                "Coste aparte según medición T7 (no re-meditido aquí): PDF 30 págs "
                "= 49-51 s en caliente (≈1,6-1,7 s/pág, RSS 2048-2189 MiB); carga "
                "en frío Docling = 29-37 s."
            ),
            "deviation_from_trd_reference_host": (
                "TRD §6 fija VM limpia 8GB SSD como referencia; esta medición es "
                "sobre el host de desarrollo fase 1 (ver host block) — declarado "
                "como desviación, no como VM de referencia."
            ),
        }
        out_path = out_path or BENCH_DIR / (
            f"bench-run-{bench_start.strftime('%Y%m%dT%H%M%SZ')}.json"
        )
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_path.write_text(json.dumps(result, indent=2), encoding="utf-8")

        if smoke:
            print(f"=== smoke Δ (1 corrida, umbral generoso) — {verdict} ===")
            print(
                f"Δ: {samples[0]} ms < {budget_ms} ms "
                "(sin percentil: el p95 M1 es medición local, nunca CI)"
            )
        else:
            print(f"=== bench Δ M1 — {verdict} ===")
            print(f"p95 (nearest-rank, n=20, 19º valor): {p95} ms < {BUDGET_MS} ms")
        print(
            f"min/median/mean/max: {min(samples)}/"
            f"{sorted(samples)[len(samples) // 2]}/{result['stats_ms']['mean']}/{max(samples)} ms"
        )
        if not smoke:
            print(f"20 samples (ms): {samples}")
        print(
            f"initial cold index: {initial['report']['elapsed_ms']} ms "
            f"(scanned={initial['report']['scanned']}, indexed={initial['report']['indexed']})"
        )
        print(
            f"swap min free durante run: {done.get('swap_free_kb_min')} KB "
            f"(total {host['swap_total_kb']} KB; start {host['swap_free_kb_at_start']} KB, "
            f"end {result['swap_during_run_kb'].get('swap_free_kb_at_end')} KB)"
        )
        print(f"reporte JSON: {out_path}")
        return 0 if verdict == "PASS" else 1
    finally:
        if keep_vault:
            print(f"vault temporal conservado en: {vault}")
        else:
            shutil.rmtree(vault, ignore_errors=True)


def main() -> int:
    """CLI: `--driver` runs the passes in the subprocess; default orchestrates and reports."""
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--driver", type=Path, help=argparse.SUPPRESS)
    parser.add_argument("--keep", action="store_true", help="conservar el vault temporal")
    parser.add_argument("--out", type=Path, default=None, help="ruta del JSON de resultado")
    parser.add_argument(
        "--smoke",
        action="store_true",
        help="gate de CI: 1 corrida de Δ con umbral generoso (60 s); NO calcula p95",
    )
    args = parser.parse_args()
    if args.driver is not None:
        _driver(args.driver, args.smoke)
        return 0
    return _parent(args.keep, args.out, args.smoke)


if __name__ == "__main__":
    raise SystemExit(main())
