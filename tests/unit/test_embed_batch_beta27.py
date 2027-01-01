"""Beta.27 S2a+S2b: local-CUDA embedding window, OOM down-shift, CUBLAS cause.

Field evidence (beta.26 Item 4): three large PDFs failed `embed_failed` OOM on
a 2 GiB GTX 1050 — 64-windows across up to 4 concurrent documents — and the
335-page `CUBLAS_STATUS_ALLOC_FAILED` failure travelled with `cause=null`.

New `*_beta27.py` file (phase convention): the closest suites pin the beta.20
64-window default (`test_batch_embed_beta20.py`, at the 500-line band) and the
beta.19 breaker/provider-cause vocabulary (`test_embed_breaker_beta19.py`);
the beta.27 gate pattern `embed_batch` matches this filename and no existing
one. No real GPU/network: fake embedders + a fake cache-release seam.
"""

from __future__ import annotations

import asyncio
import hashlib
import sys
import types

import numpy as np
import pytest
from numpy.typing import NDArray
from tepochcalli_flow import app_chunks, embed_batch
from tepochcalli_flow.config import provider_cause_token, vram_cause_from_text
from tepochcalli_flow.embed_batch import (
    EMBED_BATCH_SIZE,
    LOCAL_CUDA_EMBED_WINDOW,
    embed_texts,
    embed_window_size,
    is_local_cuda,
    max_inflight_for,
)
from tepochcalli_mcp import refresh_child

_CUBLAS_MESSAGE = "CUDA error: CUBLAS_STATUS_ALLOC_FAILED when calling cublasGemmEx"


class OutOfMemoryError(Exception):
    """Fake torch class name (pinned torch stub: `torch._C.OutOfMemoryError`)."""


def _vector_for(text: str) -> NDArray[np.float32]:
    """Deterministic dims-4 vector derived from the text."""
    digest = hashlib.sha256(text.encode("utf-8")).digest()
    return np.asarray([byte / 255.0 for byte in digest[:4]], dtype=np.float32)


def _capture_embed_phase_error(inner: BaseException) -> app_chunks._EmbedPhaseError:
    """Wrap `inner` exactly as the embed segment does and capture the wrapper."""
    with pytest.raises(app_chunks._EmbedPhaseError) as caught:
        try:
            raise inner
        except Exception as exc:
            raise app_chunks._EmbedPhaseError("embed phase failed") from exc
    return caught.value


def test_local_cuda_window_is_8_and_api_window_stays_64() -> None:
    """S2a policy: local+cuda* ⇒ 8; litellm/local-CPU/none ⇒ 64 (unchanged)."""
    assert LOCAL_CUDA_EMBED_WINDOW == 8
    assert EMBED_BATCH_SIZE == 64
    assert embed_window_size("local", "cuda") == 8
    assert embed_window_size("local", "cuda:0") == 8
    assert embed_window_size("litellm", "cuda") == 64
    assert embed_window_size("litellm", "cpu") == 64
    assert embed_window_size("local", "cpu") == 64
    assert embed_window_size("none", "cpu") == 64
    assert is_local_cuda("local", "cuda:1") is True
    assert is_local_cuda("litellm", "cuda") is False
    assert is_local_cuda("local", "mps") is False


def test_max_inflight_is_1_for_local_cuda_and_unchanged_otherwise() -> None:
    """S2a composition: one document in flight on local CUDA; API keeps 4."""
    assert max_inflight_for("local", "cuda") == 1
    assert max_inflight_for("local", "cuda:0") == 1
    assert max_inflight_for("litellm", "cpu") == 4
    assert max_inflight_for("local", "cpu") == 4
    assert max_inflight_for("none", "cpu") == 4


def test_oom_at_window_8_downshifts_to_4_preserving_order(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """OOM above concurrency 4: release cache, halve 8→4, retry, order kept."""
    snapshots: list[int] = []
    inflight = 0
    releases: list[str] = []

    async def _embed(text: str) -> NDArray[np.float32]:
        nonlocal inflight
        inflight += 1
        snapshots.append(inflight)
        entered = inflight
        await asyncio.sleep(0)
        inflight -= 1
        if entered > 4:
            raise OutOfMemoryError("CUDA out of memory. Tried to allocate 512 MiB")
        return _vector_for(text)

    monkeypatch.setattr(embed_batch, "_release_cuda_cache", lambda: releases.append("x"))
    texts = [f"chunk-{index}" for index in range(20)]

    vectors = asyncio.run(
        embed_texts(texts, _embed, window=LOCAL_CUDA_EMBED_WINDOW, downshift=True)
    )

    assert releases, "empty_cache must run between the OOM and the retry"
    assert max(snapshots[:8]) == 8, "the first attempt ran the full window of 8"
    assert max(snapshots[8:]) == 4, "after the down-shift no window exceeds 4"
    assert len(vectors) == len(texts)
    for vector, text in zip(vectors, texts, strict=True):
        assert vector.tolist() == _vector_for(text).tolist(), "chunk order preserved"


def test_leaf_window_1_oom_propagates_classified_out_of_memory(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Always-OOM: 8→4→2→1 with a release between attempts, then classified raise."""
    releases: list[str] = []
    calls = 0

    async def _embed(text: str) -> NDArray[np.float32]:
        nonlocal calls
        calls += 1
        raise RuntimeError(_CUBLAS_MESSAGE)

    monkeypatch.setattr(embed_batch, "_release_cuda_cache", lambda: releases.append("x"))

    with pytest.raises(RuntimeError, match="CUBLAS_STATUS_ALLOC_FAILED") as caught:
        asyncio.run(embed_texts(["only"], _embed, window=LOCAL_CUDA_EMBED_WINDOW, downshift=True))

    assert provider_cause_token(caught.value) == "out_of_memory"
    wrapped = _capture_embed_phase_error(caught.value)
    assert wrapped.cause_token == "out_of_memory"
    assert len(releases) == 0, "a leaf-1 window has nothing to halve: no retry"

    # Multi-text always-OOM: attempts at 8, 4, 2, 1 ⇒ exactly 3 releases.
    releases.clear()
    calls = 0
    with pytest.raises(RuntimeError, match="CUBLAS_STATUS_ALLOC_FAILED"):
        asyncio.run(embed_texts([f"t{i}" for i in range(8)], _embed, window=8, downshift=True))
    assert len(releases) == 3, f"8->4->2->1 releases between attempts, got {len(releases)}"
    assert calls == 8 + 4 + 2 + 1, "each halved attempt re-runs the same chunks"


def test_non_oom_failure_does_not_downshift_or_release(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Unclassified failure: first window raises at once (beta.20 G5 semantics)."""
    releases: list[str] = []
    calls: list[str] = []

    async def _embed(text: str) -> NDArray[np.float32]:
        calls.append(text)
        raise RuntimeError("transport boom")

    monkeypatch.setattr(embed_batch, "_release_cuda_cache", lambda: releases.append("x"))

    with pytest.raises(RuntimeError, match="transport boom"):
        asyncio.run(embed_texts([f"t{i}" for i in range(20)], _embed, window=8, downshift=True))

    assert sorted(calls) == [f"t{i}" for i in range(8)], "only the first window ran"
    assert releases == [], "no OOM ⇒ no cache release, no retry"


def test_window_8_without_downshift_does_not_retry_or_release(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """RD-03: down-shift is explicit; `window=8` alone never retries."""
    releases: list[str] = []
    calls: list[str] = []

    async def _embed(text: str) -> NDArray[np.float32]:
        calls.append(text)
        raise OutOfMemoryError("CUDA out of memory. Tried to allocate 512 MiB")

    monkeypatch.setattr(embed_batch, "_release_cuda_cache", lambda: releases.append("x"))

    with pytest.raises(OutOfMemoryError):
        asyncio.run(embed_texts([f"t{i}" for i in range(8)], _embed, window=8))

    assert len(calls) == 8 and releases == [], "no down-shift ⇒ one attempt, no cache release"


def test_cublas_message_classifies_out_of_memory() -> None:
    """S2b: the field RuntimeError text classifies the closed token (no new token)."""
    assert provider_cause_token(RuntimeError(_CUBLAS_MESSAGE)) == "out_of_memory"
    assert provider_cause_token(RuntimeError(_CUBLAS_MESSAGE.lower())) == "out_of_memory"
    wrapped = _capture_embed_phase_error(RuntimeError(_CUBLAS_MESSAGE))
    assert wrapped.cause_token == "out_of_memory"
    # The closed vocabulary did not grow: still exactly these wire tokens.
    assert provider_cause_token(OutOfMemoryError("allocation failed")) == "out_of_memory"


def test_vram_cause_from_text_oom_first_then_device() -> None:
    """R5: the shared text classifier keeps OOM precedence and the closed tokens."""
    assert vram_cause_from_text("CUDA out of memory. Tried to allocate 512 MiB") == "out_of_memory"
    assert vram_cause_from_text(f"RuntimeError: {_CUBLAS_MESSAGE}") == "out_of_memory"
    assert vram_cause_from_text("CUDA error: no CUDA device available") == "device_unavailable"
    assert vram_cause_from_text("CUDA out of memory / no CUDA device") == "out_of_memory"
    assert vram_cause_from_text("boom something") is None


def test_child_cause_token_reads_cublas_line() -> None:
    """S2b parent side: a CUBLAS `Discarded` line tokenises `out_of_memory`."""
    line = (
        "Discarded 00-resources/335-pages.pdf: embed_failed — cause=out_of_memory — "
        f"RuntimeError: {_CUBLAS_MESSAGE}"
    )
    assert refresh_child.child_cause_token(line) == "out_of_memory"


def test_embed_failed_cause_token_survives_scrub_with_long_inner_message() -> None:
    """EV-02: the `cause=` token leads the line, so the ≤300 scrub keeps it."""
    line = (
        "Discarded 00-resources/large.pdf: embed_failed — cause=out_of_memory — "
        f"RuntimeError: {'x' * 400}"
    )
    scrubbed = refresh_child._first_embed_failed_cause(line, secret=None)
    assert scrubbed is not None and len(scrubbed) <= 300
    assert refresh_child.child_cause_token(scrubbed) == "out_of_memory"


def test_embed_failed_cause_prefers_first_classified_line() -> None:
    """S2b precedence: an earlier unclassified line does not mask a classified one."""
    stderr = "\n".join(
        [
            "Discarded 00-resources/a.pdf: embed_failed — cause=unclassified — "
            "RuntimeError: boom something",
            "Discarded 00-resources/335-pages.pdf: embed_failed — cause=out_of_memory — "
            f"RuntimeError: {_CUBLAS_MESSAGE}",
            "Discarded 00-resources/b.pdf: embed_failed — cause=out_of_memory — "
            "RuntimeError: CUDA out of memory",
        ]
    )

    cause_line = refresh_child._first_embed_failed_cause(stderr, secret=None)

    assert cause_line is not None
    assert "335-pages.pdf" in cause_line, "first CLASSIFIED line wins over the first line"
    assert refresh_child.child_cause_token(cause_line) == "out_of_memory"


def test_oom_at_api_window_64_propagates_without_downshift(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """D-4 fidelity: API/CPU window (64) keeps NO down-shift — one attempt only.

    An OOM-classified failure at window 64 propagates exactly as before S2:
    no cache release, no halving retries, no later windows.
    """
    releases: list[str] = []
    calls: list[str] = []

    async def _embed(text: str) -> NDArray[np.float32]:
        calls.append(text)
        raise OutOfMemoryError("CUDA out of memory. Tried to allocate 512 MiB")

    monkeypatch.setattr(embed_batch, "_release_cuda_cache", lambda: releases.append("x"))

    with pytest.raises(OutOfMemoryError) as caught:
        asyncio.run(embed_texts([f"t{i}" for i in range(70)], _embed, window=EMBED_BATCH_SIZE))

    assert provider_cause_token(caught.value) == "out_of_memory"
    assert len(calls) == EMBED_BATCH_SIZE and set(calls) == {
        f"t{i}" for i in range(EMBED_BATCH_SIZE)
    }, "exactly the first 64-window, once: no retries, no later windows"
    assert releases == [], "no local-CUDA down-shift ⇒ no empty_cache call"


def test_embed_failed_cause_falls_back_to_first_line_when_none_classifies() -> None:
    """S2b guard: with no classified line the historical first line still rules."""
    stderr = "\n".join(
        [
            "Discarded 00-resources/a.pdf: embed_failed — cause=unclassified — "
            "RuntimeError: boom one",
            "Discarded 00-resources/b.pdf: embed_failed — cause=unclassified — "
            "RuntimeError: boom two",
        ]
    )
    cause_line = refresh_child._first_embed_failed_cause(stderr, secret=None)
    assert cause_line is not None and "a.pdf" in cause_line
    assert refresh_child.child_cause_token(cause_line) is None
    assert refresh_child._first_embed_failed_cause("nothing here", secret=None) is None


def test_release_cuda_cache_calls_empty_cache_when_cuda_is_available(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Gap 3: the real `_release_cuda_cache` empties the CUDA cache when available."""
    calls: list[str] = []
    fake_torch = types.SimpleNamespace(
        cuda=types.SimpleNamespace(
            is_available=lambda: True,
            empty_cache=lambda: calls.append("empty_cache"),
        )
    )
    monkeypatch.setitem(sys.modules, "torch", fake_torch)

    embed_batch._release_cuda_cache()

    assert calls == ["empty_cache"]


def test_release_cuda_cache_skips_empty_cache_when_cuda_is_unavailable(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Gap 3: the real `_release_cuda_cache` never calls `empty_cache()` without CUDA."""
    calls: list[str] = []
    fake_torch = types.SimpleNamespace(
        cuda=types.SimpleNamespace(
            is_available=lambda: False,
            empty_cache=lambda: calls.append("empty_cache"),
        )
    )
    monkeypatch.setitem(sys.modules, "torch", fake_torch)

    embed_batch._release_cuda_cache()

    assert calls == []


def test_release_cuda_cache_swallows_torch_import_failure(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Gap 3: a failed `torch` import is swallowed so it never masks the OOM retry."""
    monkeypatch.setitem(sys.modules, "torch", None)

    embed_batch._release_cuda_cache()
