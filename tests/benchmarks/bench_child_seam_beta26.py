"""Criterion-2 child-seam bench (beta.26 review): one-file Δ through the real local-write child.

What it measures
----------------
Criterion 2 ("new files indexed in <30 s when OpenCode invokes the MCP function")
measured where the MCP `index_refresh` local path actually runs today (ADR-035):
`server._refresh_once` releases the read model and calls the child seam
`tepochcalli_mcp.refresh_child._run_normal_refresh_subprocess(vault_root,
directories=None, latency_gate=False)`, which spawns
`[sys.executable, "-P", "-m", "tepochcalli_flow", "refresh", "--no-latency-gate"]`
with `cwd=vault_root` and `{**os.environ, TEPOCHCALLI_VAULT_ROOT: vault_root}`.
The length-1 delta below therefore includes spawn + import + model load + Δ,
unlike `bench_delta.py` (in-process `refresh_blocking`, warm).

How
---
1. Minimal `save()`-format snapshot copy from the FIELD models dir (READ-ONLY
   source) into `<vault>/.tepochcalli/models/<slug>@<rev>/`; TOML with
   `provider = "local"`, the model/revision and the device (auto: `cuda` when
   `nvidia-smi` succeeds, else `cpu`).
2. 10 seed `.md` (~1 KiB, deterministic varied text) under `00-resources/`;
   initial index runs the seam once (NOT counted; `locked=False`, `indexed==10`).
3. `--rounds` rounds (default 20): each adds ONE ~400-char `note-<r>.md`, times
   `wall_ms` in the parent (user-visible: spawn + import + load + Δ) and reads
   the child report's `elapsed_ms` (TRD criterion metric), `indexed`, `locked`,
   `scanned`. A round with `indexed < 1` or `locked != False` is loud and fails
   the exit code at the end.
4. Locked floor: the parent holds `.tepochcalli/db/refresh.lock` (`LOCK_EX` via
   `fcntl.flock`) and calls the seam 5 times (all `locked=True`): the
   spawn+import floor with no work done.
5. Nearest-rank p95 (`sorted[ceil(0.95*n)-1]`, same as `bench_delta.py`) plus
   min/median/max for BOTH `wall_ms` and child `elapsed_ms`, then one final JSON
   line: `bench`, `model`, `device`, `rounds`, `wall_ms`, `elapsed_ms`,
   `floor_locked_ms`, `initial_build`.

Safety
------
Field models dir is a READ-ONLY source (minimal copy reads only); everything
written lives under `/tmp/opencode` and the vault path is validated with
`resolve().is_relative_to("/tmp/opencode")` (and `!= /tmp/opencode`) BEFORE any
delete/create and again before cleanup; `HF_HUB_OFFLINE=1` and
`TRANSFORMERS_OFFLINE=1` are set; `COCOINDEX_DB`/`INDEXER_DIR`/`MODEL_DIR` are
popped from the env (so the child uses the vault defaults); only children this
script spawns are waited on. Marked `slow`: never in the correctness suite.

Reproduction: `just bench-child-seam` (root; mirrors `bench-vram`, `cu126`
extra, ADR-027). Machine-specific by design: needs the field snapshots at
`--field-models` (default: the beta.25 field vault).
"""

from __future__ import annotations

import argparse
import json
import math
import os
import random
import shutil
import subprocess
import sys
import time
from collections.abc import Callable
from pathlib import Path
from typing import Any

import pytest

pytestmark = pytest.mark.slow
"""Latency/GPU measurement: never in the correctness suite (see docstring)."""

REPO_ROOT = Path(__file__).resolve().parents[2]
TEPOCH_DIR = REPO_ROOT / "obsidian-workspace" / ".tepochcalli"
MCP_DIR = TEPOCH_DIR / "mcp"
FLOW_DIR = TEPOCH_DIR / "flow"
DEFAULT_FIELD_MODELS = Path(
    "/mnt/HDDFish/Documents/Programacion/PROYECTOS/test/.tepochcalli/models"
)
TMP_OPENCODE = Path("/tmp/opencode")
DEFAULT_VAULT = TMP_OPENCODE / "beta26-child-seam-vault"
GRANITE = (
    "ibm-granite/granite-embedding-311m-multilingual-r2",
    "44399559930365213510b1ee2eb15ded83374f0e",
)
MPNET = (
    "sentence-transformers/paraphrase-multilingual-mpnet-base-v2",
    "4328cf26390c98c5e3c738b4460a05b95f4911f5",
)
MODELS = {"granite": GRANITE, "mpnet": MPNET}
SEED = 20261223
SEED_FILES = 10
LOCKED_FLOOR_ROUNDS = 5
VAULT_ROOT_ENV = "TEPOCHCALLI_VAULT_ROOT"
HEAVY_MODULES = (
    "cocoindex",
    "lancedb",
    "torch",
    "transformers",
    "sentence_transformers",
    "litellm",
)
WORDS = (
    "notas citas offsets índice lancedb cocoindex chunking vacío daemon "
    "puerto stdio mcp busqueda semantica embeddings modelo local cpu cache "
    "vault obsidian recursos revisión salida agente flujo delta refresh "
    "incremental fences heading párrafo documento texto fuente confianza "
    "prompt inyección seguridad bash script workflow phase checkpoint "
    "medida percentil latencia presupuesto gateway parser marcado listas "
    "tablas unicode nfd normalización identidad fila índice ann fts "
).split()


def _slug(model: str) -> str:
    """Safe directory name for a model id (same formula as `config.model_slug`)."""
    return model.replace("/", "__")


def _snap_dir(models: Path, model_rev: tuple[str, str]) -> Path:
    """Stable snapshot directory `<models>/<slug>@<sha>/`."""
    return models / f"{_slug(model_rev[0])}@{model_rev[1]}"


def _contained(vault: Path) -> bool:
    """Return True iff the resolved vault is strictly inside `/tmp/opencode`."""
    base = TMP_OPENCODE.resolve()
    resolved = vault.resolve()
    return resolved.is_relative_to(base) and resolved != base


def _auto_device() -> str:
    """`cuda` when `nvidia-smi` works on this host, else `cpu`."""
    try:
        proc = subprocess.run(["nvidia-smi"], capture_output=True, timeout=30, check=False)
    except (OSError, subprocess.SubprocessError):
        return "cpu"
    return "cuda" if proc.returncode == 0 else "cpu"


def _seed_text(i: int, rng: random.Random) -> str:
    """~1 KiB deterministic varied markdown seed for file `i`."""
    lines = [f"# Seed note {i:02d}", ""]
    size = len(lines[0]) + 2
    while size < 1024:
        body = " ".join(rng.choice(WORDS) for _ in range(rng.randint(14, 22)))
        line = body[0].upper() + body[1:] + "."
        lines.append(line)
        lines.append("")
        size += len(line) + 2
    return "\n".join(lines)


def _round_note(r: int) -> str:
    """~400-char unique markdown note for round `r` (header makes it unique)."""
    rng = random.Random(SEED + r)
    lines = [f"# Delta note {r:02d}", ""]
    size = len(lines[0]) + 2
    while size < 400:
        body = " ".join(rng.choice(WORDS) for _ in range(rng.randint(8, 14)))
        line = body[0].upper() + body[1:] + "."
        lines.append(line)
        lines.append("")
        size += len(line) + 2
    return "\n".join(lines)


def _minimal_copy(src: Path, dst: Path) -> int:
    """Copy the loadable `save()`-format subset (rules of `bench_vram_beta26`)."""
    skip = {
        "pytorch_model.bin",
        "tf_model.h5",
        "openvino_model.bin",
        "openvino_model.xml",
        "model.sig",
    }
    dst.mkdir(parents=True, exist_ok=True)
    limit = 100 * 1024 * 1024
    copied = 0
    for entry in src.iterdir():
        if (
            entry.is_file()
            and entry.name not in skip
            and (entry.name == "model.safetensors" or entry.stat().st_size < limit)
        ):
            shutil.copy2(entry, dst / entry.name)
            copied += 1
    if (src / "1_Pooling").is_dir():
        shutil.copytree(src / "1_Pooling", dst / "1_Pooling", dirs_exist_ok=True)
    return copied


def _write_toml(vault: Path, model_rev: tuple[str, str], device: str) -> None:
    """Write `<vault>/.tepochcalli/tepochcalli.toml` for one local model."""
    path = vault / ".tepochcalli" / "tepochcalli.toml"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        "[embedding]\n"
        'provider = "local"\n'
        f'model = "{model_rev[0]}"\n'
        f'revision = "{model_rev[1]}"\n'
        f'device = "{device}"\n\n'
        "[chunking]\n"
        "max_chunk_size = 1536\n"
        "overlap = 192\n",
        encoding="utf-8",
    )


def _load_helper() -> Callable[..., dict[str, object]] | None:
    """Import the real child helper if it is light; else `None` (fallback)."""
    for path in (MCP_DIR, FLOW_DIR):
        if str(path) not in sys.path:
            sys.path.insert(0, str(path))
    before = set(sys.modules)
    try:
        from tepochcalli_mcp.refresh_child import (
            _run_normal_refresh_subprocess as helper,
        )
    except Exception as exc:  # noqa: BLE001 — recorded; fallback is equivalent
        print(
            f"note: helper import failed ({type(exc).__name__}); using subprocess fallback",
            file=sys.stderr,
        )
        return None
    new_modules = set(sys.modules) - before
    heavy = [
        name
        for name in HEAVY_MODULES
        if any(k == name or k.startswith(name + ".") for k in new_modules)
    ]
    if heavy:
        print(
            f"note: helper import dragged heavy modules {heavy}; using subprocess fallback",
            file=sys.stderr,
        )
        return None
    return helper


def _fallback_seam(vault: Path) -> dict[str, object]:
    """Spawn the exact flow CLI child argv/env and parse its last stdout JSON line."""
    env = {**os.environ, VAULT_ROOT_ENV: str(vault)}
    proc = subprocess.run(
        [sys.executable, "-P", "-m", "tepochcalli_flow", "refresh", "--no-latency-gate"],
        cwd=str(vault),
        env=env,
        capture_output=True,
        text=True,
        timeout=3600,
        check=False,
    )
    if proc.returncode != 0:
        raise RuntimeError(f"refresh child exited {proc.returncode}: {proc.stderr[-300:]}")
    payload = json.loads(proc.stdout.strip().splitlines()[-1])
    return {
        "scanned": int(payload["scanned"]),
        "indexed": int(payload["indexed"]),
        "skipped": int(payload["skipped"]),
        "elapsed_ms": int(payload["elapsed_ms"]),
        "locked": bool(payload.get("locked", False)),
    }


def _stats(samples: list[float] | list[int]) -> dict[str, Any]:
    """Nearest-rank p95 (`sorted[ceil(0.95*n)-1]`) plus min/median/max for n>0."""
    ordered = sorted(samples)
    n = len(ordered)
    return {
        "n": n,
        "min": ordered[0],
        "median": ordered[n // 2],
        "p95": ordered[math.ceil(0.95 * n) - 1],
        "max": ordered[-1],
    }


def _run_floor(vault: Path, seam: Callable[..., dict[str, object]]) -> dict[str, Any]:
    """Hold the refresh lock in the parent and call the seam (all `locked=True`)."""
    try:
        import fcntl

        from tepochcalli_flow.layout import LOCK_RELPATH
    except Exception as exc:  # noqa: BLE001 — platform without flock: skip, noted
        print(
            f"floor skipped: cannot lock on this platform ({type(exc).__name__})",
            file=sys.stderr,
        )
        return {"skipped": True, "reason": type(exc).__name__}
    lock_path = vault / LOCK_RELPATH
    lock_path.parent.mkdir(parents=True, exist_ok=True)
    samples: list[float] = []
    all_locked = True
    fd = lock_path.open("a+")
    try:
        fcntl.flock(fd.fileno(), fcntl.LOCK_EX)
        for i in range(1, LOCKED_FLOOR_ROUNDS + 1):
            t0 = time.monotonic_ns()
            report = seam(vault)
            wall = (time.monotonic_ns() - t0) / 1e6
            samples.append(wall)
            locked = report.get("locked") is True
            if not locked:
                all_locked = False
                print(
                    f"floor {i}: expected locked=True, got {report.get('locked')!r}",
                    file=sys.stderr,
                )
            print(f"floor {i}: wall={wall:.1f}ms locked={locked}")
    finally:
        try:
            fcntl.flock(fd.fileno(), fcntl.LOCK_UN)
        finally:
            fd.close()
    return {**_stats(samples), "all_locked": all_locked}


def run(args: argparse.Namespace, model_rev: tuple[str, str], src: Path) -> int:
    """Build the tmp vault, run initial/rounds/floor, emit lines + JSON; rc 0/1/2."""
    os.environ["HF_HUB_OFFLINE"] = "1"
    os.environ["TRANSFORMERS_OFFLINE"] = "1"
    for var in ("COCOINDEX_DB", "INDEXER_DIR", "MODEL_DIR"):
        os.environ.pop(var, None)

    vault: Path = args.vault.resolve()
    if not _contained(vault):
        print(f"vault must live strictly under {TMP_OPENCODE}: {vault}", file=sys.stderr)
        return 2
    device = _auto_device()
    helper = _load_helper()
    seam: Callable[..., dict[str, object]] = helper if helper is not None else _fallback_seam
    seam_name = "helper" if helper is not None else "subprocess fallback"
    print(f"seam={seam_name} device={device} model={args.model} vault={vault}")
    ok = True
    try:
        if vault.exists():
            shutil.rmtree(vault)
        (vault / "00-resources").mkdir(parents=True)
        dst = vault / ".tepochcalli" / "models" / (f"{_slug(model_rev[0])}@{model_rev[1]}")
        copied = _minimal_copy(src, dst)
        if copied == 0:
            print(f"field snapshot has no loadable files: {src}", file=sys.stderr)
            return 2
        _write_toml(vault, model_rev, device)
        rng = random.Random(SEED)
        resources = vault / "00-resources"
        for i in range(SEED_FILES):
            (resources / f"seed-{i:02d}.md").write_text(_seed_text(i, rng), encoding="utf-8")

        initial = seam(vault)
        initial_elapsed = int(initial.get("elapsed_ms", 0))
        initial_indexed = int(initial.get("indexed", 0))
        initial_locked = initial.get("locked")
        print(
            f"initial: elapsed_ms={initial_elapsed} indexed={initial_indexed} "
            f"locked={initial_locked!r}"
        )
        if initial_locked is not False or initial_indexed != SEED_FILES:
            print(
                "initial index failed: "
                f"locked={initial_locked!r} indexed={initial_indexed} != {SEED_FILES}",
                file=sys.stderr,
            )
            return 2

        wall_samples: list[float] = []
        elapsed_samples: list[int] = []
        for r in range(1, args.rounds + 1):
            (resources / f"note-{r:02d}.md").write_text(_round_note(r), encoding="utf-8")
            t0 = time.monotonic_ns()
            try:
                report = seam(vault)
            except Exception as exc:  # noqa: BLE001 — loud round failure, keep going
                wall = (time.monotonic_ns() - t0) / 1e6
                ok = False
                wall_samples.append(wall)
                elapsed_samples.append(0)
                print(
                    f"round {r}: wall={wall:.1f}ms SEAM FAILED "
                    f"{type(exc).__name__}: {str(exc)[:200]}",
                    file=sys.stderr,
                )
                continue
            wall = (time.monotonic_ns() - t0) / 1e6
            elapsed = int(report.get("elapsed_ms", 0))
            indexed = int(report.get("indexed", 0))
            locked = report.get("locked")
            wall_samples.append(wall)
            elapsed_samples.append(elapsed)
            print(f"round {r}: wall={wall:.1f}ms elapsed_ms={elapsed} indexed={indexed}")
            if locked is not False:
                ok = False
                print(f"round {r}: locked={locked!r} (expected False)", file=sys.stderr)
            if indexed < 1:
                ok = False
                print(
                    f"round {r}: NOT INDEXED (indexed={indexed}, note-{r:02d}.md)",
                    file=sys.stderr,
                )

        floor = _run_floor(vault, seam)
        summary: dict[str, Any] = {
            "bench": "child_seam",
            "model": args.model,
            "device": device,
            "rounds": args.rounds,
            "seam": seam_name,
            "wall_ms": _stats(wall_samples),
            "elapsed_ms": _stats(elapsed_samples),
            "floor_locked_ms": floor,
            "initial_build": {"elapsed_ms": initial_elapsed},
        }
        print(json.dumps(summary, ensure_ascii=False))
        return 0 if ok else 1
    finally:
        if args.keep:
            print(f"temporary vault kept at: {vault}")
        elif _contained(vault):
            shutil.rmtree(vault, ignore_errors=True)
        else:
            print(
                f"refusing to delete vault outside {TMP_OPENCODE}: {vault}",
                file=sys.stderr,
            )


def main() -> int:
    """CLI entry: validate field/tmp paths and snapshot, then run the bench."""
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument(
        "--field-models",
        type=Path,
        default=DEFAULT_FIELD_MODELS,
        help="field models dir (READ-ONLY snapshot source)",
    )
    parser.add_argument(
        "--vault",
        type=Path,
        default=DEFAULT_VAULT,
        help="temporary vault strictly under /tmp/opencode",
    )
    parser.add_argument("--rounds", type=int, default=20)
    parser.add_argument("--model", choices=sorted(MODELS), default="granite")
    parser.add_argument("--keep", action="store_true", help="keep the temporary vault")
    args = parser.parse_args()
    if not args.field_models.is_dir():
        print(f"field models dir missing: {args.field_models}", file=sys.stderr)
        return 2
    if not _contained(args.vault):
        print(
            f"vault must live strictly under {TMP_OPENCODE}: {args.vault}",
            file=sys.stderr,
        )
        return 2
    if args.rounds < 1:
        print("--rounds must be >= 1", file=sys.stderr)
        return 2
    model_rev = MODELS[args.model]
    src = _snap_dir(args.field_models, model_rev)
    if not src.is_dir():
        print(f"field snapshot missing: {src}", file=sys.stderr)
        return 2
    return run(args, model_rev, src)


if __name__ == "__main__":
    raise SystemExit(main())
