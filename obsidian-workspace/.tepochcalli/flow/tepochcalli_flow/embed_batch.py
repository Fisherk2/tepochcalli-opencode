"""Batched embeddings on write (FZ-2 beta.20): windows over the op's batcher.

The internal batcher of `cocoindex 1.4.0` groups concurrent `embed()` calls
(`@coco.fn.as_async(batching=True, max_batch_size=64)` in
`ops/litellm.py:530` and `ops/sentence_transformers.py:122`); the public
constructor does not expose that size. Launching in windows of that size keeps one
single in-flight batch per document and preserves chunk order.

Beta.27 (S2a, plan D-4): the local-CUDA path launches in a window of 8 instead
(beta.26 Item 4 field evidence: 64-windows across up to 4 documents OOMed on a
2 GiB GTX 1050) and a device OOM inside a window releases the CUDA cache and
halves the window (8→4→2→1), retrying the same chunks. The API path keeps 64.
"""

from __future__ import annotations

import asyncio
import contextlib
from collections.abc import Awaitable, Callable, Sequence
from typing import Final

import numpy as np
from numpy.typing import NDArray

from .config import provider_cause_token

EMBED_BATCH_SIZE: Final = 64
"""Effective batch size of the op's internal batcher (`ops/litellm.py:530`)."""

LOCAL_CUDA_EMBED_WINDOW: Final = 8
"""Window for `provider=local` on `cuda*` (beta.27 D-4): 64 OOMed on the 2 GiB
GTX 1050 field card (beta.26 Item 4); 8 is the unmeasured-but-guarded starting
point — the OOM down-shift below is the standing guarantee (S2c deferred)."""

_LOCAL_MAX_INFLIGHT: Final = 1
"""Documents in flight for the local-CUDA path (one core at a time)."""

_DEFAULT_MAX_INFLIGHT: Final = 4
"""Matches the `_seal_consuming_cores` default for every other provider."""

Embed = Callable[[str], Awaitable[NDArray[np.float32]]]


def is_local_cuda(provider: str, device: str) -> bool:
    """`provider=local` on a `cuda*` device (ROCm persists `cuda` too, ADR-028)."""
    return provider == "local" and device.startswith("cuda")


def embed_window_size(provider: str, device: str) -> int:
    """Launch window per provider/device: 8 local-CUDA, 64 otherwise (API/CPU)."""
    return LOCAL_CUDA_EMBED_WINDOW if is_local_cuda(provider, device) else EMBED_BATCH_SIZE


def max_inflight_for(provider: str, device: str) -> int:
    """Concurrent document cores: 1 on local-CUDA, the historical 4 elsewhere."""
    return _LOCAL_MAX_INFLIGHT if is_local_cuda(provider, device) else _DEFAULT_MAX_INFLIGHT


def _release_cuda_cache() -> None:
    """Best-effort `torch.cuda.empty_cache()` (lazy torch seam, like `vram.py`).

    Releases only unused cached blocks (PyTorch CUDA memory notes), guarded by
    `torch.cuda.is_available()`; any failure is swallowed so a cache release
    never masks the OOM retry it precedes. Tests monkeypatch this seam.
    """
    with contextlib.suppress(Exception):
        import torch

        cuda = getattr(torch, "cuda", None)
        is_available = getattr(cuda, "is_available", None)
        empty_cache = getattr(cuda, "empty_cache", None)
        if callable(is_available) and callable(empty_cache) and is_available():
            empty_cache()


async def embed_texts(
    texts: Sequence[str], embed: Embed, *, window: int = EMBED_BATCH_SIZE
) -> list[NDArray[np.float32]]:
    """Embeds `texts` in `window`-sized windows and harvests in order.

    Each window is launched with `asyncio.gather(..., return_exceptions=True)` and
    awaited entirely before the next: one in-flight op batch per
    document. If any call in the window failed, all are awaited and the
    first in window order is raised — no hanging tasks and no
    later windows.

    Beta.27 down-shift (D-4, local-CUDA only): when that first failure
    classifies `out_of_memory` (closed token, `provider_cause_token`) and the
    effective window is above 1, the CUDA cache is released and the SAME
    chunks are retried at half the window (8→4→2→1); the shrunk window then
    persists for the rest of the document and output order is unchanged. A
    leaf window of 1 that still OOMs raises it (the caller wraps it as
    `embed_failed` + `out_of_memory`); non-OOM failures keep the
    raise-first-in-window semantics above. The down-shift is gated to the
    initial window being `LOCAL_CUDA_EMBED_WINDOW` — the only value
    `embed_window_size` emits for `provider=local` on `cuda*` — so the API/CPU
    path (window 64) propagates every failure exactly as before beta.27:
    no cache release, no retries (D-4: API keeps 64 with no down-shift).
    """
    vectors: list[NDArray[np.float32]] = []
    downshift = window == LOCAL_CUDA_EMBED_WINDOW
    size = max(1, window)
    pos = 0
    while pos < len(texts):
        window_texts = texts[pos : pos + size]
        results = await asyncio.gather(
            *(embed(text) for text in window_texts), return_exceptions=True
        )
        failure = next((r for r in results if isinstance(r, BaseException)), None)
        if failure is not None:
            if (
                downshift
                and len(window_texts) > 1
                and provider_cause_token(failure) == "out_of_memory"
            ):
                _release_cuda_cache()
                size = max(1, len(window_texts) // 2)
                continue
            raise failure
        for result in results:
            if not isinstance(result, BaseException):
                vectors.append(result)
        pos += size
    return vectors
