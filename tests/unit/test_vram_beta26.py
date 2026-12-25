"""Beta.26 T03 VRAM preflight — `flow/vram.py` (spec-model-lifecycle §VRAM).

All tests are deterministic: the module-level `_mem_get_info` seam is
faked (no real torch/CUDA is touched) and snapshot weights are sparse
files truncated to the field sizes (granite BF16 ~595 MiB, MPNet F32
~1061 MiB on the 2048 MiB GTX 1050 of docs/diagnosis/beta25-*).

Estimate rule under test (contractual): ``required = preferred-format
disk weights + CONTEXT_RESERVE_MIB + ACTIVATION_HEADROOM_MIB`` — never
a per-model table. Weights count ONLY the format transformers loads
from the snapshot root (T11 O1pref, measured in
docs/diagnosis/beta25-*) — duplicate formats (onnx/openvino/tf copies)
never count. With the shipped constants (192 + 512, T11 O2) the field
cases are: MPNet-class 1060 + 704 = 1764 passes a clean 1936 MiB free
and refuses at retention free 1250; granite-class 594 + 704 = 1298
passes clean and refuses at 1250 by 48; a snapshot whose preferred
weights alone exceed the card refuses.
"""

from __future__ import annotations

import logging
from pathlib import Path

import pytest
from tepochcalli_flow import app as flow_app
from tepochcalli_flow import vram
from tepochcalli_flow.config import Config, EmbeddingConfig
from tepochcalli_flow.vram import (
    ACTIVATION_HEADROOM_MIB,
    CONTEXT_RESERVE_MIB,
    InsufficientVramError,
    check_free_vram,
    required_mib,
)

_MIB = 1024 * 1024
_SHA40 = "a" * 40


def _snapshot(parent: Path, weights_mib: int) -> Path:
    """Snapshot dir with ONE sparse weights file of exactly `weights_mib` MiB."""
    snapshot = parent / "snapshot"
    snapshot.mkdir(parents=True, exist_ok=True)
    weights = snapshot / "model.safetensors"
    with weights.open("wb") as fh:
        fh.truncate(weights_mib * _MIB)
    return snapshot


def _sparse(path: Path, size_mib: int) -> Path:
    """Create a sparse file of exactly `size_mib` MiB (parent dirs included)."""
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("wb") as fh:
        fh.truncate(size_mib * _MIB)
    return path


def _config(tmp_path: Path, *, provider: str = "local", device: str = "cuda") -> Config:
    return Config(
        models_dir=tmp_path / "models",
        embedding=EmbeddingConfig(
            provider=provider,  # type: ignore[arg-type]
            model="fake/model",
            revision=_SHA40,
            device=device,
        ),
    )


class _FakeMem:
    """`_mem_get_info` seam double: records calls, returns MiB-exact free memory."""

    def __init__(self, free_mib: int = 2048, *, exc: Exception | None = None) -> None:
        self.free_mib = free_mib
        self.exc = exc
        self.calls: list[str] = []

    def __call__(self, device: str) -> tuple[int, int]:
        self.calls.append(device)
        if self.exc is not None:
            raise self.exc
        return (self.free_mib * _MIB, 2048 * _MIB)


def _exploding_mem(device: str) -> tuple[int, int]:
    """Seam that must never be called (CPU / litellm / missing-snapshot no-ops)."""
    raise AssertionError(f"_mem_get_info called for device={device!r}")


# --- estimate rule --------------------------------------------------------


def test_required_mib_is_disk_weights_plus_named_reserves(tmp_path: Path) -> None:
    """Estimate = disk weights + both named reserves (no per-model table)."""
    snapshot = _snapshot(tmp_path, 10)
    assert required_mib(snapshot) == 10 + CONTEXT_RESERVE_MIB + ACTIVATION_HEADROOM_MIB


def test_required_mib_ceils_partial_mebibyte(tmp_path: Path) -> None:
    """Weights round UP to whole MiB: a 1-byte file counts as 1 MiB."""
    snapshot = tmp_path / "snapshot"
    snapshot.mkdir()
    (snapshot / "model.safetensors").write_bytes(b"x")  # 1 byte -> 1 MiB (ceil)
    assert required_mib(snapshot) == 1 + CONTEXT_RESERVE_MIB + ACTIVATION_HEADROOM_MIB


# --- the three field sanity cases ------------------------------------------


def test_granite_class_passes_on_free_2030_mib(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Granite BF16-class snapshot (~595 MiB weights) fits a free 2030 MiB card."""
    snapshot = _snapshot(tmp_path, 595)
    monkeypatch.setattr(vram, "_mem_get_info", _FakeMem(free_mib=2030))
    check_free_vram(_config(tmp_path), model_path=snapshot)  # must not raise


def test_mpnet_class_passes_when_card_is_free(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """MPNet F32-class snapshot (~1061 MiB weights): 1061 + 192 + 512 = 1765 <= 2030."""
    snapshot = _snapshot(tmp_path, 1061)
    monkeypatch.setattr(vram, "_mem_get_info", _FakeMem(free_mib=2030))
    check_free_vram(_config(tmp_path), model_path=snapshot)  # must not raise


def test_mpnet_class_refuses_at_free_74_mib(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Parent-held field case: ~74 MiB free refuses BEFORE any model load."""
    snapshot = _snapshot(tmp_path, 1061)
    seam = _FakeMem(free_mib=74)
    monkeypatch.setattr(vram, "_mem_get_info", seam)
    with pytest.raises(InsufficientVramError) as excinfo:
        check_free_vram(_config(tmp_path), model_path=snapshot)
    err = excinfo.value
    assert err.cause == "out_of_memory"
    assert err.free_mib == 74
    assert err.required_mib == 1061 + CONTEXT_RESERVE_MIB + ACTIVATION_HEADROOM_MIB
    assert err.weights_mib == 1061
    assert seam.calls == ["cuda"]


def test_oversize_snapshot_refuses_even_on_free_card(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Weights alone exceed the card (2500 > 2048 MiB) -> refuses."""
    snapshot = _snapshot(tmp_path, 2500)
    monkeypatch.setattr(vram, "_mem_get_info", _FakeMem(free_mib=2048))
    with pytest.raises(InsufficientVramError) as excinfo:
        check_free_vram(_config(tmp_path), model_path=snapshot)
    assert excinfo.value.cause == "out_of_memory"
    assert excinfo.value.required_mib == 2500 + CONTEXT_RESERVE_MIB + ACTIVATION_HEADROOM_MIB


# --- gating: CPU / litellm / none never touch the seam ---------------------


def test_cpu_device_is_noop_and_seam_never_called(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """CPU device: no check at all (seam uncalled), even for an oversize snapshot."""
    snapshot = _snapshot(tmp_path, 2500)  # oversize on purpose: still a no-op
    monkeypatch.setattr(vram, "_mem_get_info", _exploding_mem)
    check_free_vram(_config(tmp_path, device="cpu"), model_path=snapshot)


def test_litellm_provider_is_noop_and_seam_never_called(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """`litellm` provider: untouched by the preflight (no GPU weights)."""
    snapshot = _snapshot(tmp_path, 2500)
    monkeypatch.setattr(vram, "_mem_get_info", _exploding_mem)
    check_free_vram(_config(tmp_path, provider="litellm", device="cuda"), model_path=snapshot)


def test_none_provider_is_noop_and_seam_never_called(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """`none` provider: builds no model anywhere, so the seam stays uncalled."""
    snapshot = _snapshot(tmp_path, 2500)
    monkeypatch.setattr(vram, "_mem_get_info", _exploding_mem)
    check_free_vram(_config(tmp_path, provider="none", device="cuda"), model_path=snapshot)


# --- device unavailable + missing snapshot ---------------------------------


def test_cuda_unavailable_is_typed_device_unavailable(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Seam failure (CUDA unavailable) maps to typed `device_unavailable`, free 0."""
    snapshot = _snapshot(tmp_path, 595)
    monkeypatch.setattr(vram, "_mem_get_info", _FakeMem(exc=RuntimeError("CUDA not available")))
    with pytest.raises(InsufficientVramError) as excinfo:
        check_free_vram(_config(tmp_path), model_path=snapshot)
    err = excinfo.value
    assert err.cause == "device_unavailable"
    assert err.free_mib == 0
    assert err.required_mib == 595 + CONTEXT_RESERVE_MIB + ACTIVATION_HEADROOM_MIB


def test_missing_snapshot_skips_without_masking_and_seam_never_called(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Missing snapshot: preflight skips; the existing path reports the defect."""
    monkeypatch.setattr(vram, "_mem_get_info", _exploding_mem)
    check_free_vram(_config(tmp_path), model_path=tmp_path / "does-not-exist")


# --- stable D-4 message + logging -------------------------------------------


def test_error_str_is_the_stable_d4_line() -> None:
    """`str()` is the single stable D-4 line the parent parses (T04)."""
    err = InsufficientVramError(
        cause="out_of_memory", free_mib=74, required_mib=1765, weights_mib=1061
    )
    assert str(err) == "E_INSUFFICIENT_VRAM cause=out_of_memory free_mib=74 required_mib=1765"


def test_preflight_logs_weights_reserves_required_and_free(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    """Every checking preflight logs weights/reserves/required/free (numbers only)."""
    snapshot = _snapshot(tmp_path, 595)
    monkeypatch.setattr(vram, "_mem_get_info", _FakeMem(free_mib=2030))
    with caplog.at_level(logging.INFO, logger="tepochcalli_flow.vram"):
        check_free_vram(_config(tmp_path), model_path=snapshot)
    text = caplog.text
    assert "weights_mib=595" in text
    assert f"context_reserve_mib={CONTEXT_RESERVE_MIB}" in text
    assert f"activation_headroom_mib={ACTIVATION_HEADROOM_MIB}" in text
    assert f"required_mib={595 + CONTEXT_RESERVE_MIB + ACTIVATION_HEADROOM_MIB}" in text
    assert "free_mib=2030" in text


# --- ordering: rebuild preflight refuses before embedder load AND wipe -----
# ADR-034 intact: the VRAM check runs inside `_rebuild_preflight`, which
# `refresh_blocking(rebuild=True)` calls BEFORE `_wipe_rebuild_artifacts`.


def test_rebuild_refusal_leaves_wipe_and_embedder_untouched(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """ADR-034 ordering: VRAM refusal precedes embedder load and the wipe."""
    vault = tmp_path / "vault"
    runtime = vault / ".tepochcalli"
    runtime.mkdir(parents=True)
    (vault / "00-resources").mkdir()
    (runtime / "tepochcalli.toml").write_text(
        "[embedding]\n"
        'provider = "local"\n'
        'model = "fake/model"\n'
        f'revision = "{_SHA40}"\n'
        'device = "cuda"\n',
        encoding="utf-8",
    )
    # Real snapshot at the config-resolved path (models/<slug>@<sha>/).
    snapshot = runtime / "models" / f"fake__model@{_SHA40}"
    snapshot.mkdir(parents=True)
    with (snapshot / "model.safetensors").open("wb") as fh:
        fh.truncate(10 * _MIB)
    # Sentinel inside the LanceDB dataset dir the wipe would delete.
    dataset = runtime / "db" / "tepochcalli.lance"
    dataset.mkdir(parents=True)
    sentinel = dataset / "marker.txt"
    sentinel.write_text("old rows stay on a failed preflight", encoding="utf-8")

    wiped: list[Path] = []

    def _record_wipe(target: Path) -> None:
        wiped.append(target)

    def _forbidden_embedder(config: object, *, timeout_seconds: object = None) -> object:
        raise AssertionError("_build_embedder called before the VRAM preflight passed")

    monkeypatch.setattr(flow_app, "_wipe_rebuild_artifacts", _record_wipe)
    monkeypatch.setattr(flow_app, "_build_embedder", _forbidden_embedder)
    monkeypatch.setattr(vram, "_mem_get_info", _FakeMem(free_mib=74))
    monkeypatch.setenv("TEPOCHCALLI_VAULT_ROOT", str(vault))
    monkeypatch.setenv("INDEXER_DIR", "00-resources")
    monkeypatch.delenv("MODEL_DIR", raising=False)

    with pytest.raises(InsufficientVramError) as excinfo:
        flow_app.refresh_blocking(latency_gate=False, rebuild=True)

    assert excinfo.value.cause == "out_of_memory"
    assert excinfo.value.free_mib == 74
    assert wiped == [], "ADR-034: a failed preflight must never reach the wipe"
    assert sentinel.read_text(encoding="utf-8") == "old rows stay on a failed preflight"


def test_normal_refresh_refuses_in_vram_preflight_before_gate_and_embedder(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Normal Δ (rebuild=False): low free VRAM refuses before the gate and any load."""
    vault = tmp_path / "vault"
    runtime = vault / ".tepochcalli"
    runtime.mkdir(parents=True)
    (vault / "00-resources").mkdir()
    (runtime / "tepochcalli.toml").write_text(
        "[embedding]\n"
        'provider = "local"\n'
        'model = "fake/model"\n'
        f'revision = "{_SHA40}"\n'
        'device = "cuda"\n',
        encoding="utf-8",
    )
    snapshot = runtime / "models" / f"fake__model@{_SHA40}"
    snapshot.mkdir(parents=True)
    with (snapshot / "model.safetensors").open("wb") as fh:
        fh.truncate(10 * _MIB)

    def _forbidden_latency_gate(_threshold_ms: int) -> None:
        raise AssertionError("_latency_gate_probe called before the VRAM preflight passed")

    def _forbidden_embedder(config: object, *, timeout_seconds: object = None) -> object:
        raise AssertionError("_build_embedder called before the VRAM preflight passed")

    def _forbidden_update() -> object:
        raise AssertionError("update ran before the VRAM preflight passed")

    seam = _FakeMem(free_mib=74)
    monkeypatch.setattr(flow_app, "_latency_gate_probe", _forbidden_latency_gate)
    monkeypatch.setattr(flow_app, "_build_embedder", _forbidden_embedder)
    monkeypatch.setattr(flow_app, "_update_blocking_with_stats", _forbidden_update)
    monkeypatch.setattr(vram, "_mem_get_info", seam)
    monkeypatch.setenv("TEPOCHCALLI_VAULT_ROOT", str(vault))
    monkeypatch.setenv("INDEXER_DIR", "00-resources")
    monkeypatch.delenv("MODEL_DIR", raising=False)

    with pytest.raises(InsufficientVramError) as excinfo:
        flow_app.refresh_blocking(latency_gate=False, rebuild=False)

    err = excinfo.value
    assert err.cause == "out_of_memory"
    assert err.free_mib == 74
    assert err.required_mib == 10 + CONTEXT_RESERVE_MIB + ACTIVATION_HEADROOM_MIB
    assert str(err) == (
        f"E_INSUFFICIENT_VRAM cause=out_of_memory free_mib=74 required_mib={err.required_mib}"
    )
    assert seam.calls == ["cuda"], "the real free-memory seam was consulted once"

    # With the gate enabled, the same preflight must still beat `_latency_gate_probe`
    # (the sentinel raises if the gate is reached first).
    with pytest.raises(InsufficientVramError) as gated:
        flow_app.refresh_blocking(latency_gate=True, rebuild=False)
    assert gated.value.cause == "out_of_memory"
    assert seam.calls == ["cuda", "cuda"]


# --- O1pref/O2 retune (T11b): preferred-format weights + 192/512 -----------
# Weights count ONLY the file(s) transformers loads from the snapshot ROOT,
# in precedence: sharded index > model.safetensors > pytorch_model.bin >
# model-*.safetensors shards > recursive fallback (weight formats only,
# optimizer.pt excluded). Duplicate formats elsewhere NEVER count.


def test_reserve_constants_are_the_o2_values() -> None:
    """Pin the O2 reserve values measured in T11.

    Context reserve 192 (consumed-before-check 58/98/138 MiB);
    activation headroom stays 512 (granite long-doc delta measured +532).
    """
    assert CONTEXT_RESERVE_MIB == 192
    assert ACTIVATION_HEADROOM_MIB == 512


def test_duplicate_formats_never_count_only_preferred_safetensors(tmp_path: Path) -> None:
    """Field shape: safetensors 1060 + pytorch_model.bin 1060 + onnx 1189 → 1060."""
    snapshot = tmp_path / "snapshot"
    _sparse(snapshot / "model.safetensors", 1060)
    _sparse(snapshot / "pytorch_model.bin", 1060)
    _sparse(snapshot / "onnx" / "model.onnx", 1189)
    _sparse(snapshot / "tf_model.h5", 1060)
    assert required_mib(snapshot) == 1060 + 192 + 512  # 1764


def test_sharded_index_sums_unique_shards_named_in_weight_map(tmp_path: Path) -> None:
    """`model.safetensors.index.json` wins: sum the UNIQUE shard files it names."""
    import json

    snapshot = tmp_path / "snapshot"
    _sparse(snapshot / "model-00001-of-00002.safetensors", 600)
    _sparse(snapshot / "model-00002-of-00002.safetensors", 460)
    _sparse(snapshot / "pytorch_model.bin", 999)
    index = {
        "weight_map": {
            "a.weight": "model-00001-of-00002.safetensors",
            "b.weight": "model-00001-of-00002.safetensors",
            "c.weight": "model-00002-of-00002.safetensors",
        }
    }
    (snapshot / "model.safetensors.index.json").write_text(json.dumps(index), encoding="utf-8")
    assert required_mib(snapshot) == 1060 + 192 + 512  # 1764


def test_sharded_index_with_missing_shard_is_unreadable(tmp_path: Path) -> None:
    """A shard named by the index but absent on disk ⇒ None (skip semantics)."""
    import json

    snapshot = tmp_path / "snapshot"
    _sparse(snapshot / "model-00001-of-00002.safetensors", 600)
    (snapshot / "model.safetensors.index.json").write_text(
        json.dumps(
            {"weight_map": {"a": "model-00001-of-00002.safetensors", "b": "gone.safetensors"}}
        ),
        encoding="utf-8",
    )
    with pytest.raises(FileNotFoundError):
        required_mib(snapshot)


def test_sharded_index_rejects_parent_escape_shard_name(tmp_path: Path) -> None:
    """`weight_map` naming `../` ⇒ unreadable; the outside file is never counted."""
    import json

    snapshot = tmp_path / "snapshot"
    snapshot.mkdir()
    outside = tmp_path / "outside.bin"
    outside.write_bytes(b"x" * 1024)
    index = {"weight_map": {"a": "../outside.bin"}}
    (snapshot / "model.safetensors.index.json").write_text(json.dumps(index), encoding="utf-8")

    assert vram._preferred_weight_files(snapshot) is None
    assert vram._snapshot_weights_mib(snapshot) is None
    with pytest.raises(FileNotFoundError):
        required_mib(snapshot)


def test_sharded_index_rejects_absolute_shard_name(tmp_path: Path) -> None:
    """`weight_map` naming an absolute path ⇒ unreadable, the path never inspected."""
    import json

    snapshot = tmp_path / "snapshot"
    snapshot.mkdir()
    index = {"weight_map": {"a": "/etc/passwd"}}
    (snapshot / "model.safetensors.index.json").write_text(json.dumps(index), encoding="utf-8")

    assert vram._preferred_weight_files(snapshot) is None
    assert vram._snapshot_weights_mib(snapshot) is None
    with pytest.raises(FileNotFoundError):
        required_mib(snapshot)


def test_bin_only_snapshot_counts_pytorch_model_bin(tmp_path: Path) -> None:
    """No safetensors at root: `pytorch_model.bin` is the loaded format."""
    snapshot = tmp_path / "snapshot"
    _sparse(snapshot / "pytorch_model.bin", 500)
    _sparse(snapshot / "onnx" / "model.onnx", 700)
    assert required_mib(snapshot) == 500 + 192 + 512


def test_shards_without_index_sum_the_root_glob(tmp_path: Path) -> None:
    """`model-*.safetensors` shards with no index: sum the root glob."""
    snapshot = tmp_path / "snapshot"
    _sparse(snapshot / "model-00001-of-00002.safetensors", 300)
    _sparse(snapshot / "model-00002-of-00002.safetensors", 200)
    _sparse(snapshot / "onnx" / "model.onnx", 900)
    assert required_mib(snapshot) == 500 + 192 + 512


def test_fallback_sums_nested_weight_files_excluding_optimizer_and_onnx(tmp_path: Path) -> None:
    """Last resort: recursive *.safetensors/*.bin/*.pt/*.pth minus optimizer.pt/onnx."""
    snapshot = tmp_path / "snapshot"
    _sparse(snapshot / "sub" / "weights.pt", 100)
    _sparse(snapshot / "sub" / "deep" / "x.bin", 50)
    _sparse(snapshot / "sub" / "optimizer.pt", 999)
    _sparse(snapshot / "onnx" / "model.onnx", 888)
    assert required_mib(snapshot) == 150 + 192 + 512


def test_fallback_with_only_optimizer_pt_is_unreadable(tmp_path: Path) -> None:
    """No preferred/weight file at all (only optimizer.pt) ⇒ None/raises."""
    snapshot = tmp_path / "snapshot"
    _sparse(snapshot / "optimizer.pt", 999)
    with pytest.raises(FileNotFoundError):
        required_mib(snapshot)


def test_mpnet_style_required_is_1764_and_passes_clean_free_1936(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """MPNet-style: 1060 + 192 + 512 = 1764 ≤ clean free 1936 (T10/T11 measured)."""
    snapshot = _snapshot(tmp_path, 1060)
    assert required_mib(snapshot) == 1764
    monkeypatch.setattr(vram, "_mem_get_info", _FakeMem(free_mib=1936))
    check_free_vram(_config(tmp_path), model_path=snapshot)


def test_granite_style_required_is_1298_and_passes_clean_free_1936(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Granite-style: 594 + 192 + 512 = 1298 ≤ clean free 1936."""
    snapshot = tmp_path / "snapshot"
    _sparse(snapshot / "model.safetensors", 594)
    assert required_mib(snapshot) == 1298
    monkeypatch.setattr(vram, "_mem_get_info", _FakeMem(free_mib=1936))
    check_free_vram(_config(tmp_path), model_path=snapshot)


@pytest.mark.parametrize("weights", [1060, 594], ids=["mpnet", "granite"])
def test_retention_free_1250_refuses_both(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, weights: int
) -> None:
    """Parent-held retention (free 1250, T10 step-3b): both refuse; granite by 48."""
    snapshot = tmp_path / "snapshot"
    _sparse(snapshot / "model.safetensors", weights)
    monkeypatch.setattr(vram, "_mem_get_info", _FakeMem(free_mib=1250))
    with pytest.raises(InsufficientVramError) as excinfo:
        check_free_vram(_config(tmp_path), model_path=snapshot)
    assert excinfo.value.required_mib == weights + 192 + 512
    assert excinfo.value.required_mib - excinfo.value.free_mib == (514 if weights == 1060 else 48)
