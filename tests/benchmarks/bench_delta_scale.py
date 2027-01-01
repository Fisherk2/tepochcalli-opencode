"""Criterion-6 scale bench (W4/P-02): 10 000 md + 1 000 synthetic PDFs.

What it measures
----------------
* The same `bench_delta.py` protocol (phase metric M1, criterion 2)
TAKEN TO SCALE: deterministic corpus of **10 000** small md notes and
**1 000** minimal real PDFs (1 page, computed xref — not empty
dummies; the spec-rag-engine §Scale Pants allow them), in a temporary vault
under `--dir` (default: `/tmp/opencode`, btrfs/NVMe; second pass with
`--dir` on fuseblk/NTFS if the host has it accessible).
* **20 Δ runs** (same nearest-rank n=20 as M1) rewriting **10** md
per run with deterministic rotation. Stated deviation from the ramp
of `bench_delta.py` (1→50): at scale, the ramp would rewrite up to 10 000
files in run 19 — that is the criterion-2 metric, not the
criterion-6 one; here the budget loads the **walk of 11 000 entries**,
which is what the perf axis extrapolated to cold NTFS.
* **Walk-only apart:** ONE measurement of `source.scan_items` (no Δ
connector, no embed) after the initial one — it isolates the cost of walking 11k
entries on the real FS; it is the figure the review's extrapolation
tried to estimate by hand.

What it is NOT
--------------
* It does NOT run in CI nor in `just ci` (like completed `bench_delta`): it is
a one-shot measurement tool. Runtime dominated by the cold initial
indexing (~10 min on the reference host) — far more than 60 s, so
it NEVER falls into the pytest gate (it is not a `test_*`); run it by hand:

  cd obsidian-workspace/.tepochcalli
  UV_PROJECT_ENVIRONMENT=venv uv run python           ../../tests/benchmarks/bench_delta_scale.py
  # btrfs
  UV_PROJECT_ENVIRONMENT=venv uv run python           ../../tests/benchmarks/bench_delta_scale.py
  --dir /mnt/HDDFish/tepochcalli-bench-tmp               # fuseblk/NTFS

Idempotency guarantees: same as `bench_delta.py` — temporary vault
deleted at the end (unless `--keep`), the payload's
`obsidian-workspace/.tepochcalli/{db,models}` NEVER touched (verified at the end). The corpus and
its manifest
`corpus-manifest.json` are materialized by `tests/support/corpus.py` (Phase 6 T1):
a single generator for the bench, the CLI and the manifest tests.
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
import time
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "support"))

from corpus import (  # noqa: E402
    DEFAULT_MD_FILES,
    DEFAULT_PDF_FILES,
    DEFAULT_SEED,
    corpus_text,
    materialize,
)
from model_cache import link_model_cache, offline_env, resolve_model_cache  # noqa: E402

SEED = DEFAULT_SEED
N_MD_FILES = DEFAULT_MD_FILES
N_PDF_FILES = DEFAULT_PDF_FILES
N_RUNS = 20
MODIFIED_PER_RUN = 10
BUDGET_MS = 30_000
DRIVER_TIMEOUT_S = 7200

DEFAULT_DIR = Path("/tmp/opencode/tepochcalli-t1-spike")

REPO_ROOT = Path(__file__).resolve().parents[2]
PAYLOAD_DB = REPO_ROOT / "obsidian-workspace" / ".tepochcalli" / "db"
PAYLOAD_MODELS = REPO_ROOT / "obsidian-workspace" / ".tepochcalli" / "models"


def _driver(vault: Path) -> None:
    """Run in the subprocess: initial + walk-only + 20 Δ, emits JSON per line."""
    import asyncio

    from tepochcalli_flow import app as flow_app
    from tepochcalli_flow import source

    # The corpus and its manifest are materialized by `tests/support/corpus.py` (T1).
    # The Δ rewrites below invalidate the manifest ON PURPOSE, and the
    # temporary vault is deleted at the end (unless `--keep`).
    manifest = materialize(vault, md_count=N_MD_FILES, pdf_count=N_PDF_FILES, seed=SEED)
    md_paths = [vault / entry.path for entry in manifest.files if entry.kind == "md"]
    assert len(md_paths) == N_MD_FILES, len(md_paths)

    def _emit(obj: dict[str, Any]) -> None:
        print(json.dumps(obj), flush=True)

    _emit({"kind": "start", "python": platform.python_version(), "pid": os.getpid()})

    def _refresh(tag: str, modified: int) -> dict[str, Any]:
        report = flow_app.refresh_blocking()
        assert report.scanned == N_MD_FILES + N_PDF_FILES, report
        _emit(
            {
                "kind": "refresh",
                "tag": tag,
                "modified": modified,
                "elapsed_ms": report.elapsed_ms,
                "indexed": report.indexed,
            }
        )
        if tag != "initial" and report.indexed != modified:
            raise SystemExit(f"[{tag}] indexed={report.indexed} != {modified}")
        return {"elapsed_ms": report.elapsed_ms}

    initial = _refresh("initial", N_MD_FILES + N_PDF_FILES)

    # Walk-only: ONE sample of pure scan_items (no embed, no Δ) — the figure
    # the NTFS extrapolation tried to estimate by hand (W4 finding).
    # scan_items does not touch the cocoindex env: own loop with asyncio.run.
    walk_start = time.monotonic()
    items, _walked_scanned = asyncio.run(source.scan_items(vault))
    walk_ms = int((time.monotonic() - walk_start) * 1000)
    _emit({"kind": "walk-only", "walk_ms": walk_ms, "items": len(items)})

    for run in range(N_RUNS):
        for k in range(MODIFIED_PER_RUN):
            path = md_paths[(run * 97 + k * 13) % N_MD_FILES]
            path.write_text(
                corpus_text(k, random.Random(SEED + run * 1000 + k))
                + f"\n\nCorrida {run}: reescritura determinista del fichero {path.name}.\n",
                encoding="utf-8",
            )
        _refresh(f"run-{run:02d}", MODIFIED_PER_RUN)
    _emit({"kind": "done", "initial_ms": initial["elapsed_ms"]})


def _nearest_rank_p(samples_ms: list[int], p: float) -> int:
    ordered = sorted(samples_ms)
    return ordered[math.ceil(p * len(ordered)) - 1]


def _host_block(vault: Path) -> dict[str, Any]:
    df = subprocess.run(
        ["df", "-T", str(vault)], capture_output=True, text=True, check=True
    ).stdout.splitlines()
    cpu_model = next(
        (
            line.split(":", 1)[1].strip()
            for line in Path("/proc/cpuinfo").read_text().splitlines()
            if line.startswith("model name")
        ),
        "?",
    )
    return {
        "cpu_model": cpu_model,
        "vault_filesystem": df[1].split()[1] if len(df) > 1 else "?",
        "vault_device": df[1].split()[0] if len(df) > 1 else "?",
        "platform": platform.platform(),
    }


def _parent(base_dir: Path, keep_vault: bool) -> int:
    base_dir.mkdir(parents=True, exist_ok=True)
    vault = Path(tempfile.mkdtemp(prefix="bench-scale-", dir=base_dir))
    try:
        cache = resolve_model_cache()
        models_link = link_model_cache(vault, cache)
        host = _host_block(vault)
        env = {
            **os.environ,
            "TEPOCHCALLI_VAULT_ROOT": str(vault),
            "HF_HOME": str(models_link),
            "SENTENCE_TRANSFORMERS_HOME": str(models_link),
            **offline_env(cache),
        }
        env.pop("COCOINDEX_DB", None)
        cmd = [sys.executable, str(Path(__file__).resolve()), "--driver", str(vault)]
        proc = subprocess.run(
            cmd,
            env=env,
            capture_output=True,
            text=True,
            timeout=DRIVER_TIMEOUT_S,
            check=False,
        )
        if proc.returncode != 0:
            print(proc.stderr[-4000:], file=sys.stderr)
            raise SystemExit(f"the bench-scale driver failed (rc={proc.returncode})")

        refreshes: list[dict[str, Any]] = []
        walk_only: dict[str, Any] = {}
        for line in proc.stdout.splitlines():
            record: dict[str, Any]
            if not line.strip().startswith("{"):
                continue
            record = json.loads(line)
            if record["kind"] == "refresh":
                refreshes.append(record)
            elif record["kind"] == "walk-only":
                walk_only = record
        cycles = refreshes[1:]
        samples = [c["elapsed_ms"] for c in cycles]
        p95 = _nearest_rank_p(samples, 0.95)
        verdict = "PASS" if p95 < BUDGET_MS else "FAIL"

        payload_created = [str(p) for p in (PAYLOAD_DB, PAYLOAD_MODELS) if p.exists()]
        if payload_created:
            raise SystemExit(f"the payload was contaminated: {payload_created}")

        result = {
            "metric": (
                f"criterion 6 (scale): Δ p95 (nearest-rank, n={N_RUNS}) "
                f"with {N_MD_FILES} md + {N_PDF_FILES} pdf vs {BUDGET_MS} ms"
            ),
            "verdict": verdict,
            "budget_ms": BUDGET_MS,
            "percentile_definition": "nearest-rank: sorted[ceil(0.95*n)-1] (as in M1)",
            "stats_ms": {
                "min": min(samples),
                "median": sorted(samples)[len(samples) // 2],
                "mean": sum(samples) // len(samples),
                "max": max(samples),
            },
            "samples_ms": samples,
            "samples_detail": [
                {"run": c["tag"], "modified": c["modified"], "elapsed_ms": c["elapsed_ms"]}
                for c in cycles
            ],
            "initial_ms": refreshes[0]["elapsed_ms"],
            "walk_only_ms": walk_only.get("walk_ms"),
            "walk_only_items": walk_only.get("items"),
            "host": host,
            "seed": SEED,
            "n_md_files": N_MD_FILES,
            "n_pdf_files": N_PDF_FILES,
            "n_runs": N_RUNS,
            "modified_per_run": MODIFIED_PER_RUN,
            "deviations_from_m1_protocol": [
                "no ramp: 10 files per run with deterministic rotation",
                "small md corpus (~0.5-1.2 KB) and minimal real 1-page PDF",
                "no swap sampler (one-shot local perf-axis measurement, not a gate)",
                "PDF generated in-process, no new dependencies (not an empty dummy)",
            ],
            "bench_started_utc": datetime.now(UTC).isoformat(),
        }
        out = base_dir / (
            f"bench-scale-{datetime.now(UTC).strftime('%Y%m%dT%H%M%SZ')}-"
            f"{host['vault_filesystem']}.json"
        )
        out.write_text(json.dumps(result, indent=2), encoding="utf-8")
        print(f"=== bench-scale ({host['vault_filesystem']}) — {verdict} ===")
        print(f"p95 (nearest-rank, n={N_RUNS}): {p95} ms vs {BUDGET_MS} ms")
        print(f"min/median/mean/max: {result['stats_ms']} ms")
        print(f"walk-only (scan_items, 11k entries): {walk_only.get('walk_ms')} ms")
        print(f"initial cold: {refreshes[0]['elapsed_ms']} ms")
        print(f"JSON report: {out}")
        return 0 if verdict == "PASS" else 1
    finally:
        if keep_vault:
            print(f"temporary vault kept at: {vault}")
        else:
            shutil.rmtree(vault, ignore_errors=True)


def main() -> int:
    """CLI: `--driver` runs the passes in the subprocess; default orchestrates and reports."""
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--driver", type=Path, help=argparse.SUPPRESS)
    parser.add_argument(
        "--dir", type=Path, default=DEFAULT_DIR, help="base dir of the temporary vault"
    )
    parser.add_argument("--keep", action="store_true", help="keep the temporary vault")
    args = parser.parse_args()
    if args.driver is not None:
        _driver(args.driver)
        return 0
    return _parent(args.dir, args.keep)


if __name__ == "__main__":
    raise SystemExit(main())
