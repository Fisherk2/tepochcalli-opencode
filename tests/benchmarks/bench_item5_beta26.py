"""Item-5 evaluation arms (beta.26 T11, Phase 6.14 W7) — measurements only.

One variable at a time on the real card (`just bench-item5`, foreground):

* A1 granite BF16 as-is (baseline load, device/trust from the FIELD toml).
* A2 granite forced FP32 (`model_kwargs={"torch_dtype": "float32"}` at load;
  if the loaded param dtype is not float32, fall back to `.to(torch.float32)`
  and record which path actually ran).
* A3 MPNet F32 raw load (no flow preflight — the arm measures the model).
* A4 MPNet FP16 via `model.half()` after an F32 load (transient peak during
  the conversion recorded separately from the steady fp16 peak); A4b is the
  optional dtype-at-load path (`model_kwargs={"torch_dtype": "float16"}`).
* A5 truncation quality: synthetic micro-corpus (6 docs, unique tail sentence
  after ~token 250) + golden fixture texts as distractors; MPNet embeds at
  `max_seq_length=128` (field card limit) vs raised to 512; rank of the target
  doc per query (recall@1/@3 over the 6 queries).
* A6 `PYTORCH_ALLOC_CONF=expandable_segments:True`: MPNet load+embed in a
  subprocess with the env set before torch import vs without (same code path).
* A7 `COCOINDEX_RUN_GPU_IN_SUBPROCESS=1`: real `python -m tepochcalli_flow
  refresh` CLI on a tmp vault (granite minimal snapshot) vs T10 env-off numbers.

Each arm records: nvidia-smi sampled peak, torch peak allocated/reserved where
in-process, wall load time, embed time for the arm corpus (8 texts: 2 golden +
6 synthetic), param dtype actually resident, resident weight bytes, failure
mode verbatim, and `flow.vram.required_mib` for the exact dir loaded. Quality
proxies: mean cosine of arm embeddings vs the FP32/BF16 reference arm.

API basis (verified 2026-12-23): Context7 `/huggingface/sentence-transformers`
v6.3.0 docs (`model_kwargs={"torch_dtype": ...}`, assignable
`model.max_seq_length`, `model.bfloat16()`); pinned venv source
(`base/model.py`: `BaseModel(nn.Sequential, ...)` so `nn.Module.half()` /
`.to(dtype)` apply, custom `to()` at :1771, `max_seq_length` setter at
:2139-2153; `base/modules/transformer.py:718` `torch_dtype` doc).
CocoIndex env var: pinned `cocoindex/_internal/runner.py:440`
(`COCOINDEX_RUN_GPU_IN_SUBPROCESS == "1"`), docs
<https://cocoindex.io/docs/programming_guide/function.md>.

Safety (same as T10): field models dir READ-ONLY (fingerprint before/after);
minimal `save()`-format copies inside the tmp vault under /tmp/opencode;
`HF_HUB_OFFLINE=1` everywhere; only own spawned processes are waited on;
`opencode serve --service` never touched. Raw ST loads bypass the flow
preflight BY DESIGN (arms measure models; the per-variant preflight estimate
is computed and reported alongside). Marked `slow`: never in the suite.
NO adoption: this driver changes no production constant or weights rule.
Reproduction: `just bench-item5` (cu126 extra, CC 6.1 < 7.5, ADR-027).
"""

from __future__ import annotations

import argparse
import gc
import hashlib
import importlib.metadata
import json
import os
import shutil
import subprocess
import sys
import threading
import time
import tomllib
from pathlib import Path
from typing import Any

import pytest

pytestmark = pytest.mark.slow
"""Latency/GPU measurement: never in the correctness suite (see docstring)."""

REPO_ROOT = Path(__file__).resolve().parents[2]
GOLDEN = REPO_ROOT / "tests" / "fixtures" / "golden_vault" / "00-resources"
FLOW_DIR = REPO_ROOT / "obsidian-workspace" / ".tepochcalli"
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
RESERVES_MIB = 384 + 512  # flow/vram.py CONTEXT_RESERVE_MIB + ACTIVATION_HEADROOM_MIB
RETENTION_FREE_MIB = 1250  # T10 step-3b verbatim: parent granite resident 686 MiB

FILLER = [
    "Field teams recorded the measurements carefully and compared them "
    "with earlier surveys from the same season.",
    "The surrounding terrain offered few paths, so every instrument "
    "had to be carried in by hand over several days.",
    "Seasonal variation appeared in every series, and the analysts "
    "warned against drawing conclusions from a single campaign.",
    "Local guides described how the valley changed after the heavy "
    "rains, long before any instruments were installed.",
    "Photographs taken at dawn showed the same patterns repeating "
    "across the whole study area without interruption.",
    "The report ends with a cautious summary and a list of open "
    "questions for the next expedition to resolve.",
]
TOPICS = [
    (
        "Deep ocean trenches and the pressure adaptations of their inhabitants",
        "Submersible lights revealed pink bacterial mats carpeting "
        "the basalt beside the vent field.",
        "What did submersible lights reveal beside the vent field in the deep ocean trench?",
    ),
    (
        "Rainforest canopy ecology and the vertical highways used by arboreal mammals",
        "Radio collars showed the kinkajous crossing between "
        "emergent trees along continuous liana bridges.",
        "How did radio-collared kinkajous travel between emergent canopy trees?",
    ),
    (
        "Desert dune formation under shifting seasonal winds",
        "Ground radar traced buried slip faces proving the dune "
        "had migrated forty meters in a decade.",
        "What buried evidence proved the desert dune migrated forty meters in ten years?",
    ),
    (
        "Arctic ice algae and the darkening of sea ice surfaces in spring",
        "Green melt ponds tinted the ice margin where algal blooms "
        "weakened the spring surface layer.",
        "Where did green melt ponds tint the ice during the arctic algal bloom?",
    ),
    (
        "Volcanic ash soils and their surprising fertility for highland crops",
        "Cores from the ash plain held pollen showing maize "
        "cultivation centuries before the eruption.",
        "What did pollen in ash-plain cores reveal about maize cultivation before the eruption?",
    ),
    (
        "Coral reef bleaching during prolonged marine heatwaves",
        "Thermistor chains documented five weeks above "
        "thirty-one degrees before the bleaching began.",
        "How long did water stay above thirty-one degrees before coral bleaching began?",
    ),
]


def synthetic_docs() -> tuple[list[str], list[str]]:
    """6 docs (~500-600 tokens): unique tail sentence AFTER ~word 300."""
    docs: list[str] = []
    queries: list[str] = []
    for i, (title, tail, query) in enumerate(TOPICS):
        sentences = [title + "."]
        words = len(sentences[0].split())
        k = i
        while words < 300:  # filler before the tail => tail starts past token ~250
            s = FILLER[k % len(FILLER)]
            sentences.append(s)
            words += len(s.split())
            k += 1
        sentences.append(tail)
        words += len(tail.split())
        while words < 430:
            s = FILLER[k % len(FILLER)]
            sentences.append(s)
            words += len(s.split())
            k += 1
        docs.append(" ".join(sentences))
        queries.append(query)
    return docs, queries


def _run_text(argv: list[str], env: dict[str, str] | None = None, timeout: int = 60) -> str:
    proc = subprocess.run(
        argv, env=env, capture_output=True, text=True, timeout=timeout, check=False
    )
    return proc.stdout


def gpu_used_mib() -> int:
    """Return total GPU memory used in MiB via nvidia-smi."""
    out = _run_text(["nvidia-smi", "--query-gpu=memory.used", "--format=csv,noheader,nounits"])
    return int(out.strip().splitlines()[0])


class Sampler(threading.Thread):
    """Polls total GPU used every 0.5 s; peak over any measured window."""

    def __init__(self) -> None:
        """Initialize the sampler thread (daemon, halt event armed)."""
        super().__init__(daemon=True)
        self._halt = threading.Event()
        self.samples: list[tuple[float, int]] = []

    def run(self) -> None:
        """Poll total GPU memory used every 0.5 s until halted."""
        while not self._halt.is_set():
            try:
                self.samples.append((time.monotonic(), gpu_used_mib()))
            except Exception:  # noqa: BLE001 — sampling must never kill the driver
                pass
            self._halt.wait(0.5)

    def stop(self) -> None:
        """Signal the sampler thread to stop."""
        self._halt.set()

    def peak(self, t0: float, t1: float) -> int | None:
        """Return the peak sampled GPU memory used inside the window."""
        vals = [v for (t, v) in self.samples if t0 <= t <= t1]
        return max(vals) if vals else None


def fingerprint(root: Path) -> str:
    """Hash of (relative path, size, mtime_ns) per file — detects any write (T10 method)."""
    h = hashlib.sha256()
    for p in sorted(root.rglob("*")):
        if p.is_file():
            st = p.stat()
            h.update(f"{p.relative_to(root)}:{st.st_size}:{st.st_mtime_ns}\n".encode())
    return h.hexdigest()[:16]


def required_mib_of(path: Path) -> int:
    """Return the flow VRAM estimate for a snapshot directory."""
    from tepochcalli_flow.vram import required_mib

    return required_mib(path, "cuda")


def snapshot_report(path: Path) -> dict[str, Any]:
    """Disk sum + estimator numbers + loaded-format variants (read-only)."""
    files = sorted(
        ((p.stat().st_size, p) for p in path.rglob("*") if p.is_file()),
        key=lambda t: t[0],
        reverse=True,
    )
    total = sum(s for s, _ in files)
    req = required_mib_of(path)
    root_weights = [
        p
        for p in path.iterdir()
        if p.is_file()
        and p.name in ("model.safetensors", "pytorch_model.bin")
        or (p.is_file() and p.suffix == ".pt")
    ]
    pref = None
    for name in ("model.safetensors", "pytorch_model.bin"):
        if (path / name).is_file():
            pref = path / name
            break
    pref_mib = ((pref.stat().st_size + 1023) // (1024 * 1024)) if pref else None
    loaded_sum = sum(
        p.stat().st_size
        for p in path.rglob("*")
        if p.is_file()
        and p.suffix in (".safetensors", ".pt")
        and "onnx" not in p.parts
        and "openvino" not in p.name
        or (p.is_file() and p.name == "pytorch_model.bin")
    )
    return {
        "path": str(path),
        "n_files": len(files),
        "sum_mib": (total + 1023) // (1024 * 1024),
        "weights_mib_allfiles": req - RESERVES_MIB,
        "required_mib_landed": req,
        "preferred_loaded_file": pref.name if pref else None,
        "preferred_loaded_mib": pref_mib,
        "sum_loaded_formats_mib": (loaded_sum + 1023) // (1024 * 1024),
        "root_weight_files": [p.name for p in root_weights],
    }


def minimal_copy(src: Path, dst: Path) -> dict[str, Any]:
    """Copy the `save()`-format subset (T10 method — identical skip set)."""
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


def write_toml(vault: Path, model_rev: tuple[str, str]) -> None:
    """Write the minimal local-CUDA tepochcalli.toml into a vault."""
    path = vault / ".tepochcalli" / "tepochcalli.toml"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        "[embedding]\n"
        'provider = "local"\n'
        f'model = "{model_rev[0]}"\n'
        f'revision = "{model_rev[1]}"\n'
        'device = "cuda"\n\n'
        "[chunking]\n"
        "max_chunk_size = 1536\n"
        "overlap = 192\n",
        encoding="utf-8",
    )


def slug(model: str) -> str:
    """Return the snapshot directory slug for a model id."""
    return model.replace("/", "__")


def snap_dir(models: Path, model_rev: tuple[str, str]) -> Path:
    """Return the snapshot directory for a model revision pair."""
    return models / f"{slug(model_rev[0])}@{model_rev[1]}"


def field_toml_info(field_models: Path) -> dict[str, Any]:
    """Parse the FIELD toml read-only; record only non-secret keys."""
    toml_path = field_models.parent / "tepochcalli.toml"
    info: dict[str, Any] = {"path": str(toml_path), "exists": toml_path.is_file()}
    if toml_path.is_file():
        emb = tomllib.loads(toml_path.read_text(encoding="utf-8")).get("embedding", {})
        info["provider"] = emb.get("provider")
        info["device"] = emb.get("device")
        info["model"] = emb.get("model")
        info["revision"] = emb.get("revision")
        info["trust_remote_code"] = bool(emb.get("trust_remote_code", False))
        info["api_key_present"] = "api_key" in emb or "env_name_api_key" in emb
    return info


def unload() -> None:
    """Release cached CUDA blocks after the CALLER dropped its model ref."""
    import torch

    gc.collect()
    if torch.cuda.is_initialized():
        torch.cuda.empty_cache()
        torch.cuda.reset_peak_memory_stats()
    time.sleep(1.0)


def model_stats(model: Any) -> dict[str, Any]:  # noqa: ANN401 — bench driver, dynamic model
    """Summarise resident weights and the default sequence length."""
    params = list(model.parameters())
    weights_bytes = sum(p.numel() * p.element_size() for p in params)
    return {
        "param_dtype": str(params[0].dtype) if params else None,
        "weights_resident_mib": round(weights_bytes / (1024 * 1024), 1),
        "max_seq_length_default": model.max_seq_length,
    }


def torch_peaks() -> dict[str, int | None]:
    """Return peak allocated/reserved CUDA memory in MiB, or Nones."""
    import torch

    if not torch.cuda.is_initialized():
        return {"peak_allocated_mib": None, "peak_reserved_mib": None}
    return {
        "peak_allocated_mib": torch.cuda.max_memory_allocated() // (1024 * 1024),
        "peak_reserved_mib": torch.cuda.max_memory_reserved() // (1024 * 1024),
    }


def mean_cosine(a: Any, b: Any) -> float | None:  # noqa: ANN401 — bench driver, matrices
    """Mean per-text cosine between two embedding matrices (same order)."""
    import numpy as np

    if a is None or b is None:
        return None
    a = np.asarray(a, dtype="float64")
    b = np.asarray(b, dtype="float64")
    denom = np.linalg.norm(a, axis=1) * np.linalg.norm(b, axis=1)
    cos = (a * b).sum(axis=1) / denom
    return round(float(cos.mean()), 6)


def load_arm(
    label: str,
    model_dir: Path,
    *,
    trust: bool,
    torch_dtype: str | None,
    sampler: Sampler,
    corpus: list[str],
    convert: str | None = None,
) -> tuple[dict[str, Any], Any, Any]:
    """One raw-load arm: load (+optional half()), embed corpus, return (rec, model, emb)."""
    import torch
    from sentence_transformers import SentenceTransformer

    rec: dict[str, Any] = {
        "label": label,
        "model_dir": str(model_dir),
        "torch_dtype_arg": torch_dtype,
    }
    model = None
    emb = None
    try:
        torch.cuda.reset_peak_memory_stats()
        kwargs: dict[str, Any] = {
            "device": "cuda",
            "trust_remote_code": trust,
        }
        if torch_dtype:
            kwargs["model_kwargs"] = {"torch_dtype": torch_dtype}
        t0 = time.monotonic()
        model = SentenceTransformer(str(model_dir), **kwargs)
        rec["dtype_path"] = "model_kwargs torch_dtype at load" if torch_dtype else "default load"
        stats = model_stats(model)
        if torch_dtype == "float32" and stats["param_dtype"] != "torch.float32":
            # torch_dtype did not force it (e.g. config dtype won) — fall back, recorded.
            model.to(torch.float32)
            rec["dtype_path"] = (
                "model_kwargs torch_dtype IGNORED by load; fell back to .to(float32)"
            )
            stats = model_stats(model)
        rec["load_wall_ms"] = round((time.monotonic() - t0) * 1000)
        rec["load_peak_smi_mib"] = sampler.peak(t0, time.monotonic())
        rec["load_peaks_torch"] = torch_peaks()
        rec.update(stats)
        rec["required_mib_dir_loaded"] = required_mib_of(model_dir)
        if convert == "half":
            torch.cuda.reset_peak_memory_stats()
            th0 = time.monotonic()
            model.half()
            torch.cuda.synchronize()
            rec["half_wall_ms"] = round((time.monotonic() - th0) * 1000)
            rec["half_peak_smi_mib"] = sampler.peak(th0, time.monotonic())
            rec["half_peaks_torch"] = torch_peaks()
            rec.update(model_stats(model))
        torch.cuda.reset_peak_memory_stats()
        te0 = time.monotonic()
        emb = model.encode(
            corpus, batch_size=16, show_progress_bar=False, normalize_embeddings=True
        )
        torch.cuda.synchronize()
        rec["embed_wall_ms"] = round((time.monotonic() - te0) * 1000)
        rec["embed_peak_smi_mib"] = sampler.peak(te0, time.monotonic())
        rec["embed_peaks_torch"] = torch_peaks()
        rec["embed_peak_torch"] = rec["embed_peaks_torch"]
        rec["n_texts"] = len(corpus)
        rec["embed_batch_size"] = 16
        rec["overall_peak_smi_mib"] = sampler.peak(t0, time.monotonic())
    except Exception as exc:  # noqa: BLE001 — arm failure recorded verbatim, run continues
        rec["failure"] = f"{type(exc).__name__}: {exc}"[:800]
    return rec, model, emb


def worker_main(args: argparse.Namespace) -> int:
    """A6 subprocess body: MPNet F32 load + corpus embed; prints one JSON line."""
    import torch
    from sentence_transformers import SentenceTransformer

    docs, _ = synthetic_docs()
    corpus = [docs[0], GOLDEN.joinpath("nota_dorada.md").read_text(encoding="utf-8")]
    t0 = time.monotonic()
    model = SentenceTransformer(args.worker_load, device="cuda", trust_remote_code=False)
    load_ms = round((time.monotonic() - t0) * 1000)
    torch.cuda.reset_peak_memory_stats()
    te0 = time.monotonic()
    model.encode(corpus, batch_size=16, show_progress_bar=False, normalize_embeddings=True)
    torch.cuda.synchronize()
    out = {
        "alloc_conf": os.environ.get("PYTORCH_ALLOC_CONF"),
        "load_wall_ms": load_ms,
        "embed_wall_ms": round((time.monotonic() - te0) * 1000),
        "embed_peaks_torch": torch_peaks(),
        "total_wall_ms": round((time.monotonic() - t0) * 1000),
        "torch": torch.__version__,
    }
    print("WORKER_JSON=" + json.dumps(out))
    return 0


def run(args: argparse.Namespace) -> dict[str, Any]:
    """Run every item-5 arm sequentially and return the report."""
    import torch
    from sentence_transformers import SentenceTransformer

    result: dict[str, Any] = {"arms": {}, "snapshots": {}, "env": {}}
    field_models: Path = args.field_models
    vault: Path = args.vault
    if vault.exists():
        shutil.rmtree(vault)
    (vault / "00-resources").mkdir(parents=True)
    for f in GOLDEN.iterdir():
        if f.is_file():
            shutil.copy2(f, vault / "00-resources" / f.name)
    (vault / ".tepochcalli" / "models").mkdir(parents=True, exist_ok=True)

    result["env"] = {
        "gpu_query": _run_text(
            ["nvidia-smi", "--query-gpu=name,memory.total,compute_cap", "--format=csv,noheader"]
        ).strip(),
        "torch": importlib.metadata.version("torch"),
        "cocoindex": importlib.metadata.version("cocoindex"),
        "sentence_transformers": importlib.metadata.version("sentence-transformers"),
        "python": sys.executable,
        "field_toml": field_toml_info(field_models),
    }
    trust = bool(result["env"]["field_toml"].get("trust_remote_code", False))
    fp_before = fingerprint(field_models)
    baseline = gpu_used_mib()
    result["env"]["gpu_baseline_mib"] = baseline
    # Clean-card free probe: after torch import, before any allocation (module
    # docstring method note applies; mem_get_info itself initialises CUDA).
    if torch.cuda.is_available():
        free_b, total_b = torch.cuda.mem_get_info("cuda")
        result["env"]["free_clean_mib_probe"] = free_b // (1024 * 1024)
        result["env"]["total_mib_probe"] = total_b // (1024 * 1024)
        result["env"]["consumed_before_load_mib"] = (total_b - free_b) // (1024 * 1024)
    free_clean = result["env"].get("free_clean_mib_probe")

    sampler = Sampler()
    sampler.start()
    try:
        result["snapshots"]["field_mpnet"] = snapshot_report(snap_dir(field_models, MPNET))
        result["snapshots"]["field_granite"] = snapshot_report(snap_dir(field_models, GRANITE))
        models_real = vault / ".tepochcalli" / "models"
        result["snapshots"]["minimal_mpnet"] = minimal_copy(
            snap_dir(field_models, MPNET), snap_dir(models_real, MPNET)
        )
        result["snapshots"]["minimal_granite"] = minimal_copy(
            snap_dir(field_models, GRANITE), snap_dir(models_real, GRANITE)
        )
        result["snapshots"]["minimal_mpnet_report"] = snapshot_report(snap_dir(models_real, MPNET))
        result["snapshots"]["minimal_granite_report"] = snapshot_report(
            snap_dir(models_real, GRANITE)
        )
        granite_dir = snap_dir(models_real, GRANITE)
        mpnet_dir = snap_dir(models_real, MPNET)

        docs, queries = synthetic_docs()
        golden_texts = [
            (GOLDEN / "nota_dorada.md").read_text(encoding="utf-8"),
            (GOLDEN / "transcripcion_dorada.txt").read_text(encoding="utf-8"),
        ]
        corpus = docs + golden_texts  # 8 texts, fixed order for every arm
        result["corpus"] = {
            "n_synthetic_docs": len(docs),
            "n_golden_texts": len(golden_texts),
            "synthetic_word_counts": [len(d.split()) for d in docs],
            "queries": queries,
        }

        # A1 granite BF16 as-is.
        rec, model, emb_granite_bf16 = load_arm(
            "A1 granite BF16 as-is",
            granite_dir,
            trust=trust,
            torch_dtype=None,
            sampler=sampler,
            corpus=corpus,
        )
        result["arms"]["A1"] = rec
        if model is not None:
            model = None
            unload()

        # A2 granite forced FP32.
        rec, model, emb_granite_f32 = load_arm(
            "A2 granite forced FP32",
            granite_dir,
            trust=trust,
            torch_dtype="float32",
            sampler=sampler,
            corpus=corpus,
        )
        rec["mean_cosine_vs_A1"] = mean_cosine(emb_granite_f32, emb_granite_bf16)
        result["arms"]["A2"] = rec
        if model is not None:
            model = None
            unload()

        # A3 MPNet F32 raw.
        rec, model, emb_mpnet_f32 = load_arm(
            "A3 MPNet F32 raw",
            mpnet_dir,
            trust=trust,
            torch_dtype=None,
            sampler=sampler,
            corpus=corpus,
        )
        result["arms"]["A3"] = rec
        used_for_a5 = "F32"
        if model is not None:
            model = None
            unload()

        # A4 MPNet load F32 then half() (transient recorded inside load_arm).
        rec, model, emb_mpnet_half = load_arm(
            "A4 MPNet F32 then half()",
            mpnet_dir,
            trust=trust,
            torch_dtype=None,
            sampler=sampler,
            corpus=corpus,
            convert="half",
        )
        rec["mean_cosine_vs_A3"] = mean_cosine(emb_mpnet_half, emb_mpnet_f32)
        result["arms"]["A4"] = rec
        if model is not None:
            model = None
            unload()

        # A4b optional dtype-at-load fp16 (cleaner path evidence).
        rec, model, emb_mpnet_fp16load = load_arm(
            "A4b MPNet dtype-at-load float16",
            mpnet_dir,
            trust=trust,
            torch_dtype="float16",
            sampler=sampler,
            corpus=corpus,
        )
        rec["mean_cosine_vs_A3"] = mean_cosine(emb_mpnet_fp16load, emb_mpnet_f32)
        result["arms"]["A4b"] = rec
        if model is not None:
            model = None
            unload()

        # A5 truncation quality on a fresh MPNet load (F32 if A3 loaded, else fp16 load).
        a5: dict[str, Any] = {}
        a5_model = None
        try:
            mp_t0 = time.monotonic()
            if "failure" not in result["arms"]["A3"]:
                a5_model = SentenceTransformer(
                    str(mpnet_dir), device="cuda", trust_remote_code=trust
                )
                a5["precision"] = "F32 (A3-style load)"
            else:
                a5_model = SentenceTransformer(
                    str(mpnet_dir),
                    device="cuda",
                    trust_remote_code=trust,
                    model_kwargs={"torch_dtype": "float16"},
                )
                a5["precision"] = "FP16 dtype-at-load (A3 F32 load failed)"
                used_for_a5 = "FP16"
            a5["load_wall_ms"] = round((time.monotonic() - mp_t0) * 1000)
            a5["tokenizer_doc_tokens"] = [len(a5_model.tokenizer.encode(d)) for d in docs]
            a5["tail_position_note"] = (
                "tail sentence starts after word 300 of each doc (see corpus word counts)"
            )
            import numpy as np

            for limit in (128, 512):
                a5_model.max_seq_length = limit
                torch.cuda.reset_peak_memory_stats()
                te0 = time.monotonic()
                doc_emb = a5_model.encode(
                    corpus, batch_size=16, show_progress_bar=False, normalize_embeddings=True
                )
                q_emb = a5_model.encode(
                    queries, batch_size=16, show_progress_bar=False, normalize_embeddings=True
                )
                torch.cuda.synchronize()
                sims = np.asarray(q_emb) @ np.asarray(doc_emb).T
                ranks = []
                for qi in range(len(queries)):
                    order = list(np.argsort(-sims[qi]))
                    ranks.append(
                        order.index(qi) + 1
                    )  # target doc qi, pool = 6 synthetic + 2 golden
                key = f"maxseq_{limit}"
                a5[key] = {
                    "max_seq_length_set": a5_model.max_seq_length,
                    "embed_wall_ms": round((time.monotonic() - te0) * 1000),
                    "embed_peak_smi_mib": sampler.peak(te0, time.monotonic()),
                    "embed_peaks_torch": torch_peaks(),
                    "ranks_target_per_query": ranks,
                    "recall_at_1": round(sum(1 for r in ranks if r <= 1) / len(ranks), 4),
                    "recall_at_3": round(sum(1 for r in ranks if r <= 3) / len(ranks), 4),
                }
            a5_model.max_seq_length = 128
            a5_model = None
            unload()
        except Exception as exc:  # noqa: BLE001 — recorded verbatim
            a5["failure"] = f"{type(exc).__name__}: {exc}"[:800]
            if a5_model is not None:
                a5_model = None
                unload()
        a5["precision_note"] = f"A5 ran on MPNet {a5.get('precision', used_for_a5)}"
        result["arms"]["A5"] = a5

        # A6 expandable_segments subprocess on/off (same worker code path).
        worker_env_base = {
            **os.environ,
            "HF_HUB_OFFLINE": "1",
            "TRANSFORMERS_OFFLINE": "1",
        }
        a6: dict[str, Any] = {}
        for tag, conf in (("off", None), ("on", "expandable_segments:True")):
            env = dict(worker_env_base)
            env.pop("PYTORCH_ALLOC_CONF", None)
            if conf:
                env["PYTORCH_ALLOC_CONF"] = conf
            t0 = time.monotonic()
            proc = subprocess.run(
                [sys.executable, str(Path(__file__).resolve()), "--worker-load", str(mpnet_dir)],
                env=env,
                capture_output=True,
                text=True,
                timeout=600,
                check=False,
            )
            wall = round((time.monotonic() - t0) * 1000)
            line = next(
                (ln for ln in proc.stdout.splitlines() if ln.startswith("WORKER_JSON=")), ""
            )
            parsed = json.loads(line[len("WORKER_JSON=") :]) if line else None
            a6[tag] = {
                "rc": proc.returncode,
                "wall_ms": wall,
                "peak_smi_mib": sampler.peak(t0, time.monotonic()),
                "worker": parsed,
                "stderr_tail": proc.stderr[-500:],
            }
        result["arms"]["A6"] = a6
    finally:
        sampler.stop()
        sampler.join(timeout=5)

    # A7 real flow CLI refresh with COCOINDEX_RUN_GPU_IN_SUBPROCESS=1 (fresh vault).
    a7vault: Path = args.a7_vault
    if a7vault.exists():
        shutil.rmtree(a7vault)
    (a7vault / "00-resources").mkdir(parents=True)
    for f in GOLDEN.iterdir():
        if f.is_file():
            shutil.copy2(f, a7vault / "00-resources" / f.name)
    (a7vault / ".tepochcalli").mkdir(parents=True, exist_ok=True)
    (a7vault / ".tepochcalli" / "models").symlink_to(vault / ".tepochcalli" / "models")
    write_toml(a7vault, GRANITE)
    sampler2 = Sampler()
    sampler2.start()
    try:
        env7 = {
            **os.environ,
            "TEPOCHCALLI_VAULT_ROOT": str(a7vault),
            "HF_HUB_OFFLINE": "1",
            "TRANSFORMERS_OFFLINE": "1",
            "COCOINDEX_RUN_GPU_IN_SUBPROCESS": "1",
        }
        for var in ("COCOINDEX_DB", "MODEL_DIR", "INDEXER_DIR"):
            env7.pop(var, None)
        t0 = time.monotonic()
        try:
            proc7 = subprocess.run(
                [sys.executable, "-m", "tepochcalli_flow", "refresh"],
                env=env7,
                cwd=str(FLOW_DIR),
                capture_output=True,
                text=True,
                timeout=900,
                check=False,
            )
            result["arms"]["A7"] = {
                "rc": proc7.returncode,
                "wall_ms": round((time.monotonic() - t0) * 1000),
                "peak_smi_mib": sampler2.peak(t0, time.monotonic()),
                "stdout_tail": proc7.stdout[-800:],
                "stderr_tail": proc7.stderr[-1500:],
                "t10_env_off_reference": {"wall_ms": 95124, "peak_mib": 766},
            }
        except Exception as exc:  # noqa: BLE001 — recorded verbatim
            result["arms"]["A7"] = {"failure": f"{type(exc).__name__}: {exc}"[:800]}
    finally:
        sampler2.stop()
        sampler2.join(timeout=5)

    # Retune options (computed, NOT implemented): required_mib per snapshot
    # variant under candidate policies; pass/refuse vs clean free and vs the
    # T10 retention scenario (free 1250 MiB).
    snaps = {
        "field_mpnet": result["snapshots"]["field_mpnet"],
        "field_granite": result["snapshots"]["field_granite"],
        "minimal_mpnet": result["snapshots"]["minimal_mpnet_report"],
        "minimal_granite": result["snapshots"]["minimal_granite_report"],
    }
    retune: dict[str, Any] = {
        "free_clean_mib": free_clean,
        "retention_free_mib": RETENTION_FREE_MIB,
    }
    reserve_pairs = {
        "current_384_512": (384, 512),
        "214_256": (192, 256),
        "128_256": (128, 256),
        "96_128": (96, 128),
    }
    for sname, s in snaps.items():
        entry: dict[str, Any] = {}
        for pname, (ctx, act) in reserve_pairs.items():
            entry[f"O1pref_{pname}"] = (s["preferred_loaded_mib"] or 0) + ctx + act
            entry[f"O1sum_{pname}"] = s["sum_loaded_formats_mib"] + ctx + act
        entry["O3_landed_allfiles_384_512"] = s["required_mib_landed"]
        retune[sname] = entry
    result["retune"] = retune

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
        "a7_vault": str(a7vault),
        "kept": bool(args.keep),
    }
    if not args.keep:
        shutil.rmtree(vault, ignore_errors=True)
        shutil.rmtree(a7vault, ignore_errors=True)
    out: Path = args.out
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(result, indent=2, ensure_ascii=False), encoding="utf-8")
    print(f"baseline={baseline}MiB settled={settled}MiB field_unchanged={fp_before == fp_after}")
    for k in ("A1", "A2", "A3", "A4", "A4b", "A5", "A6", "A7"):
        arm = result["arms"].get(k, {})
        print(f"{k}: {json.dumps(arm, ensure_ascii=False)[:400]}")
    print(f"RESULT_JSON={json.dumps(result, ensure_ascii=False)}")
    return result


def main() -> int:
    """Parse arguments and dispatch to the worker or the full run."""
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--keep", action="store_true", help="keep the temporary vaults")
    parser.add_argument("--vault", type=Path, default=Path("/tmp/opencode/beta26-item5-vault"))
    parser.add_argument("--a7-vault", type=Path, default=Path("/tmp/opencode/beta26-item5-a7vault"))
    parser.add_argument("--field-models", type=Path, default=DEFAULT_FIELD_MODELS)
    parser.add_argument("--out", type=Path, default=Path("/tmp/opencode/bench-item5-output.json"))
    parser.add_argument(
        "--worker-load", type=str, default=None, help="A6 worker: model dir to load+embed"
    )
    args = parser.parse_args()
    if args.worker_load:
        return worker_main(args)
    if not args.field_models.is_dir():
        print(f"field models dir missing: {args.field_models}", file=sys.stderr)
        return 2
    if "/tmp/opencode" not in str(args.vault) or "/tmp/opencode" not in str(args.a7_vault):
        print("vaults must live under /tmp/opencode/", file=sys.stderr)
        return 2
    run(args)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
