"""Beta.26 T11b precision (CP-B26-6 adoption A4b): `[embedding] precision`.

Loader discipline mirrors `device`/`idle_unload_seconds`: exact lowercase
`fp32` (default) / `fp16`; anything else (wrong value or type, `bool`
included) ⇒ warning naming the key + `fp32`, siblings intact, provider
never degraded for this key.

Construction seam (traced): the flow write path consumes the embedder as
`async embed(text)` per chunk (`embed_batch.embed_texts` gathers
`embedder.embed`), plus `dimension()`/`__coco_vector_schema__` for the
LanceDB schema and `__coco_memo_key__` for change detection — exactly
the pinned CocoIndex `SentenceTransformerEmbedder` protocol. The custom
FP16 op must forward `model_kwargs={"torch_dtype": torch.float16}` to
`sentence_transformers.SentenceTransformer` (pinned ST 6.3.0 accepts
`torch.float16` there; T11 measured the dtype-at-load path), and only
for `precision="fp16"` + `device` starting with `cuda`. Every other
case keeps the existing CocoIndex op.

All fakes: a recording fake `sentence_transformers` module and a fake
`torch` sentinel are injected in `sys.modules`; no GPU, no model load.
"""

from __future__ import annotations

import asyncio
import logging
import sys
import types
from pathlib import Path

import numpy as np
import pytest
from cocoindex.ops.sentence_transformers import SentenceTransformerEmbedder
from tepochcalli_flow import app as flow_app
from tepochcalli_flow.config import Config, EmbeddingConfig, load_config
from tepochcalli_flow.embed_batch import embed_texts
from tepochcalli_mcp import backend as backend_module

SHA40 = "a" * 40
FLOAT16_SENTINEL = object()


# --- loader: [embedding] precision ------------------------------------------


def _write_toml(vault: Path, body: str) -> None:
    path = vault / ".tepochcalli" / "tepochcalli.toml"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(body, encoding="utf-8")


def _toml_with_precision(precision_line: str) -> str:
    return (
        "[embedding]\n"
        'provider = "local"\n'
        'model = "fake/model"\n'
        f'revision = "{SHA40}"\n'
        'device = "cuda"\n'
        f"{precision_line}"
    )


def test_precision_defaults_to_fp32_when_absent(tmp_path: Path) -> None:
    """No key in the TOML ⇒ `fp32` (byte-identical historical path)."""
    _write_toml(tmp_path, _toml_with_precision(""))
    assert load_config(tmp_path).embedding.precision == "fp32"
    assert EmbeddingConfig().precision == "fp32"


def test_precision_fp16_is_accepted(tmp_path: Path) -> None:
    """Exact lowercase `fp16` ⇒ stored as-is, provider/device intact."""
    _write_toml(tmp_path, _toml_with_precision('precision = "fp16"\n'))
    cfg = load_config(tmp_path)
    assert cfg.embedding.precision == "fp16"
    assert cfg.embedding.provider == "local"
    assert cfg.embedding.device == "cuda"


@pytest.mark.parametrize(
    "toml_value",
    ['"bf16"', '"FP16"', '"Fp16"', '"float16"', "123", "true", '""'],
    ids=["bf16", "upper", "mixed", "float16", "int", "bool", "empty"],
)
def test_precision_invalid_falls_back_to_fp32_with_warning_and_siblings_intact(
    tmp_path: Path, caplog: pytest.LogCaptureFixture, toml_value: str
) -> None:
    """Invalid value/type ⇒ warning naming `precision` + `fp32`; `device` intact."""
    _write_toml(tmp_path, _toml_with_precision(f"precision = {toml_value}\n"))
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")

    cfg = load_config(tmp_path)  # never raises

    assert cfg.embedding.precision == "fp32"
    assert cfg.embedding.device == "cuda"  # sibling intact
    assert cfg.embedding.provider == "local"  # never degraded for this key
    messages = [
        record.getMessage()
        for record in caplog.records
        if record.name == "tepochcalli_flow.config" and "precision" in record.getMessage()
    ]
    assert messages, "a warning naming the `precision` key is required"


# --- fake sentence_transformers + torch --------------------------------------


class _FakeSentenceTransformer:
    """Recording ST stand-in: captures constructor kwargs, encodes deterministically."""

    instances: list[_FakeSentenceTransformer] = []

    def __init__(
        self,
        path: str,
        *,
        device: str | None = None,
        trust_remote_code: bool = False,
        model_kwargs: dict[str, object] | None = None,
    ) -> None:
        self.path = path
        self.device = device
        self.trust_remote_code = trust_remote_code
        self.model_kwargs = model_kwargs
        type(self).instances.append(self)

    def encode(self, texts: object, **_kwargs: object) -> np.ndarray:
        items = [texts] if isinstance(texts, str) else list(texts)  # type: ignore[arg-type]
        return np.array([[float(len(t))] * 4 for t in items], dtype=np.float32)

    def get_sentence_embedding_dimension(self) -> int:
        return 4


@pytest.fixture
def fake_st(monkeypatch: pytest.MonkeyPatch) -> type[_FakeSentenceTransformer]:
    """Inject recording `sentence_transformers` + sentinel `torch` modules."""
    _FakeSentenceTransformer.instances = []
    st_module = types.ModuleType("sentence_transformers")
    st_module.SentenceTransformer = _FakeSentenceTransformer  # type: ignore[attr-defined]
    monkeypatch.setitem(sys.modules, "sentence_transformers", st_module)
    torch_module = types.ModuleType("torch")
    torch_module.float16 = FLOAT16_SENTINEL  # type: ignore[attr-defined]
    monkeypatch.setitem(sys.modules, "torch", torch_module)
    return _FakeSentenceTransformer


def _complete_snapshot(tmp_path: Path, *, device: str, precision: str) -> Config:
    config = Config(
        models_dir=tmp_path / ".tepochcalli" / "models",
        embedding=EmbeddingConfig(
            provider="local",
            model="fake/model",
            revision=SHA40,
            device=device,
            precision=precision,  # type: ignore[arg-type]
        ),
    )
    stable = config.embedding_model_path
    stable.mkdir(parents=True)
    (stable / "config.json").write_text("{}", encoding="utf-8")
    (stable / "model.safetensors").write_bytes(b"pesos")
    return config


# --- custom op: fp16+cuda forwards dtype-at-load ------------------------------


def test_custom_op_forwards_float16_dtype_at_load_and_embeds_like_the_flow(
    fake_st: type[_FakeSentenceTransformer],
) -> None:
    """Forward FP16 dtype at load and embed exactly as the flow consumes.

    The op must build ST(path, device, trust, model_kwargs
    torch_dtype=float16) and serve `embed_texts(texts, op.embed)`.
    """
    from tepochcalli_flow.embedder_op import Fp16SentenceTransformerEmbedder

    op = Fp16SentenceTransformerEmbedder("/models/fake", device="cuda", trust_remote_code=True)
    vectors = asyncio.run(embed_texts(["abc", "de"], op.embed))

    assert len(vectors) == 2
    assert [tuple(v) for v in vectors] == [(3.0,) * 4, (2.0,) * 4]
    (instance,) = fake_st.instances
    assert instance.path == "/models/fake"
    assert instance.device == "cuda"
    assert instance.trust_remote_code is True
    assert instance.model_kwargs == {"torch_dtype": FLOAT16_SENTINEL}
    assert op.__coco_memo_key__()[-1] == "float16"


# --- builder routing (flow write path) ----------------------------------------


def test_builder_fp32_default_constructs_the_cocoindex_op(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Default precision ⇒ the existing CocoIndex op at its lookup site (unchanged)."""
    config = _complete_snapshot(tmp_path, device="cpu", precision="fp32")
    calls: list[tuple[str, str | None, bool]] = []

    class _RecordingCocoOp:
        def __init__(
            self, path: str, *, device: str | None = None, trust_remote_code: bool = False
        ) -> None:
            calls.append((path, device, trust_remote_code))

    monkeypatch.setattr(flow_app, "SentenceTransformerEmbedder", _RecordingCocoOp)
    embedder = flow_app._build_embedder(config)
    assert isinstance(embedder, _RecordingCocoOp)
    assert calls == [(str(config.embedding_model_path), "cpu", False)]


def test_builder_fp16_on_cpu_is_ignored_and_constructs_the_cocoindex_op(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """fp16 + non-cuda ⇒ ignored: the fp32 CocoIndex op path runs."""
    config = _complete_snapshot(tmp_path, device="cpu", precision="fp16")
    calls: list[str] = []

    class _RecordingCocoOp:
        def __init__(self, path: str, **_kwargs: object) -> None:
            calls.append(path)

    monkeypatch.setattr(flow_app, "SentenceTransformerEmbedder", _RecordingCocoOp)
    embedder = flow_app._build_embedder(config)
    assert isinstance(embedder, _RecordingCocoOp)
    assert calls == [str(config.embedding_model_path)]


def test_builder_fp16_on_cuda_constructs_the_custom_op(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """fp16 + cuda ⇒ custom flow op (inert constructor: no load, no GPU touched)."""
    from tepochcalli_flow import __main__ as flow_main
    from tepochcalli_flow.embedder_op import Fp16SentenceTransformerEmbedder

    monkeypatch.setattr(flow_main, "_precheck_cuda_device", lambda _device: None)
    config = _complete_snapshot(tmp_path, device="cuda", precision="fp16")
    embedder = flow_app._build_embedder(config)
    assert isinstance(embedder, Fp16SentenceTransformerEmbedder)
    assert embedder._model_name_or_path == str(config.embedding_model_path)
    assert embedder._device == "cuda"
    assert embedder._trust_remote_code is False


# --- backend read path: _local_op precision forwarding ------------------------


def test_local_op_fp16_cuda_is_the_custom_flow_op() -> None:
    """Read path: fp16+cuda ⇒ flow's custom op class."""
    from tepochcalli_flow.embedder_op import Fp16SentenceTransformerEmbedder

    op = backend_module._local_op(Path("/models/fake"), "cuda", precision="fp16")
    assert isinstance(op, Fp16SentenceTransformerEmbedder)
    assert op._device == "cuda"


def test_local_op_fp16_cpu_and_default_are_the_cocoindex_op() -> None:
    """Read path: fp16+cpu is ignored; the default stays the CocoIndex op."""
    from tepochcalli_flow.embedder_op import Fp16SentenceTransformerEmbedder

    for op in (
        backend_module._local_op(Path("/models/fake"), "cpu", precision="fp16"),
        backend_module._local_op(Path("/models/fake"), "cuda"),
    ):
        assert isinstance(op, SentenceTransformerEmbedder)
        assert not isinstance(op, Fp16SentenceTransformerEmbedder)


class _FakeAsyncOp:
    """Async-op double for the read cut: one fixed vector per text."""

    async def embed(self, text: str) -> list[float]:
        return [0.1, 0.2, 0.3, 0.4]


def test_read_embedder_threads_config_precision_into_local_op(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """`_read_embedder` threads `config.embedding.precision` into `_local_op`."""
    config = _complete_snapshot(tmp_path, device="cuda", precision="fp16")
    seen: list[tuple[Path, str, str]] = []

    def _recording_local_op(
        path: Path, device: str, precision: str = "fp32", trust_remote_code: bool = False
    ) -> _FakeAsyncOp:
        seen.append((path, device, precision))
        return _FakeAsyncOp()

    monkeypatch.setattr(backend_module, "_local_op", _recording_local_op)
    cut = backend_module._read_embedder(config)
    assert cut("hello") == [0.1, 0.2, 0.3, 0.4]
    assert seen == [(config.embedding_model_path, "cuda", "fp16")]


def test_read_embedder_threads_fp32_default_into_local_op(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Default precision: `_local_op` receives `fp32` (existing op path)."""
    config = _complete_snapshot(tmp_path, device="cpu", precision="fp32")
    seen: list[str] = []

    def _recording_local_op(
        path: Path, device: str, precision: str = "fp32", trust_remote_code: bool = False
    ) -> _FakeAsyncOp:
        seen.append(precision)
        return _FakeAsyncOp()

    monkeypatch.setattr(backend_module, "_local_op", _recording_local_op)
    cut = backend_module._read_embedder(config)
    assert cut("hello") == [0.1, 0.2, 0.3, 0.4]
    assert seen == ["fp32"]


def _toml_snapshot(
    tmp_path: Path, *, device: str, precision: str, trust_remote_code: bool
) -> Config:
    """Config loaded from TOML (consent only when true) with a complete snapshot."""
    trust_line = "trust_remote_code = true\n" if trust_remote_code else ""
    _write_toml(
        tmp_path,
        "[embedding]\n"
        'provider = "local"\n'
        'model = "fake/model"\n'
        f'revision = "{SHA40}"\n'
        f'device = "{device}"\n'
        f'precision = "{precision}"\n'
        f"{trust_line}",
    )
    config = load_config(tmp_path)
    stable = config.embedding_model_path
    stable.mkdir(parents=True)
    (stable / "config.json").write_text("{}", encoding="utf-8")
    (stable / "model.safetensors").write_bytes(b"pesos")
    return config


@pytest.mark.parametrize(
    ("device", "precision", "trust_remote_code"),
    [
        ("cpu", "fp32", True),
        ("cuda", "fp16", True),
        ("cpu", "fp32", False),
        ("cuda", "fp16", False),
    ],
)
def test_read_embedder_threads_toml_trust_remote_code_into_local_op(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    device: str,
    precision: str,
    trust_remote_code: bool,
) -> None:
    """Read path forwards `[embedding] trust_remote_code` (false when absent)."""
    config = _toml_snapshot(
        tmp_path, device=device, precision=precision, trust_remote_code=trust_remote_code
    )
    seen: list[bool] = []

    def _recording_local_op(
        path: Path, device: str, precision: str = "fp32", trust_remote_code: bool = False
    ) -> _FakeAsyncOp:
        seen.append(trust_remote_code)
        return _FakeAsyncOp()

    monkeypatch.setattr(backend_module, "_local_op", _recording_local_op)
    cut = backend_module._read_embedder(config)
    assert cut("hello") == [0.1, 0.2, 0.3, 0.4]
    assert seen == [trust_remote_code]


def test_local_op_forwards_trust_remote_code_in_both_branches() -> None:
    """Both read op branches receive `trust_remote_code` (False by default)."""
    from tepochcalli_flow.embedder_op import Fp16SentenceTransformerEmbedder

    fp16 = backend_module._local_op(
        Path("/models/fake"), "cuda", precision="fp16", trust_remote_code=True
    )
    assert isinstance(fp16, Fp16SentenceTransformerEmbedder)
    assert fp16._trust_remote_code is True
    assert (
        backend_module._local_op(Path("/models/fake"), "cuda", precision="fp16")._trust_remote_code
        is False
    )

    fp32 = backend_module._local_op(Path("/models/fake"), "cpu", trust_remote_code=True)
    assert isinstance(fp32, SentenceTransformerEmbedder)
    assert fp32._trust_remote_code is True
    assert backend_module._local_op(Path("/models/fake"), "cpu")._trust_remote_code is False
