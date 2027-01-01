"""GPU VRAM smoke (beta.26 T10, Phase 6.14 W7) — real card, real models, stdio MCP.

What it measures (single foreground run, `just bench-vram`):

1. Baseline GPU used before anything is spawned.
2. Field snapshots as-is (read-only symlink): `vram.required_mib` per model and
   one real `index_refresh` against MPNet. Since ADR-036 O2 only the preferred
   loaded format's weights count (duplicate onnx/openvino/tf copies never
   count) plus 192+512 MiB reserves; the T10 numbers in the diagnosis predate
   that retune.
3. Minimal `save()`-format copies (root files <100 MiB or `model.safetensors`,
   plus `1_Pooling/` — the shape `model_store._fetch_and_save` publishes):
   MPNet cold child index, parent read-model residency, warm search latency.
4. Direct flow child while the parent holds the read model (D-4 preflight proof).
5. Hot-session TOML swap MPNet -> granite in the SAME MCP parent (ADR-034 rebuild),
   sidecar/`rag_status` before-after, parent CUDA floor after release.
6. Does-not-fit at the MCP wire: sparse pad file in the tmp granite copy pushes
   `required_mib` over the card; index must stay intact (rows + search).
7. Log scan: every `Discarded … embed_failed` line with its closed `cause=`
   token (or zero), `E_INSUFFICIENT_VRAM`/`fresh_refresh_*` events, batch-retry
   evidence lines.
8. FP16 real-seam smoke (T13 review): a FRESH tmp vault with the granite
   minimal snapshot and `precision = "fp16"` — the flow CLI `refresh` child
   on the real CocoIndex op, then an MCP `search` (read-path FP16 op) on the
   same vault. Proves the inherited-protocol seam unit fakes cannot.

Safety: field models dir is READ-ONLY input (fingerprint before/after proves it);
all writes land in the tmp vault under /tmp/opencode; `HF_HUB_OFFLINE=1` in every
child env; only processes this driver spawns are ever terminated (MCP session
exit); `opencode serve --service` is never touched. Marked `slow`: pytest never
runs this file in the correctness suite.

Reproduction: `just bench-vram` (recipe uses the `cu126` extra — CC 6.1 < 7.5,
ADR-027 — so the repo venv temporarily carries CUDA torch; the next `--extra cpu`
recipe flips it back). Machine-specific by design: field snapshots at
`--field-models` (default: the beta.25 field vault) + a 2048 MiB-class card.
"""

from __future__ import annotations

import argparse
import asyncio
import hashlib
import importlib.metadata
import json
import os
import re
import shutil
import subprocess
import sys
import threading
import time
from pathlib import Path
from typing import Any

import pytest

pytestmark = pytest.mark.slow
"""Latency/GPU measurement: never in the correctness suite (see docstring)."""

REPO_ROOT = Path(__file__).resolve().parents[2]
GOLDEN = REPO_ROOT / "tests" / "fixtures" / "golden_vault" / "00-resources"
DEFAULT_FIELD_MODELS = Path(
    "/mnt/HDDFish/Documents/Programacion/PROYECTOS/test/.tepochcalli/models"
)
MPNET = (
    "sentence-transformers/paraphrase-multilingual-mpnet-base-v2",
    "4328cf26390c98c5e3c738b4460a05b95f4911f5",
)
GRANITE = (
    "ibm-granite/granite-embedding-311m-multilingual-r2",
    "44399559930365213510b1ee2eb15ded83374f0e",
)
QUERY = "observaciones de la misión Ícaro durante el sobrevuelo del asteroide Vellocino"
PAD_MIB = 3200
RESERVES_MIB = (
    192 + 512
)  # vram.CONTEXT_RESERVE_MIB + ACTIVATION_HEADROOM_MIB (pinned in flow/vram.py; ADR-036 O2)


def _slug(model: str) -> str:
    return model.replace("/", "__")


def _snap_dir(models: Path, model_rev: tuple[str, str]) -> Path:
    return models / f"{_slug(model_rev[0])}@{model_rev[1]}"


def _run_text(argv: list[str], env: dict[str, str] | None = None, timeout: int = 60) -> str:
    proc = subprocess.run(
        argv, env=env, capture_output=True, text=True, timeout=timeout, check=False
    )
    return proc.stdout


def gpu_used_mib() -> int:
    """Total GPU memory used (MiB) via a read-only `nvidia-smi` query."""
    out = _run_text(["nvidia-smi", "--query-gpu=memory.used", "--format=csv,noheader,nounits"])
    return int(out.strip().splitlines()[0])


def gpu_procs() -> list[dict[str, Any]]:
    """Per-process GPU memory (pid, used MiB) via a read-only query."""
    out = _run_text(
        ["nvidia-smi", "--query-compute-apps=pid,used_memory", "--format=csv,noheader,nounits"]
    )
    rows: list[dict[str, Any]] = []
    for line in out.splitlines():
        parts = [p.strip() for p in line.split(",")]
        if len(parts) == 2 and parts[0].isdigit():
            rows.append({"pid": int(parts[0]), "used_mib": int(parts[1])})
    return rows


class Sampler(threading.Thread):
    """Polls total GPU used every 0.5 s; peak over any measured window."""

    def __init__(self) -> None:
        """Start with an empty sample list and a clear halt event."""
        super().__init__(daemon=True)
        self._halt = threading.Event()
        self.samples: list[tuple[float, int]] = []

    def run(self) -> None:
        """Poll in the sampler thread until halted."""
        while not self._halt.is_set():
            try:
                self.samples.append((time.monotonic(), gpu_used_mib()))
            except Exception:  # noqa: BLE001 — sampling must never kill the driver
                pass
            self._halt.wait(0.5)

    def stop(self) -> None:
        """Signal the sampler thread to finish."""
        self._halt.set()

    def peak(self, t0: float, t1: float) -> int | None:
        """Peak sampled MiB inside the monotonic window `[t0, t1]`."""
        vals = [v for (t, v) in self.samples if t0 <= t <= t1]
        return max(vals) if vals else None


def fingerprint(root: Path) -> str:
    """Hash of (relative path, size, mtime_ns) per file — detects any write."""
    h = hashlib.sha256()
    for p in sorted(root.rglob("*")):
        if p.is_file():
            st = p.stat()
            h.update(f"{p.relative_to(root)}:{st.st_size}:{st.st_mtime_ns}\n".encode())
    return h.hexdigest()[:16]


def required_mib_of(path: Path) -> int:
    """Delegate to the pinned estimator (`flow/vram.required_mib`), never re-derived."""
    from tepochcalli_flow.vram import required_mib

    return required_mib(path)


def snapshot_report(path: Path) -> dict[str, Any]:
    """Disk sum + estimator numbers + heaviest files of a snapshot dir (read-only)."""
    files = sorted(
        ((p.stat().st_size, str(p.relative_to(path))) for p in path.rglob("*") if p.is_file()),
        reverse=True,
    )
    total = sum(s for s, _ in files)
    req = required_mib_of(path)
    return {
        "path": str(path),
        "n_files": len(files),
        "sum_mib": (total + 1023) // (1024 * 1024),
        "weights_mib": req - RESERVES_MIB,
        "required_mib": req,
        "top_files": [{"name": n, "mib": (s + 1023) // (1024 * 1024)} for s, n in files[:6]],
    }


def minimal_copy(src: Path, dst: Path) -> dict[str, Any]:
    """Copy the `save()`-format subset (see docstring): loadable, no alt formats."""
    skip = {
        "pytorch_model.bin",
        "tf_model.h5",
        "openvino_model.bin",
        "openvino_model.xml",
        "model.sig",
    }
    copied: list[str] = []
    dst.mkdir(parents=True, exist_ok=True)
    limit = 100 * 1024 * 1024
    for entry in src.iterdir():
        if (
            entry.is_file()
            and entry.name not in skip
            and (entry.name == "model.safetensors" or entry.stat().st_size < limit)
        ):
            shutil.copy2(entry, dst / entry.name)
            copied.append(entry.name)
    if (src / "1_Pooling").is_dir():
        shutil.copytree(src / "1_Pooling", dst / "1_Pooling", dirs_exist_ok=True)
    return {"copied": sorted(copied), "dst": str(dst), "required_mib": required_mib_of(dst)}


def write_toml(vault: Path, model_rev: tuple[str, str], precision: str | None = None) -> None:
    """Write the tmp vault TOML for one local model (same shape as the field file)."""
    path = vault / ".tepochcalli" / "tepochcalli.toml"
    path.parent.mkdir(parents=True, exist_ok=True)
    precision_line = f'precision = "{precision}"\n' if precision else ""
    path.write_text(
        "[embedding]\n"
        'provider = "local"\n'
        f'model = "{model_rev[0]}"\n'
        f'revision = "{model_rev[1]}"\n'
        'device = "cuda"\n'
        f"{precision_line}\n"
        "[chunking]\n"
        "max_chunk_size = 1536\n"
        "overlap = 192\n",
        encoding="utf-8",
    )


def sidecar_info(vault: Path) -> dict[str, Any]:
    """`db/index-meta.json` presence + sha256 prefix + model field (or absent)."""
    path = vault / ".tepochcalli" / "db" / "index-meta.json"
    if not path.is_file():
        return {"exists": False, "sha256_16": None, "model": None}
    raw = path.read_bytes()
    try:
        model = json.loads(raw).get("model")
    except Exception:  # noqa: BLE001 — recorded as unparseable, not invented
        model = "<unparseable>"
    return {"exists": True, "sha256_16": hashlib.sha256(raw).hexdigest()[:16], "model": model}


def mcp_pid(driver_pid: int) -> int | None:
    """PID of OUR spawned `tepochcalli_mcp` child (ppid == driver), or None."""
    for proc in Path("/proc").iterdir():
        if not proc.name.isdigit():
            continue
        try:
            stat = (proc / "stat").read_text()
            ppid = int(stat[stat.rfind(")") + 2 :].split()[1])
            if ppid != driver_pid:
                continue
            cmdline = (proc / "cmdline").read_bytes().replace(b"\0", b" ").decode(errors="replace")
            if "tepochcalli_mcp" in cmdline:
                return int(proc.name)
        except (OSError, ValueError, IndexError):
            continue
    return None


def proc_mib(pid: int | None) -> int | None:
    """GPU MiB of one pid right now, or None when it holds no compute app."""
    if pid is None:
        return None
    for row in gpu_procs():
        if row["pid"] == pid:
            return int(row["used_mib"])
    return None


async def call(session: object, tool: str, args: dict[str, Any]) -> dict[str, Any]:
    """One MCP tool call: client wall ms + parsed JSON payload + is_error flag."""
    t0 = time.monotonic()
    result = await session.call_tool(tool, args)
    wall = round((time.monotonic() - t0) * 1000)
    payload = json.loads(result.content[0].text)
    return {"wall_ms": wall, "is_error": bool(result.is_error), "payload": payload}


def err_code(payload: dict[str, Any]) -> str | None:
    """Wire error code of a payload (`error.code`), or None on success."""
    err = payload.get("error")
    return err.get("code") if isinstance(err, dict) else None


def search_summary(rec: dict[str, Any]) -> dict[str, Any]:
    """Compact search record: wall/took ms, result count, top path, error code."""
    p = rec["payload"]
    results = p.get("results") or []
    return {
        "wall_ms": rec["wall_ms"],
        "took_ms": p.get("took_ms"),
        "n_results": len(results),
        "top_path": results[0].get("source_path") if results else None,
        "error_code": err_code(p),
    }


async def run(args: argparse.Namespace) -> dict[str, Any]:
    """Run steps 1-7 in one MCP session; write the JSON report and return it."""
    from mcp import ClientSession, StdioServerParameters
    from mcp.client.stdio import stdio_client

    vault: Path = args.vault
    field_models: Path = args.field_models
    if vault.exists():
        shutil.rmtree(vault)
    (vault / "00-resources").mkdir(parents=True)
    for f in GOLDEN.iterdir():
        if f.is_file():
            shutil.copy2(f, vault / "00-resources" / f.name)
    (vault / ".tepochcalli").mkdir(parents=True, exist_ok=True)

    result: dict[str, Any] = {"steps": {}, "snapshots": {}, "env": {}}
    result["env"] = {
        "nvidia_smi_header": _run_text(["nvidia-smi"]).splitlines()[1].strip(),
        "gpu_query": _run_text(
            ["nvidia-smi", "--query-gpu=name,memory.total,compute_cap", "--format=csv,noheader"]
        ).strip(),
        "torch": importlib.metadata.version("torch"),
        "python": sys.executable,
        "field_models": str(field_models),
    }
    fp_before = fingerprint(field_models)
    baseline = gpu_used_mib()
    result["steps"]["1_baseline"] = {"gpu_used_mib": baseline, "compute_apps": gpu_procs()}
    sampler = Sampler()
    sampler.start()
    result["snapshots"]["field_mpnet"] = snapshot_report(_snap_dir(field_models, MPNET))
    result["snapshots"]["field_granite"] = snapshot_report(_snap_dir(field_models, GRANITE))

    env = {
        **os.environ,
        "TEPOCHCALLI_VAULT_ROOT": str(vault),
        "HF_HUB_OFFLINE": "1",
        "TRANSFORMERS_OFFLINE": "1",
    }
    for var in ("COCOINDEX_DB", "MODEL_DIR", "INDEXER_DIR"):
        env.pop(var, None)
    errlog_path = Path("/tmp/opencode/beta26-mcp-stderr.log")
    errlog = errlog_path.open("w", encoding="utf-8")

    def window(t0: float, t1: float) -> int | None:
        return sampler.peak(t0, t1)

    try:
        write_toml(vault, MPNET)
        (vault / ".tepochcalli" / "models").symlink_to(field_models)
        params = StdioServerParameters(
            command=sys.executable, args=["-P", "-m", "tepochcalli_mcp"], env=env
        )
        async with stdio_client(params, errlog=errlog) as (read, write):
            async with ClientSession(read, write, read_timeout_seconds=1800) as session:
                await session.initialize()
                await asyncio.sleep(1)
                pid = mcp_pid(os.getpid())
                result["mcp_pid"] = pid

                # Step 2A: field snapshot as-is (symlink, read-only).
                t0 = time.monotonic()
                rec = await call(session, "index_refresh", {})
                result["steps"]["2a_field_mpnet"] = {
                    "wall_ms": rec["wall_ms"],
                    "is_error": rec["is_error"],
                    "payload": rec["payload"],
                    "peak_mib": window(t0, time.monotonic()),
                }

                # Step 2B: minimal copies in a real tmp models dir.
                models_link = vault / ".tepochcalli" / "models"
                models_link.unlink()
                models_real = vault / ".tepochcalli" / "models"
                result["snapshots"]["minimal_mpnet"] = minimal_copy(
                    _snap_dir(field_models, MPNET), _snap_dir(models_real, MPNET)
                )
                result["snapshots"]["minimal_granite"] = minimal_copy(
                    _snap_dir(field_models, GRANITE), _snap_dir(models_real, GRANITE)
                )
                t0 = time.monotonic()
                rec = await call(session, "index_refresh", {})
                result["steps"]["2b_mpnet_cold_index"] = {
                    "wall_ms": rec["wall_ms"],
                    "is_error": rec["is_error"],
                    "payload": rec["payload"],
                    "peak_mib": window(t0, time.monotonic()),
                }
                t0 = time.monotonic()
                cold = await call(session, "search", {"query": QUERY, "top_k": 3})
                await asyncio.sleep(0.5)
                result["steps"]["2b_search_cold"] = {
                    **search_summary(cold),
                    "peak_mib": window(t0, time.monotonic()),
                    "parent_proc_mib": proc_mib(pid),
                    "gpu_total_mib": gpu_used_mib(),
                    "parent_above_baseline_mib": (gpu_used_mib() - baseline),
                }
                warm = await call(session, "search", {"query": QUERY, "top_k": 3})
                result["steps"]["2b_search_warm"] = search_summary(warm)

                # Step 3: direct flow child while the parent holds the read model.
                t0 = time.monotonic()
                child = subprocess.run(
                    [sys.executable, "-m", "tepochcalli_flow", "refresh"],
                    env=env,
                    capture_output=True,
                    text=True,
                    timeout=900,
                    check=False,
                )
                result["steps"]["3_direct_child_parent_resident"] = {
                    "wall_ms": round((time.monotonic() - t0) * 1000),
                    "rc": child.returncode,
                    "stdout_tail": child.stdout[-500:],
                    "stderr_tail": child.stderr[-1500:],
                    "peak_mib": window(t0, time.monotonic()),
                    "parent_proc_mib": proc_mib(pid),
                }

                # Step 4: hot-session swap to granite, same parent.
                before_status = await call(session, "rag_status", {})
                write_toml(vault, GRANITE)
                sidecar_before = sidecar_info(vault)
                t0 = time.monotonic()
                rec = await call(session, "index_refresh", {})
                swap_wall_end = time.monotonic()
                await asyncio.sleep(1)
                after_status = await call(session, "rag_status", {})
                result["steps"]["4_hot_swap"] = {
                    "wall_ms": rec["wall_ms"],
                    "is_error": rec["is_error"],
                    "payload": rec["payload"],
                    "peak_mib": window(t0, swap_wall_end),
                    "sidecar_before": sidecar_before,
                    "sidecar_after": sidecar_info(vault),
                    "rag_before": before_status["payload"],
                    "rag_after": after_status["payload"],
                    "parent_floor_proc_mib": proc_mib(pid),
                    "gpu_total_after_refresh_mib": gpu_used_mib(),
                }
                cold_g = await call(session, "search", {"query": QUERY, "top_k": 3})
                warm_g = await call(session, "search", {"query": QUERY, "top_k": 3})
                result["steps"]["4_search"] = {
                    "cold": search_summary(cold_g),
                    "warm": search_summary(warm_g),
                }

                # Step 3b (adaptation, recorded): if step 2 never built an index
                # the step-3 premise (parent read model resident) was false;
                # repeat the direct-child probe NOW with granite resident.
                t0 = time.monotonic()
                child_b = subprocess.run(
                    [sys.executable, "-m", "tepochcalli_flow", "refresh"],
                    env=env,
                    capture_output=True,
                    text=True,
                    timeout=900,
                    check=False,
                )
                result["steps"]["3b_direct_child_granite_resident"] = {
                    "wall_ms": round((time.monotonic() - t0) * 1000),
                    "rc": child_b.returncode,
                    "stdout_tail": child_b.stdout[-500:],
                    "stderr_tail": child_b.stderr[-1500:],
                    "peak_mib": window(t0, time.monotonic()),
                    "parent_proc_mib": proc_mib(pid),
                }

                # Step 4b (adaptation, recorded): swap BACK to MPNet — the
                # mismatch->rebuild path preflight must refuse typed and keep
                # the granite index intact (ADR-034 before the wipe).
                rows_4b = (await call(session, "rag_status", {}))["payload"]
                write_toml(vault, MPNET)
                t0 = time.monotonic()
                rec = await call(session, "index_refresh", {})
                result["steps"]["4b_swap_back_mpnet_refusal"] = {
                    "wall_ms": rec["wall_ms"],
                    "is_error": rec["is_error"],
                    "payload": rec["payload"],
                    "peak_mib": window(t0, time.monotonic()),
                    "rag_before": rows_4b,
                    "rag_during_mpnet": (await call(session, "rag_status", {}))["payload"],
                    "sidecar": sidecar_info(vault),
                }
                write_toml(vault, GRANITE)
                back = await call(session, "search", {"query": QUERY, "top_k": 3})
                result["steps"]["4b_search_granite_after"] = {
                    **search_summary(back),
                    "rag_after_restore": (await call(session, "rag_status", {}))["payload"],
                }

                # Step 5: padded snapshot -> wire refusal, index intact.
                sidecar5_before = sidecar_info(vault)
                rows_before = (await call(session, "rag_status", {}))["payload"]
                granite_dir = _snap_dir(models_real, GRANITE)
                # ADR-036: only the preferred loaded format counts, so the
                # pad must grow THAT file (a root `_bench_pad.bin` is ignored
                # by the estimator since the retune); restored right after.
                pad = granite_dir / "model.safetensors"
                pad_is_preferred = pad.is_file()
                if not pad_is_preferred:
                    pad = granite_dir / "_bench_pad.bin"
                pad_original_size = pad.stat().st_size if pad_is_preferred else 0
                with pad.open("ab") as fh:
                    fh.truncate(pad_original_size + PAD_MIB * 1024 * 1024)
                req_padded = required_mib_of(granite_dir)
                t0 = time.monotonic()
                rec = await call(session, "index_refresh", {})
                result["steps"]["5_padded_refusal"] = {
                    "wall_ms": rec["wall_ms"],
                    "is_error": rec["is_error"],
                    "payload": rec["payload"],
                    "peak_mib": window(t0, time.monotonic()),
                    "required_mib_padded": req_padded,
                    "sidecar_before": sidecar5_before,
                    "sidecar_after": sidecar_info(vault),
                    "rag_before": rows_before,
                }
                if pad_is_preferred:
                    with pad.open("r+b") as fh:
                        fh.truncate(pad_original_size)
                else:
                    pad.unlink()
                after5 = await call(session, "search", {"query": QUERY, "top_k": 3})
                result["steps"]["5_search_after_refusal"] = search_summary(after5)
                result["steps"]["5_rag_after"] = (await call(session, "rag_status", {}))["payload"]
    finally:
        sampler.stop()
        sampler.join(timeout=5)
        errlog.close()

    # Steps 6-7: log scan (vault persistent log + MCP stderr capture).
    log_text = ""
    vault_log = vault / ".tepochcalli" / "logs" / "tepochcalli-rag.log"
    if vault_log.is_file():
        log_text += vault_log.read_text(encoding="utf-8", errors="replace")
    if errlog_path.is_file():
        log_text += "\n" + errlog_path.read_text(encoding="utf-8", errors="replace")
    discarded = [ln for ln in log_text.splitlines() if "Discarded" in ln and "embed_failed" in ln]
    tokens: dict[str, int] = {}
    for ln in discarded:
        m = re.search(r"cause=([a-z_]+)", ln)
        key = m.group(1) if m else "<none>"
        tokens[key] = tokens.get(key, 0) + 1
    events = {
        name: [ln.strip()[-300:] for ln in log_text.splitlines() if name in ln]
        for name in (
            "E_INSUFFICIENT_VRAM",
            "fresh_refresh_failed",
            "refresh_child_failed",
            "fresh_refresh_done",
            "postcheck_passed",
            "postcheck_failed",
            "mismatch_detected",
        )
    }
    batch_lines = [
        ln.strip()[-300:]
        for ln in log_text.splitlines()
        if "RetryWithSmallerBatch" in ln or "retry" in ln.lower() and "batch" in ln.lower()
    ]
    result["steps"]["6_log_scan"] = {
        "discarded_embed_failed_lines": discarded,
        "discarded_cause_tokens": tokens,
        "events": {k: v for k, v in events.items() if v},
        "vram_preflight_lines": [
            ln.strip()[-300:] for ln in log_text.splitlines() if "VRAM preflight" in ln
        ],
    }
    result["steps"]["7_batch"] = {"batch_retry_lines": batch_lines}

    # Step 8 (T13): real FP16 seam smoke on a FRESH tmp vault. Runs after the
    # main MCP session closed so no read model is resident (single-model
    # residency): flow CLI refresh child (write FP16 op), then MCP search
    # (read-path FP16 op) on the same vault2.
    vault2 = Path("/tmp/opencode/beta26-fp16-vault")
    if vault2.exists():
        shutil.rmtree(vault2)
    (vault2 / "00-resources").mkdir(parents=True)
    for f in GOLDEN.iterdir():
        if f.is_file():
            shutil.copy2(f, vault2 / "00-resources" / f.name)
    models2 = vault2 / ".tepochcalli" / "models"
    minimal_copy(_snap_dir(field_models, GRANITE), _snap_dir(models2, GRANITE))
    write_toml(vault2, GRANITE, precision="fp16")
    env2 = {**env, "TEPOCHCALLI_VAULT_ROOT": str(vault2)}
    sampler2 = Sampler()
    sampler2.start()
    try:
        t0 = time.monotonic()
        child8 = subprocess.run(
            [sys.executable, "-m", "tepochcalli_flow", "refresh"],
            env=env2,
            cwd=str(vault2),
            capture_output=True,
            text=True,
            timeout=900,
            check=False,
        )
        wall8 = round((time.monotonic() - t0) * 1000)
        peak8 = sampler2.peak(t0, time.monotonic())
        counters8: dict[str, Any] = {}
        if child8.returncode == 0 and child8.stdout.strip():
            counters8 = json.loads(child8.stdout.strip().splitlines()[-1])
        params2 = StdioServerParameters(
            command=sys.executable, args=["-P", "-m", "tepochcalli_mcp"], env=env2
        )
        errlog2_path = Path("/tmp/opencode/beta26-fp16-stderr.log")
        with errlog2_path.open("w", encoding="utf-8") as errlog2:
            async with stdio_client(params2, errlog=errlog2) as (read2, write2):
                async with ClientSession(read2, write2, read_timeout_seconds=900) as session2:
                    await session2.initialize()
                    await asyncio.sleep(1)
                    search8 = await call(session2, "search", {"query": QUERY, "top_k": 3})
        step8_search = {**search_summary(search8), "is_error": search8["is_error"]}
        result["steps"]["8_fp16_real_smoke"] = {
            "rc": child8.returncode,
            "wall_ms": wall8,
            "peak_mib": peak8,
            "counters": counters8,
            "stdout_tail": child8.stdout[-500:],
            "stderr_tail": child8.stderr[-1500:],
            "search": step8_search,
            "pass": bool(
                child8.returncode == 0
                and int(counters8.get("indexed", 0)) > 0
                and not search8["is_error"]
                and step8_search["n_results"] > 0
            ),
        }
    except Exception as exc:  # noqa: BLE001 — recorded verbatim, never swallowed
        result["steps"]["8_fp16_real_smoke"] = {"error": repr(exc), "pass": False}
    finally:
        sampler2.stop()
        sampler2.join(timeout=5)
        shutil.rmtree(vault2, ignore_errors=True)
    print(
        "step8_fp16=" + json.dumps(result["steps"]["8_fp16_real_smoke"], ensure_ascii=False)[:600]
    )

    # Cleanup verification: GPU settle, field fingerprint, tmp vault removal.
    settle_deadline = time.monotonic() + 30
    settled = gpu_used_mib()
    while time.monotonic() < settle_deadline and settled > baseline + 50:
        time.sleep(1)
        settled = gpu_used_mib()
    fp_after = fingerprint(field_models)
    result["cleanup"] = {
        "gpu_used_mib_after": settled,
        "baseline_mib": baseline,
        "field_fingerprint_before": fp_before,
        "field_fingerprint_after": fp_after,
        "field_unchanged": fp_before == fp_after,
        "vault": str(vault),
        "kept": bool(args.keep),
    }
    if not args.keep:
        shutil.rmtree(vault, ignore_errors=True)
    out: Path = args.out
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(result, indent=2, ensure_ascii=False), encoding="utf-8")
    print(f"baseline={baseline}MiB settled={settled}MiB field_unchanged={fp_before == fp_after}")
    print(
        f"discarded_embed_failed={len(discarded)} tokens={tokens}"
        f" batch_retry_lines={len(batch_lines)}"
    )
    print(f"RESULT_JSON={json.dumps(result, ensure_ascii=False)}")
    return result


def main() -> int:
    """CLI entry: validate field/tmp paths, run the measurement, return rc."""
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--keep", action="store_true", help="keep the temporary vault")
    parser.add_argument("--vault", type=Path, default=Path("/tmp/opencode/beta26-vault"))
    parser.add_argument("--field-models", type=Path, default=DEFAULT_FIELD_MODELS)
    parser.add_argument("--out", type=Path, default=Path("/tmp/opencode/bench-vram-output.json"))
    args = parser.parse_args()
    if not args.field_models.is_dir():
        print(f"field models dir missing: {args.field_models}", file=sys.stderr)
        return 2
    if "/tmp/opencode" not in str(args.vault):
        print("vault must live under /tmp/opencode/", file=sys.stderr)
        return 2
    asyncio.run(run(args))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
