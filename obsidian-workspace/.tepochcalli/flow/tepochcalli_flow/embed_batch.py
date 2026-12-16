"""Embeddings por lotes en la escritura (FZ-2 beta.20): ventanas sobre el batcher de la op.

El batcher interno de `cocoindex 1.4.0` agrupa las llamadas concurrentes de
`embed()` (`@coco.fn.as_async(batching=True, max_batch_size=64)` en
`ops/litellm.py:530` y `ops/sentence_transformers.py:122`); el constructor
público no expone ese tamaño. Lanzar en ventanas de ese tamaño mantiene un
solo lote en vuelo por documento y conserva el orden de chunks.
"""

from __future__ import annotations

import asyncio
from collections.abc import Awaitable, Callable, Sequence
from typing import Final

import numpy as np
from numpy.typing import NDArray

EMBED_BATCH_SIZE: Final = 64
"""Tamaño de lote efectivo del batcher interno de la op (`ops/litellm.py:530`)."""

Embed = Callable[[str], Awaitable[NDArray[np.float32]]]


async def embed_texts(texts: Sequence[str], embed: Embed) -> list[NDArray[np.float32]]:
    """Embebe `texts` en ventanas de `EMBED_BATCH_SIZE` y cosecha en orden.

    Cada ventana se lanza con `asyncio.gather(..., return_exceptions=True)` y se
    espera entera antes de la siguiente: un lote de la op en vuelo por
    documento. Si alguna llamada de la ventana falló, se esperan todas y se
    lanza la primera en el orden de la ventana — sin tareas colgadas ni
    ventanas posteriores.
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
