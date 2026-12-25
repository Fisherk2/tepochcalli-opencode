"""VRAM preflight (beta.26 T03, spec-model-lifecycle §VRAM estimate).

Before a local embedder loads on CUDA, compare the device's free memory
with a conservative estimate and refuse with a typed error carrying the
numbers — never a raw torch/accelerator traceback from inside the model
load (beta.25 field: the rebuild child died at `_get_model()` with an
opaque `AcceleratorError`, outside CocoIndex's OOM retry).

Estimate RULE (contractual; the constant *values* below are the T11
O2 retune, adopted at CP-B26-6 with measurements):

    required_mib = weights_mib + CONTEXT_RESERVE_MIB + ACTIVATION_HEADROOM_MIB

* ``weights_mib`` is read from disk: ONLY the file(s) `transformers`
  actually loads from the snapshot ROOT (`Config.embedding_model_path`,
  the single `<models>/<slug>@<sha>/` derivation), rounded up to MiB,
  in this precedence: (1) the unique shards named in
  `model.safetensors.index.json`'s `weight_map` (a missing shard makes
  the snapshot unreadable), (2) `model.safetensors`, (3)
  `pytorch_model.bin`, (4) root `model-*.safetensors` shards,
  (5) fallback: recursive weight-format files (`*.safetensors` /
  `*.bin` / `*.pt` / `*.pth`, `optimizer.pt` excluded). Duplicate
  formats elsewhere (onnx/openvino/tf/h5 dirs, a second copy in
  another format) NEVER count — the former all-files sum required
  11245/4801 MiB for the field snapshots and refused models beta.25
  loaded on the same card (T10). NEVER a per-model table.
* ``CONTEXT_RESERVE_MIB`` (192): CUDA context + driver/runtime overhead
  consumed BEFORE the check reads free memory. Measured on the GTX
  1050 (T10/T11): 58 MiB in-process, ~98 MiB in the flow child, 138 MiB
  (child free 1856 of 1994 total); 192 covers all three with margin.
  The former 384 was the upper end of the pre-measurement field range.
* ``ACTIVATION_HEADROOM_MIB`` (512): worst-case forward activations.
  The measured granite BF16 long-doc delta is +532 MiB (T11, ~580-token
  docs — above production chunk length), so the headroom stays 512.
  With both reserves the MPNet-class snapshot (1060 MiB preferred
  weights) requires 1764 MiB: it fits a clean free 1936 MiB (and the
  child-strict 1856) and refuses at retention free 1250; the
  granite-class snapshot (594 MiB) requires 1298 MiB and refuses at
  1250 by 48 MiB.

Free memory comes from `torch.cuda.mem_get_info(device)`, which returns
the global ``(free, total)`` for the device via `cudaMemGetInfo`
(verified in the pinned torch source, `torch/cuda/memory.py`, and the
official PyTorch docs). Torch is imported LAZILY, only inside the
`_mem_get_info` seam: CPU-only vaults import this module safely and the
seam is never called for them. Tests monkeypatch that one seam, so no
real CUDA is touched.

Gating: only `provider="local"` with a `cuda*` device checks anything.
CPU/`mps`/`auto`, `litellm` and `none` are no-ops, never an error.
Failure raises `InsufficientVramError`; `str()` of it is the single
stable D-4 channel line the CLI prints and the MCP parent parses
(`E_INSUFFICIENT_VRAM cause=... free_mib=... required_mib=...`).
"""

from __future__ import annotations

import importlib
import json
import logging
from pathlib import Path
from typing import Final, Literal

from .config import Config

logger = logging.getLogger(__name__)

CONTEXT_RESERVE_MIB: Final = 192
"""CUDA context + driver/runtime reserve (T11 measured basis, see module docstring)."""

ACTIVATION_HEADROOM_MIB: Final = 512
"""Worst-case forward-activation headroom (granite delta measured +532, see docstring)."""

_FALLBACK_WEIGHT_SUFFIXES: Final = frozenset({".safetensors", ".bin", ".pt", ".pth"})
"""Weight-format suffixes of the last-resort recursive fallback (case: as stored)."""

_MIB_BYTES: Final = 1024 * 1024

type VramCause = Literal["out_of_memory", "device_unavailable"]
"""Closed refusal causes (spec-model-lifecycle §Closed log tokens)."""

VRAM_CAUSES: Final = ("out_of_memory", "device_unavailable")
"""Closed refusal causes, in canonical order (consumed by MCP validation and parsing)."""


class InsufficientVramError(RuntimeError):
    """Typed VRAM refusal: the model would not fit, answered before loading.

    `str()` is the stable single D-4 line —
    `E_INSUFFICIENT_VRAM cause=<cause> free_mib=<int> required_mib=<int>` —
    so the flow CLI surfaces it verbatim and the MCP parent (T04) parses
    the closed token plus the numbers from it.
    """

    def __init__(
        self,
        *,
        cause: VramCause,
        free_mib: int,
        required_mib: int,
        weights_mib: int = 0,
    ) -> None:
        """Carry the closed cause and the MiB numbers as typed attributes."""
        self.cause: VramCause = cause
        self.free_mib: int = free_mib
        self.required_mib: int = required_mib
        self.weights_mib: int = weights_mib
        super().__init__(
            f"E_INSUFFICIENT_VRAM cause={cause} free_mib={free_mib} required_mib={required_mib}"
        )


def _preferred_weight_files(model_path: Path) -> list[Path] | None:
    """Files `transformers` loads from the snapshot root, or `None` when unreadable.

    Precedence (O1pref): sharded index > `model.safetensors` >
    `pytorch_model.bin` > root `model-*.safetensors` shards > recursive
    fallback (weight formats only, `optimizer.pt` excluded). `None`
    (missing dir, malformed/missing-shard index, no weight file, or an
    `OSError` while walking) means "cannot estimate": the caller skips
    the check and lets the existing materialization path report the
    defect typed — the same skip semantics as the all-files sum had.
    Duplicate formats anywhere else never count.
    """
    index_path = model_path / "model.safetensors.index.json"
    if index_path.is_file():
        try:
            parsed: object = json.loads(index_path.read_text(encoding="utf-8"))
        except (OSError, UnicodeDecodeError, json.JSONDecodeError):
            return None
        weight_map = parsed.get("weight_map") if isinstance(parsed, dict) else None
        if not isinstance(weight_map, dict) or not weight_map:
            return None
        if not all(isinstance(name, str) for name in weight_map.values()):
            return None
        shard_names = {name for name in weight_map.values() if isinstance(name, str)}
        shards = [model_path / name for name in sorted(shard_names)]
        if not all(shard.is_file() for shard in shards):
            return None
        return shards
    for preferred in ("model.safetensors", "pytorch_model.bin"):
        candidate = model_path / preferred
        if candidate.is_file():
            return [candidate]
    shards = sorted(model_path.glob("model-*.safetensors"))
    if shards:
        return shards
    return [
        entry
        for entry in sorted(model_path.rglob("*"))
        if entry.is_file()
        and entry.suffix in _FALLBACK_WEIGHT_SUFFIXES
        and entry.name != "optimizer.pt"
    ] or None


def _snapshot_weights_mib(model_path: Path) -> int | None:
    """Preferred-format disk weights of the snapshot in MiB (ceil), or `None`."""
    try:
        if not model_path.is_dir():
            return None
        files = _preferred_weight_files(model_path)
        if not files:
            return None
        total_bytes = sum(entry.stat().st_size for entry in files)
    except OSError:
        return None
    if total_bytes <= 0:
        return None
    return (total_bytes + _MIB_BYTES - 1) // _MIB_BYTES


def required_mib(model_path: Path, device: str) -> int:
    """Conservative VRAM estimate for loading `model_path`: disk weights + reserves.

    `device` is part of the call-site shape but the RULE is
    device-independent (disk weights + the two named reserves), so it is
    accepted and not consulted. Raises `FileNotFoundError` when no
    weights can be read under `model_path` (the preflight path skips
    instead of raising — see `check_free_vram`).
    """
    weights = _snapshot_weights_mib(model_path)
    if weights is None:
        raise FileNotFoundError(f"no snapshot weights readable under {model_path}")
    return weights + CONTEXT_RESERVE_MIB + ACTIVATION_HEADROOM_MIB


def _mem_get_info(device: str) -> tuple[int, int]:
    """Lazy torch seam: `(free_bytes, total_bytes)` for `device` via `cudaMemGetInfo`.

    The ONLY torch touch in this module, paid only when a `cuda*` local
    preflight actually checks. Raises `RuntimeError` when CUDA is not
    usable in this build (no `torch.cuda`, or `is_available()` false);
    any failure here is translated by `check_free_vram` into the closed
    `device_unavailable` cause.
    """
    # Lazy via importlib: vram is in the MCP pure-domain import closure (errors).
    torch = importlib.import_module("torch")

    cuda = getattr(torch, "cuda", None)
    is_available = getattr(cuda, "is_available", None)
    mem_get_info = getattr(cuda, "mem_get_info", None)
    if not callable(is_available) or not callable(mem_get_info):
        raise RuntimeError("torch.cuda unavailable in this build")
    if not is_available():
        raise RuntimeError("torch.cuda.is_available() is False")
    free_bytes, total_bytes = mem_get_info(device)
    return int(free_bytes), int(total_bytes)


def _log_preflight(weights_mib: int, required: int, free_mib: int) -> None:
    """One numbers-only log line per preflight that actually checks."""
    logger.info(
        "VRAM preflight: weights_mib=%d context_reserve_mib=%d "
        "activation_headroom_mib=%d required_mib=%d free_mib=%d",
        weights_mib,
        CONTEXT_RESERVE_MIB,
        ACTIVATION_HEADROOM_MIB,
        required,
        free_mib,
    )


def check_free_vram(config: Config, model_path: Path | None = None) -> None:
    """Refuse (typed) when free VRAM cannot hold the local model estimate.

    No-op — seam never called, never an error — unless the provider is
    `local` AND the device is `cuda*`: CPU/`mps`/`auto`, `litellm` and
    `none` build no CUDA weights to guard. `model_path` defaults to the
    single snapshot derivation (`config.embedding_model_path`); tests
    pass a tmp snapshot explicitly.
    """
    embedding = config.embedding
    if embedding.provider != "local" or not embedding.device.startswith("cuda"):
        return
    path = model_path if model_path is not None else config.embedding_model_path
    weights = _snapshot_weights_mib(path)
    if weights is None:
        # Missing/unreadable snapshot: skip the check so the existing
        # materialization path reports the defect typed — never mask it
        # with a VRAM refusal.
        return
    required = weights + CONTEXT_RESERVE_MIB + ACTIVATION_HEADROOM_MIB
    try:
        free_bytes, _total_bytes = _mem_get_info(embedding.device)
    except Exception:  # any seam failure (unavailable build/device) is closed below
        _log_preflight(weights, required, 0)
        raise InsufficientVramError(
            cause="device_unavailable",
            free_mib=0,
            required_mib=required,
            weights_mib=weights,
        ) from None
    free_mib = free_bytes // _MIB_BYTES
    _log_preflight(weights, required, free_mib)
    if free_mib < required:
        raise InsufficientVramError(
            cause="out_of_memory",
            free_mib=free_mib,
            required_mib=required,
            weights_mib=weights,
        )
