"""Batched embeddings on write (FZ-2 beta.20): windows over the op's batcher.

The internal batcher of `cocoindex 1.4.0` groups concurrent `embed()` calls
(`@coco.fn.as_async(batching=True, max_batch_size=64)` in
`ops/litellm.py:530` and `ops/sentence_transformers.py:122`); the public
constructor does not expose that size. Launching in windows of that size keeps one
single in-flight batch per document and preserves chunk order.
"""

from __future__ import annotations

import asyncio
from collections.abc import Awaitable, Callable, Sequence
from typing import Final

import numpy as np
from numpy.typing import NDArray

EMBED_BATCH_SIZE: Final = 64
"""Effective batch size of the op's internal batcher (`ops/litellm.py:530`)."""

Embed = Callable[[str], Awaitable[NDArray[np.float32]]]


async def embed_texts(texts: Sequence[str], embed: Embed) -> list[NDArray[np.float32]]:
    """Embeds `texts` in `EMBED_BATCH_SIZE` windows and harvests in order.

    Each window is launched with `asyncio.gather(..., return_exceptions=True)` and
    awaited entirely before the next: one in-flight op batch per
    document. If any call in the window failed, all are awaited and the
    first in window order is raised — no hanging tasks and no
    later windows.
    """
    vectors: list[NDArray[np.float32]] = []
    for start in range(0, len(texts), EMBED_BATCH_SIZE):
        window = texts[start : start + EMBED_BATCH_SIZE]
        results = await asyncio.gather(*(embed(text) for text in window), return_exceptions=True)
        for result in results:
            if isinstance(result, BaseException):
                raise result
            vectors.append(result)
    return vectors
