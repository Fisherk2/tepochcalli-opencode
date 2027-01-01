"""FP16 local embedder op (T11b/A4b, CP-B26-6 adoption).

`[embedding] precision = "fp16"` on a `cuda*` device loads the local
model at half precision **at load time** — T11 measured MPNet load
allocation 545 MiB (vs 1069 MiB FP32, no `half()` transient) with an
n=8 cosine proxy of 1.0 vs FP32. The pinned CocoIndex op
(`cocoindex 1.4.0` `ops/sentence_transformers.py:80-119`) accepts only
`device`/`trust_remote_code` — no dtype kwarg — so this custom op
exists as the single FP16 seam.

Protocol (traced consumers, mirrored exactly by inheritance): the flow
write path calls `async embed(text)` per chunk (`app_chunks` via
`embed_batch.embed_texts`, gathered in the provider window
(`embed_window_size`: 8 local-CUDA / 64 otherwise)), the rebuild
preflight awaits `embed(CONTROL_PHRASE)`, and the engine resolves the
LanceDB schema through `__coco_vector_schema__`/`dimension()` and
change detection through `__coco_memo_key__` — all inherited unchanged
from `SentenceTransformerEmbedder`, decorators included (batched
`_embed` with `RetryWithSmallerBatch` on OOM, memoized `embed`).
ONLY the lazy model load differs: it forwards
`model_kwargs={"torch_dtype": torch.float16}` to
`sentence_transformers.SentenceTransformer` — the form pinned ST 6.3.0
documents for `model_kwargs` (`base/model.py`: `torch_dtype` "Can be
`torch.float16`, …") and T11 verified resident-F16 at load.

The constructor stays inert (no load, no torch import) exactly like
the base op: loading happens lazily in `_get_model()`, thread-safe.
`precision="fp16"` on a non-CUDA device never reaches this class —
the builders keep the plain CocoIndex op there (measured evidence is
CUDA-only).
"""

from __future__ import annotations

from typing import TYPE_CHECKING

from cocoindex.ops.sentence_transformers import SentenceTransformerEmbedder

if TYPE_CHECKING:
    from sentence_transformers import SentenceTransformer


class Fp16SentenceTransformerEmbedder(SentenceTransformerEmbedder):
    """CocoIndex ST op loading weights as FP16 at load time (CUDA only).

    Same constructor as the base op (`model_name_or_path`, `device`,
    `trust_remote_code`); the memo key gains a `"float16"` component so
    a precision flip is a detected change, not a silent reuse.
    """

    def _get_model(self) -> SentenceTransformer:
        """Lazy-load like the base op, with `torch_dtype=torch.float16` forwarded."""
        if self._model is None:
            with self._lock:
                if self._model is None:
                    import torch
                    from sentence_transformers import SentenceTransformer

                    self._model = SentenceTransformer(
                        self._model_name_or_path,
                        device=self._device,
                        trust_remote_code=self._trust_remote_code,
                        model_kwargs={"torch_dtype": torch.float16},
                    )
        return self._model

    def __coco_memo_key__(self) -> object:
        """Return the base memo key plus the precision marker (change detection)."""
        return (self._model_name_or_path, self._device, self._trust_remote_code, "float16")
