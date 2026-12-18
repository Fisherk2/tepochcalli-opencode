"""FZ-2 beta.20: batched embeddings on the write over the op's batcher.

* Sequential-vs-batched golden: `_extract_and_embed` with the REAL
`LiteLLMEmbedder` op (cocoindex 1.4.0) and `litellm.aembedding` monkeypatched
(deterministic fake transport, no network nor real key) over 150 chunks:
payloads, order and digest identical to the sequential reference; each
transport input ≤ 64 (the pin runs the 1st call of each window inline and
groups the rest: 2 requests per 64-window) and observed maximum concurrency
= 1 (serialized windows).
* Transport failure in the first window ⇒ a single `_EmbedPhaseError`
for the document, with no later windows launched nor hanging tasks;
in the real engine a failed document counts ONE breaker failure (W=3).
* Local path: `embed_texts` with a fake embedder keeps order and result.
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
"""LLM modules the fake transport loads: cleaned after each test."""

_DIMS = 4
_CHUNK_COUNT = 150
"""More than 2 batches of 64: exercises full windows and a partial one."""


@pytest.fixture(autouse=True)
def _scrub_llm_modules() -> Iterator[None]:
    """Restores the session with no LLM modules after each test (beta.19 pattern)."""
    yield
    for name in [n for n in list(sys.modules) if n.split(".")[0] in LLM_MODULES]:
        del sys.modules[name]


def _vector_for(text: str) -> list[float]:
    """Deterministic vector derived from the text (fixed dims, 0..1 values)."""
    digest = hashlib.sha256(text.encode("utf-8")).digest()
    return [byte / 255.0 for byte in digest[:_DIMS]]


def _chunks(count: int) -> list[DocumentChunk]:
    """Synthetic chunks with unique text and varied citation fields."""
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
    """Fake `litellm.aembedding` transport: counts calls and concurrency."""

    def __init__(self, *, fail: Exception | None = None, delay: float = 0.005) -> None:
        self.calls: list[list[str]] = []
        self.inflight = 0
        self.max_inflight = 0
        self._fail = fail
        self._delay = delay

    async def __call__(self, *, model: str, input: list[str], **kwargs: object) -> SimpleNamespace:
        """Return index-aligned vectors or fails if scheduled."""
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
    """Build the REAL LiteLLM op with the monkeypatched fake transport."""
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
    """Substitutes coco context, extraction and chunking to isolate the core."""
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
    """Payloads of the sequential reference implementation, in order."""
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
    """Compute the reference incremental digest over chunks and vectors in order."""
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
    """150 chunks through the real op: payloads, order and digest == sequential reference."""
    chunks = _chunks(_CHUNK_COUNT)
    transport = _FakeTransport()
    embedder = _make_real_embedder(monkeypatch, transport)
    file_path = _install_core_stubs(monkeypatch, tmp_path, embedder, chunks)

    result = asyncio.run(app_chunks._extract_and_embed("", file_path, Config(models_dir=tmp_path)))

    expected = _expected_result(chunks)
    assert result.digest == _expected_digest(chunks)
    assert result.payloads == tuple(expected)
    assert [payload.text for payload in result.payloads] == [chunk.text for chunk in chunks]
    # Pin 1.4.0: the first call of a window runs inline (batch of 1) and the
    # rest groups up to 64 when it finishes — 2 requests per window, in order.
    call_sizes = [len(call) for call in transport.calls]
    assert call_sizes == [1, 63, 1, 63, 1, 21]
    assert all(size <= EMBED_BATCH_SIZE for size in call_sizes)
    assert sorted(text for call in transport.calls for text in call) == sorted(
        chunk.text for chunk in chunks
    )
    assert transport.max_inflight == 1, "serialized windows: one batch in flight per doc"


def test_transport_failure_stops_before_next_window_and_leaves_no_tasks(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Failure in the first window ⇒ `_EmbedPhaseError`, with no later windows nor leaks."""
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

    assert not remaining, "no orphan tasks after consuming the failed window"
    sent = {text for call in transport.calls for text in call}
    assert sent == {chunk.text for chunk in chunks[:EMBED_BATCH_SIZE]}, (
        "no later window reaches the transport after the failed one"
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
    """Real engine: a document with ≥3 failing chunks counts ONE breaker failure."""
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
    assert proc.returncode == 0, f"the refresh aborted:\n{proc.stderr}"
    assert "Task exception was never retrieved" not in proc.stderr
    payload = json.loads(proc.stdout.strip().splitlines()[-1])
    report = payload["report"]
    assert payload["failures"] == ["rate_limited"], "one failure per document, not per chunk"
    assert report["scanned"] == 1
    entry = {item["path"]: item for item in report["files"]}["00-resources/falla.md"]
    assert entry["status"] == "error"
    assert entry["reason"] == "embed_failed"
    assert entry["cause"] == "rate_limited"


def test_embed_texts_local_fake_embedder_preserves_order_and_results() -> None:
    """Local path: the windows helper keeps the embedder's order and vectors."""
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
    """Markdown document with `count` ATX sections (~1200 B each ⇒ one chunk apiece)."""
    return "\n\n".join(
        f"## Seccion {index}\n\nprosa {index} " + ("palabra " * 150) for index in range(count)
    )


def test_second_window_failure_counts_one_breaker_failure_and_stops_window_three(
    tmp_path: Path,
) -> None:
    """G6: window 1 OK, call 65 with 429 ⇒ 1 breaker failure, 0 rows and no window 3."""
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
    assert len(chunks) == _CHUNK_COUNT, "the document produces exactly 150 chunks"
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
    assert proc.returncode == 0, f"the refresh aborted:\n{proc.stderr}"
    assert "Task exception was never retrieved" not in proc.stderr
    payload = json.loads(proc.stdout.strip().splitlines()[-1])
    report = payload["report"]
    assert payload["failures"] == ["rate_limited"], "a batch failure = a breaker failure"
    assert payload["calls"] == 2 * EMBED_BATCH_SIZE, (
        "window 1 (64) + window 2 (64): window 3 is not launched"
    )
    assert report["indexed"] == 0, "no partial rows: the document seals nothing"
    assert report["scanned"] == 1 and report["skipped"] == 1
    entry = {item["path"]: item for item in report["files"]}["00-resources/falla.md"]
    assert entry["status"] == "error"
    assert entry["reason"] == "embed_failed"
    assert entry["cause"] == "rate_limited"


def test_embed_texts_mixed_window_waits_full_window_and_raises_first_error() -> None:
    """G5(a): a mixed window waits for the 2nd to complete and raises the 1st exception in order.

    The 1st fails at once, the 2nd sleeps and completes, the 3rd fails later:
    `gather(return_exceptions=True)` waits the whole window and the raised exception
    is the first in window order (not the one finishing first nor the
    last), with no later-window calls launched (texts 64+).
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

    assert completed == [1], "the window is waited whole: the 2nd completes before raising"
    assert sorted(calls) == list(range(EMBED_BATCH_SIZE)), (
        "only the first window: zero later-window calls"
    )


def test_embed_texts_empty_and_window_boundaries_preserve_order() -> None:
    """G5(b): `[]`→`[]`; 64 texts = 1 window, 65 = 2 windows; vector order.

    Current API: `embed_texts(texts, embed)` exposes no window parameter and
    calls `embed` per text; the window is observed by concurrency (64 in
    flight) and serialization (the 65th call does not start until the 1st closes).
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
    assert max64 == EMBED_BATCH_SIZE, "1 window: all 64 texts run in flight"
    assert serial64 is True
    assert floats64 == expected64, "vector order preserved"

    calls65, max65, serial65, floats65 = _run(65)
    expected65 = [float(np.asarray(_vector_for(str(i)), dtype=np.float32)[0]) for i in range(65)]
    assert calls65 == 65
    assert max65 == EMBED_BATCH_SIZE, "2 windows: never more than 64 in flight"
    assert serial65 is True, "the 65th starts only after the first window closes"
    assert floats65 == expected65
