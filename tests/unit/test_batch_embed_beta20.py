"""FZ-2 beta.20: embeddings por lotes en la escritura sobre el batcher de la op.

* Golden secuencial-vs-batched: `_extract_and_embed` con la op REAL
  `LiteLLMEmbedder` (cocoindex 1.4.0) y `litellm.aembedding` monkeypatcheado
  (transporte fake determinista, sin red ni clave real) sobre 150 chunks:
  payloads, orden y digest idénticos a la referencia secuencial; cada input
  del transporte ≤ 64 (el pin corre inline la 1.ª llamada de cada ventana y
  agrupa el resto: 2 requests por ventana de 64) y concurrencia máxima
  observada = 1 (ventanas serializadas).
* Fallo del transporte en la primera ventana ⇒ un solo `_EmbedPhaseError`
  para el documento, sin lanzar ventanas posteriores ni dejar tareas colgadas;
  en el engine real un documento fallido cuenta UN fallo del breaker (W=3).
* Camino local: `embed_texts` con un embedder fake conserva orden y resultado.
"""

from __future__ import annotations

import asyncio
import hashlib
import json
import os
import subprocess
import sys
from collections.abc import Iterator
from pathlib import Path
from types import SimpleNamespace

import numpy as np
import pytest
from numpy.typing import NDArray
from tepochcalli_flow import app_chunks, parsers
from tepochcalli_flow.config import Config
from tepochcalli_flow.embed_batch import EMBED_BATCH_SIZE, embed_texts
from tepochcalli_flow.models import EMBEDDER, ROOT_KEY
from tepochcalli_flow.parsers import DocumentChunk

LLM_MODULES = frozenset({"litellm", "openai", "anthropic"})
"""Módulos LLM que el transporte fake carga: se limpian tras cada test."""

_DIMS = 4
_CHUNK_COUNT = 150
"""Más de 2 lotes de 64: ejercita ventanas completas y una parcial."""


@pytest.fixture(autouse=True)
def _scrub_llm_modules() -> Iterator[None]:
    """Restituye la sesión sin módulos LLM tras cada test (patrón beta.19)."""
    yield
    for name in [n for n in list(sys.modules) if n.split(".")[0] in LLM_MODULES]:
        del sys.modules[name]


def _vector_for(text: str) -> list[float]:
    """Vector determinista derivado del texto (dims fijas, valores 0..1)."""
    digest = hashlib.sha256(text.encode("utf-8")).digest()
    return [byte / 255.0 for byte in digest[:_DIMS]]


def _chunks(count: int) -> list[DocumentChunk]:
    """Chunks sintéticos con texto único y campos de cita variados."""
    chunks: list[DocumentChunk] = []
    for index in range(count):
        text = f"chunk-{index:03d} texto unico del golden beta20"
        chunks.append(
            DocumentChunk(
                source_path="nota.md",
                doc_kind="md",
                heading=f"Heading {index % 7}" if index % 3 == 0 else None,
                char_start=index * 100,
                char_end=index * 100 + len(text),
                text=text,
                model="openai/text-embedding-3-small",
            )
        )
    return chunks


class _FakeTransport:
    """Transporte `litellm.aembedding` fake: cuenta llamadas y concurrencia."""

    def __init__(self, *, fail: Exception | None = None, delay: float = 0.005) -> None:
        self.calls: list[list[str]] = []
        self.inflight = 0
        self.max_inflight = 0
        self._fail = fail
        self._delay = delay

    async def __call__(self, *, model: str, input: list[str], **kwargs: object) -> SimpleNamespace:
        """Devuelve vectores alineados con `index` o falla si está programado."""
        self.calls.append(list(input))
        self.inflight += 1
        self.max_inflight = max(self.max_inflight, self.inflight)
        try:
            await asyncio.sleep(self._delay)
            if self._fail is not None:
                raise self._fail
            data = [
                {"index": index, "embedding": _vector_for(text)} for index, text in enumerate(input)
            ]
            return SimpleNamespace(data=data)
        finally:
            self.inflight -= 1


def _make_real_embedder(monkeypatch: pytest.MonkeyPatch, transport: _FakeTransport) -> object:
    """Construye la op REAL de LiteLLM con el transporte fake monkeypatcheado."""
    from cocoindex.ops import litellm as op_litellm
    from cocoindex.ops.litellm import LiteLLMEmbedder

    monkeypatch.setattr(op_litellm.litellm, "aembedding", transport)
    return LiteLLMEmbedder("openai/text-embedding-3-small", api_key="sk-fake-beta20", timeout=30)


def _install_core_stubs(
    monkeypatch: pytest.MonkeyPatch,
    tmp_path: Path,
    embedder: object,
    chunks: list[DocumentChunk],
) -> Path:
    """Sustituye contexto coco, extracción y chunking para aislar el núcleo."""
    file_path = tmp_path / "nota.md"

    def _use_context(key: object) -> object:
        if key is ROOT_KEY:
            return tmp_path
        if key is EMBEDDER:
            return embedder
        raise AssertionError(f"clave de contexto inesperada: {key!r}")

    class _Extract:
        async def as_async(self, _path: Path, **_kwargs: object) -> str:
            return "texto extraido"

    monkeypatch.setattr(app_chunks.coco, "use_context", _use_context)
    monkeypatch.setattr(app_chunks, "extract_text", _Extract())
    monkeypatch.setattr(app_chunks, "chunk_document", lambda _text, _source, *, config=None: chunks)
    return file_path


def _expected_result(chunks: list[DocumentChunk]) -> list[app_chunks._ChunkPayload]:
    """Payloads de la implementación secuencial de referencia, en orden."""
    expected: list[app_chunks._ChunkPayload] = []
    for chunk in chunks:
        vector = np.asarray(_vector_for(chunk.text), dtype=np.float32)
        expected.append(
            app_chunks._ChunkPayload(
                text=chunk.text,
                heading=chunk.heading,
                char_start=chunk.char_start,
                char_end=chunk.char_end,
                doc_kind=str(chunk.doc_kind),
                model=chunk.model,
                vector=[float(value) for value in vector.tolist()],
                vector_dtype=str(vector.dtype),
            )
        )
    return expected


def _expected_digest(chunks: list[DocumentChunk]) -> str:
    """Digest incremental de referencia calculado sobre chunks y vectores en orden."""
    digest = hashlib.sha256()
    for chunk in chunks:
        vector = np.asarray(_vector_for(chunk.text), dtype=np.float32)
        digest.update(chunk.text.encode("utf-8"))
        digest.update(str(chunk.char_start).encode())
        digest.update(str(chunk.char_end).encode())
        digest.update((chunk.heading or "").encode("utf-8"))
        digest.update(np.asarray(vector).tobytes())
    return digest.hexdigest()


def test_golden_batched_matches_sequential_with_real_op(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """150 chunks por la op real: payloads, orden y digest == referencia secuencial."""
    chunks = _chunks(_CHUNK_COUNT)
    transport = _FakeTransport()
    embedder = _make_real_embedder(monkeypatch, transport)
    file_path = _install_core_stubs(monkeypatch, tmp_path, embedder, chunks)

    result = asyncio.run(app_chunks._extract_and_embed("", file_path, Config(models_dir=tmp_path)))

    expected = _expected_result(chunks)
    assert result.digest == _expected_digest(chunks)
    assert result.payloads == tuple(expected)
    assert [payload.text for payload in result.payloads] == [chunk.text for chunk in chunks]
    # Pin 1.4.0: la primera llamada de una ventana corre inline (lote de 1) y el
    # resto se agrupa hasta 64 cuando termina — 2 requests por ventana, en orden.
    call_sizes = [len(call) for call in transport.calls]
    assert call_sizes == [1, 63, 1, 63, 1, 21]
    assert all(size <= EMBED_BATCH_SIZE for size in call_sizes)
    assert sorted(text for call in transport.calls for text in call) == sorted(
        chunk.text for chunk in chunks
    )
    assert transport.max_inflight == 1, "ventanas serializadas: un lote en vuelo por doc"


def test_transport_failure_stops_before_next_window_and_leaves_no_tasks(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Fallo en la primera ventana ⇒ `_EmbedPhaseError`, sin ventanas posteriores ni fugas."""
    chunks = _chunks(_CHUNK_COUNT)
    transport = _FakeTransport(fail=RuntimeError("transport boom"))
    embedder = _make_real_embedder(monkeypatch, transport)
    file_path = _install_core_stubs(monkeypatch, tmp_path, embedder, chunks)

    async def _run() -> list[asyncio.Task[object]]:
        try:
            await app_chunks._extract_and_embed("", file_path, Config(models_dir=tmp_path))
        except app_chunks._EmbedPhaseError as exc:
            assert isinstance(exc.__cause__, RuntimeError)
            assert "transport boom" in str(exc.__cause__)
        else:
            raise AssertionError("el documento debía fallar en la fase embed")
        current = asyncio.current_task()
        return [task for task in asyncio.all_tasks() if task is not current]

    remaining = asyncio.run(_run())

    assert not remaining, "sin tareas huérfanas tras consumir la ventana fallida"
    sent = {text for call in transport.calls for text in call}
    assert sent == {chunk.text for chunk in chunks[:EMBED_BATCH_SIZE]}, (
        "ninguna ventana posterior a la fallida llega al transporte"
    )


_BREAKER_COUNT_SCRIPT = """
import dataclasses, json
import numpy as np
from cocoindex.resources.schema import VectorSchema
from tepochcalli_flow import app as flow_app
from tepochcalli_flow import app_chunks

class RateLimitError(Exception):
    status_code = 429

class FakeEmbedder:
    async def embed(self, text):
        raise RateLimitError("429 PROVIDER-BODY-MARKER")

    async def __coco_vector_schema__(self):
        return VectorSchema(dtype=np.dtype("float32"), size=8)

    def __coco_memo_key__(self):
        return ("fake-breaker-beta20", 8)

failures = []
original = app_chunks._EmbedBreaker.observe_failure
def recording_observe_failure(self, cause):
    failures.append(cause)
    original(self, cause)
app_chunks._EmbedBreaker.observe_failure = recording_observe_failure

flow_app._build_embedder = lambda config, **kwargs: FakeEmbedder()
report = flow_app.refresh_blocking(latency_gate=False)
print(json.dumps({"report": dataclasses.asdict(report), "failures": failures}), flush=True)
"""


def test_failed_document_counts_one_breaker_failure_not_one_per_chunk(
    tmp_path: Path,
) -> None:
    """Engine real: un documento con ≥3 chunks que falla cuenta UN fallo del breaker."""
    vault = tmp_path / "vault"
    resources = vault / "00-resources"
    resources.mkdir(parents=True)
    (vault / ".tepochcalli").mkdir(exist_ok=True)
    (vault / ".tepochcalli" / "tepochcalli.toml").write_text(
        '[embedding]\nprovider = "litellm"\nmodel = "fake-model"\n'
        'env_name_api_key = "FAKE_KEY_ENV"\n',
        encoding="utf-8",
    )
    content = "# Falla\n\n" + "palabra " * 1000
    assert len(parsers.chunk_document(content, "00-resources/falla.md")) >= 3
    (resources / "falla.md").write_text(content, encoding="utf-8")

    env = {
        **os.environ,
        "TEPOCHCALLI_VAULT_ROOT": str(vault),
        "FAKE_KEY_ENV": "sk-fake",
    }
    env.pop("COCOINDEX_DB", None)
    proc = subprocess.run(
        [sys.executable, "-c", _BREAKER_COUNT_SCRIPT],
        env=env,
        capture_output=True,
        text=True,
        timeout=300,
        check=False,
    )
    assert proc.returncode == 0, f"el refresh abortó:\n{proc.stderr}"
    assert "Task exception was never retrieved" not in proc.stderr
    payload = json.loads(proc.stdout.strip().splitlines()[-1])
    report = payload["report"]
    assert payload["failures"] == ["rate_limited"], "un fallo por documento, no por chunk"
    assert report["scanned"] == 1
    entry = {item["path"]: item for item in report["files"]}["00-resources/falla.md"]
    assert entry["status"] == "error"
    assert entry["reason"] == "embed_failed"
    assert entry["cause"] == "rate_limited"


def test_embed_texts_local_fake_embedder_preserves_order_and_results() -> None:
    """Camino local: el helper de ventanas conserva orden y vectores del embedder."""
    texts = [f"texto local {index}" for index in range(_CHUNK_COUNT)]

    class _FakeLocalEmbedder:
        async def embed(self, text: str) -> NDArray[np.float32]:
            await asyncio.sleep(0)
            return np.asarray(_vector_for(text), dtype=np.float32)

    embedder = _FakeLocalEmbedder()
    result = asyncio.run(embed_texts(texts, embedder.embed))

    assert len(result) == len(texts)
    for vector, text in zip(result, texts, strict=True):
        assert vector.dtype == np.float32
        assert vector.tolist() == np.asarray(_vector_for(text), dtype=np.float32).tolist()


_BREAKER_SECOND_WINDOW_SCRIPT = """
import dataclasses, json
import numpy as np
from cocoindex.resources.schema import VectorSchema
from tepochcalli_flow import app as flow_app
from tepochcalli_flow import app_chunks

class RateLimitError(Exception):
    status_code = 429
CALLS = []
class FakeEmbedder:
    async def embed(self, text):
        CALLS.append(text)
        if len(CALLS) == 65:
            raise RateLimitError("429 PROVIDER-BODY-MARKER")
        return np.zeros(8, dtype=np.float32)
    async def __coco_vector_schema__(self):
        return VectorSchema(dtype=np.dtype("float32"), size=8)
    def __coco_memo_key__(self):
        return ("fake-breaker-second-window", 8)

failures = []
original = app_chunks._EmbedBreaker.observe_failure
def recording_observe_failure(self, cause):
    failures.append(cause)
    original(self, cause)
app_chunks._EmbedBreaker.observe_failure = recording_observe_failure
flow_app._build_embedder = lambda config, **kwargs: FakeEmbedder()
report = flow_app.refresh_blocking(latency_gate=False)
data = {"report": dataclasses.asdict(report), "failures": failures, "calls": len(CALLS)}
print(json.dumps(data), flush=True)
"""


def _content_with_many_chunks(count: int) -> str:
    """Documento markdown con `count` secciones ATX (~1200 B cada una ⇒ un chunk c/u)."""
    return "\n\n".join(
        f"## Seccion {index}\n\nprosa {index} " + ("palabra " * 150) for index in range(count)
    )


def test_second_window_failure_counts_one_breaker_failure_and_stops_window_three(
    tmp_path: Path,
) -> None:
    """G6: ventana 1 OK, llamada 65 con 429 ⇒ 1 fallo breaker, 0 filas y sin ventana 3."""
    vault = tmp_path / "vault"
    resources = vault / "00-resources"
    resources.mkdir(parents=True)
    (vault / ".tepochcalli").mkdir(exist_ok=True)
    (vault / ".tepochcalli" / "tepochcalli.toml").write_text(
        '[embedding]\nprovider = "litellm"\nmodel = "fake-model"\n'
        'env_name_api_key = "FAKE_KEY_ENV"\n',
        encoding="utf-8",
    )
    content = _content_with_many_chunks(_CHUNK_COUNT)
    chunks = parsers.chunk_document(content, "00-resources/falla.md")
    assert len(chunks) == _CHUNK_COUNT, "el documento produce exactamente 150 chunks"
    (resources / "falla.md").write_text(content, encoding="utf-8")

    env = {
        **os.environ,
        "TEPOCHCALLI_VAULT_ROOT": str(vault),
        "FAKE_KEY_ENV": "sk-fake",
    }
    env.pop("COCOINDEX_DB", None)
    proc = subprocess.run(
        [sys.executable, "-c", _BREAKER_SECOND_WINDOW_SCRIPT],
        env=env,
        capture_output=True,
        text=True,
        timeout=300,
        check=False,
    )
    assert proc.returncode == 0, f"el refresh abortó:\n{proc.stderr}"
    assert "Task exception was never retrieved" not in proc.stderr
    payload = json.loads(proc.stdout.strip().splitlines()[-1])
    report = payload["report"]
    assert payload["failures"] == ["rate_limited"], "un fallo de lote = un fallo del breaker"
    assert payload["calls"] == 2 * EMBED_BATCH_SIZE, (
        "ventana 1 (64) + ventana 2 (64): la ventana 3 no se lanza"
    )
    assert report["indexed"] == 0, "sin filas parciales: el documento no sella nada"
    assert report["scanned"] == 1 and report["skipped"] == 1
    entry = {item["path"]: item for item in report["files"]}["00-resources/falla.md"]
    assert entry["status"] == "error"
    assert entry["reason"] == "embed_failed"
    assert entry["cause"] == "rate_limited"


def test_embed_texts_mixed_window_waits_full_window_and_raises_first_error() -> None:
    """G5(a): ventana mixta espera al 2.º que completa y lanza la 1.ª excepción en orden.

    El 1.º falla inmediato, el 2.º duerme y completa, el 3.º falla después:
    `gather(return_exceptions=True)` espera la ventana entera y la excepción
    elevada es la primera en orden de ventana (no la que termine antes ni la
    última), sin lanzar llamadas de ventanas posteriores (textos 64+).
    """
    calls: list[int] = []
    completed: list[int] = []

    async def _embed(text: str) -> NDArray[np.float32]:
        index = int(text)
        calls.append(index)
        if index == 0:
            raise RuntimeError("primera")
        if index == 1:
            await asyncio.sleep(0.01)
            completed.append(index)
            return np.asarray(_vector_for(text), dtype=np.float32)
        if index == 2:
            await asyncio.sleep(0.02)
            raise RuntimeError("tercera")
        return np.asarray(_vector_for(text), dtype=np.float32)

    texts = [str(index) for index in range(70)]
    with pytest.raises(RuntimeError, match="primera"):
        asyncio.run(embed_texts(texts, _embed))

    assert completed == [1], "la ventana se espera entera: el 2.º completa antes de elevar"
    assert sorted(calls) == list(range(EMBED_BATCH_SIZE)), (
        "solo la primera ventana: cero llamadas de ventanas posteriores"
    )


def test_embed_texts_empty_and_window_boundaries_preserve_order() -> None:
    """G5(b): `[]`→`[]`; 64 textos = 1 ventana, 65 = 2 ventanas; orden de vectores.

    API actual: `embed_texts(texts, embed)` no expone parámetro de ventana y
    llama `embed` por texto; la ventana se observa por concurrencia (64 en
    vuelo) y serialización (la 65.ª llamada no arranca hasta cerrar la 1.ª).
    """
    empty_calls: list[str] = []

    async def _empty_embed(text: str) -> NDArray[np.float32]:
        empty_calls.append(text)
        return np.asarray(_vector_for(text), dtype=np.float32)

    assert asyncio.run(embed_texts([], _empty_embed)) == []
    assert empty_calls == []

    def _run(count: int) -> tuple[int, int, bool, list[float]]:
        calls = 0
        inflight = 0
        max_inflight = 0
        finished_first_window = 0
        second_wave_after_first_window = True

        async def _embed(text: str) -> NDArray[np.float32]:
            nonlocal calls, inflight, max_inflight, finished_first_window
            nonlocal second_wave_after_first_window
            index = int(text)
            calls += 1
            if index >= EMBED_BATCH_SIZE and finished_first_window < EMBED_BATCH_SIZE:
                second_wave_after_first_window = False
            inflight += 1
            max_inflight = max(max_inflight, inflight)
            await asyncio.sleep(0)
            inflight -= 1
            if index < EMBED_BATCH_SIZE:
                finished_first_window += 1
            return np.asarray(_vector_for(text), dtype=np.float32)

        vectors = asyncio.run(embed_texts([str(i) for i in range(count)], _embed))
        first_floats = [float(vector[0]) for vector in vectors]
        return calls, max_inflight, second_wave_after_first_window, first_floats

    calls64, max64, serial64, floats64 = _run(64)
    expected64 = [float(np.asarray(_vector_for(str(i)), dtype=np.float32)[0]) for i in range(64)]
    assert calls64 == 64
    assert max64 == EMBED_BATCH_SIZE, "1 ventana: los 64 textos corren en vuelo"
    assert serial64 is True
    assert floats64 == expected64, "orden de vectores preservado"

    calls65, max65, serial65, floats65 = _run(65)
    expected65 = [float(np.asarray(_vector_for(str(i)), dtype=np.float32)[0]) for i in range(65)]
    assert calls65 == 65
    assert max65 == EMBED_BATCH_SIZE, "2 ventanas: nunca más de 64 en vuelo"
    assert serial65 is True, "la 65.ª arranca solo tras cerrar la primera ventana"
    assert floats65 == expected65
