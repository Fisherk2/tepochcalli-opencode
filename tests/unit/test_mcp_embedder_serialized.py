"""Embed de lectura serializado (F2.2, beta.17/S2): un loop, un vuelo, una carga.

Hoy `local_cut`/`api_cut` ejecutan `asyncio.run(op.embed(...))` por llamada e
hilo: 9 searches en frío = 9 loops e inferencias en carrera, con la primera
carga del modelo sin candado (diagnóstico §2.1, R2). Este test dispara 9
embeds concurrentes por la entrada real de lectura —el corte síncrono que el
lector ejecuta vía `asyncio.to_thread`— con una op falsa que instrumenta
cargas e inferencias activas, y exige: carga única, máximo 1 en vuelo,
resultados intactos.
"""

from __future__ import annotations

import asyncio
import threading
from concurrent.futures import ThreadPoolExecutor

from tepochcalli_mcp import embedder


class _ColdOp:
    """Op falsa: la primera carga tarda (ventana de carrera) y cuenta en vuelo."""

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
            # Ventana de carrera: en frío concurrente, varias llamadas ven
            # `not loaded` a la vez si nadie serializa la primera carga.
            await asyncio.sleep(0.05 if carga_en_curso else 0.01)
            with self._lock:
                self._loaded = True
            return [float(text[1:]), 1.0]
        finally:
            with self._lock:
                self.active -= 1


def test_embedder_serialized_sequential_returns_the_vector() -> None:
    """Regresión secuencial: un embed devuelve el vector y carga una sola vez."""
    op = _ColdOp()
    cut = embedder.local_cut(op)

    assert cut("q7") == [7.0, 1.0]
    assert op.loads == 1
    assert op.max_active == 1


def test_embedder_serialized_concurrent_cold_embeds_run_one_at_a_time() -> None:
    """RED F2.2: 9 embeds en frío concurrentes ⇒ 1 carga, máx. 1 en vuelo."""
    op = _ColdOp()
    cut = embedder.local_cut(op)
    barrier = threading.Barrier(9)

    def _worker(i: int) -> list[float]:
        barrier.wait()  # salida simultánea: los 9 entran en frío a la vez
        return cut(f"q{i}")

    with ThreadPoolExecutor(max_workers=9) as pool:
        results = list(pool.map(_worker, range(9)))

    assert sorted(results) == [[float(i), 1.0] for i in range(9)]
    assert op.loads == 1, "la primera carga debe ocurrir una sola vez, bajo candado"
    assert op.max_active == 1, "un solo embed en vuelo (sin inferencias en carrera)"
