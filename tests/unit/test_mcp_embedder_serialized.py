"""Serialized read embed (F2.2, beta.17/S2): one loop, one flight, one load.

Today `local_cut`/`api_cut` run `asyncio.run(op.embed(...))` per call and
thread: 9 cold searches = 9 loops and racing inferences, with the first
model load unguarded (diagnostics §2.1, R2). This test fires 9
concurrent embeds through the real read entry —the synchronous cut the
reader runs via `asyncio.to_thread`— with a fake op instrumenting loads
and active inferences, and demands: single load, maximum 1 in flight,
intact results.
"""

from __future__ import annotations

import asyncio
import threading
from concurrent.futures import ThreadPoolExecutor

from tepochcalli_mcp import embedder


class _ColdOp:
    """Fake op: the first load is slow (race window) and it counts in-flight calls."""

    def __init__(self) -> None:
        self._lock = threading.Lock()
        self._loaded = False
        self.loads = 0
        self.active = 0
        self.max_active = 0

    async def embed(self, text: str) -> object:
        with self._lock:
            self.active += 1
            self.max_active = max(self.max_active, self.active)
            carga_en_curso = not self._loaded
            if carga_en_curso:
                self.loads += 1
        try:
            # Race window: under concurrent cold starts, several calls see
            # `not loaded` at once if nobody serializes the first load.
            await asyncio.sleep(0.05 if carga_en_curso else 0.01)
            with self._lock:
                self._loaded = True
            return [float(text[1:]), 1.0]
        finally:
            with self._lock:
                self.active -= 1


def test_embedder_serialized_sequential_returns_the_vector() -> None:
    """Sequential regression: one embed returns the vector and loads exactly once."""
    op = _ColdOp()
    cut = embedder.local_cut(op)

    assert cut("q7") == [7.0, 1.0]
    assert op.loads == 1
    assert op.max_active == 1


def test_embedder_serialized_concurrent_cold_embeds_run_one_at_a_time() -> None:
    """RED F2.2: 9 concurrent cold embeds ⇒ 1 load, max. 1 in flight."""
    op = _ColdOp()
    cut = embedder.local_cut(op)
    barrier = threading.Barrier(9)

    def _worker(i: int) -> list[float]:
        barrier.wait()  # simultaneous exit: all 9 enter cold at once
        return cut(f"q{i}")

    with ThreadPoolExecutor(max_workers=9) as pool:
        results = list(pool.map(_worker, range(9)))

    assert sorted(results) == [[float(i), 1.0] for i in range(9)]
    assert op.loads == 1, "the first load must happen exactly once, under a lock"
    assert op.max_active == 1, "a single embed in flight (no racing inferences)"
