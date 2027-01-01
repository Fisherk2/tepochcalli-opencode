"""Flow provider factory (T6): Strategy in `app.py` — local | litellm | none.

Sources anchored against the INSTALLED source (source-driven-development):

* `cocoindex==1.0.25`, `venv/.../cocoindex/ops/litellm.py` —
`LiteLLMEmbedder(model, *, max_inflight_requests=None, timeout=None, **kwargs)`:
the `**kwargs` pass “to every ``litellm.aembedding`` call (e.g.,
``api_key``…)”, so `LiteLLMEmbedder(model, api_key=…)` is the canonical path
of plan §6 T6. The constructor does NO network: the dim is discovered with
a real embed ONLY inside `__coco_vector_schema__` (during the update,
with cocoindex's retries).
* `cocoindex/ops/sentence_transformers.py` — `SentenceTransformerEmbedder(
model_name_or_path, *, device, trust_remote_code)` with attributes
`_model_name_or_path`/`_device` (this test pins them).
* `specs/spec-embeddings.md` §Matrix + plan §6 T6 — `none` ⇒ typed error in
the flow (the MCP emits `E_NO_EMBEDDER` BEFORE reaching here); `litellm` with no
`env_name_api_key` key ⇒ typed error whose message names ONLY the
variable, never the value (plan §9 critical risk).
"""

from __future__ import annotations

import sys
from collections.abc import Iterator
from pathlib import Path

import pytest
from cocoindex.ops.sentence_transformers import SentenceTransformerEmbedder
from tepochcalli_flow import app as flow_app
from tepochcalli_flow.config import (
    DEFAULT_EMBEDDING_DEVICE,
    DEFAULT_ENV_NAME_API_KEY,
    Config,
    EmbeddingConfig,
)

SAMPLE_MODEL = "paraphrase-multilingual-MiniLM-L12-v2"
SAMPLE_REVISION = "e8f8c211226b894fcb81acc59f3b34ba3efd5f42"
"""Sample model declared by the fixture, NOT a product default."""
LITELLM_MODEL = "openai/text-embedding-3-small"
FAKE_KEY = "sk-t6-fake-key-nunca-real"
LEAK_SECRET = "sk-LEAK-TEST-fichero-flow"

LLM_MODULES = frozenset({"litellm", "openai", "anthropic"})


@pytest.fixture(autouse=True)
def _scrub_llm_modules() -> Iterator[None]:
    """Exercise the litellm branch in these tests (it demands really importing `litellm`).

    Phase 1's “zero LLM” canary (M3) asserts NO LLM client is
    in `sys.modules` — a truth about the FLOW that T6's HARNESS would break
    forever: this teardown restores the session after each test, and the `LiteLLMEmbedder`
    import lives INSIDE the tests (never at collection) so that a `-k` run excluding
    this file does not even load it.
    """
    yield
    for name in [n for n in list(sys.modules) if n.split(".")[0] in LLM_MODULES]:
        del sys.modules[name]


def _config(provider: str, *, model: str = SAMPLE_MODEL, api_key: str | None = None) -> Config:
    """Test config — equal to the loader's, built directly (no toml)."""
    return Config(
        models_dir=Path("/vault/.tepochcalli/models"),
        embedding=EmbeddingConfig(provider=provider, model=model, api_key=api_key),
    )


def test_local_provider_builds_sentence_transformer_with_the_stable_path_and_device(
    tmp_path: Path,
) -> None:
    """`local` ⇒ pinned `SentenceTransformerEmbedder(<models>/<slug>@<sha>, device=…)`."""
    config = Config(
        models_dir=tmp_path / ".tepochcalli" / "models",
        embedding=EmbeddingConfig(provider="local", model=SAMPLE_MODEL, revision=SAMPLE_REVISION),
    )
    stable = config.embedding_model_path
    stable.mkdir(parents=True)
    (stable / "config.json").write_text("{}", encoding="utf-8")
    (stable / "model.safetensors").write_bytes(b"pesos")  # COMPLETE snapshot (P1-a)

    embedder = flow_app._build_embedder(config)

    assert isinstance(embedder, SentenceTransformerEmbedder)
    assert embedder._model_name_or_path == str(stable)
    assert stable.name.endswith(f"@{config.embedding.revision}")
    assert embedder._device == DEFAULT_EMBEDDING_DEVICE


def test_local_load_honors_the_recorded_consent_without_re_downloading(
    tmp_path: Path,
) -> None:
    """Loading an already-materialized snapshot honors the TOML's `trust_remote_code`.

    Downloading never honors it (ADR-020 §4.4): here the snapshot is complete,
    so `ensure_local_model` just returns the path — no network nor
    materialization — and the flag only governs loading the code already on disk.
    """
    config = Config(
        models_dir=tmp_path / ".tepochcalli" / "models",
        embedding=EmbeddingConfig(
            provider="local",
            model=SAMPLE_MODEL,
            revision=SAMPLE_REVISION,
            trust_remote_code=True,
        ),
    )
    stable = config.embedding_model_path
    stable.mkdir(parents=True)
    (stable / "config.json").write_text("{}", encoding="utf-8")
    (stable / "model.safetensors").write_bytes(b"pesos")

    embedder = flow_app._build_embedder(config)

    assert embedder._trust_remote_code is True


def test_local_load_keeps_the_deny_by_default(tmp_path: Path) -> None:
    """With no record in the TOML, loading does not enable third-party code."""
    config = Config(
        models_dir=tmp_path / ".tepochcalli" / "models",
        embedding=EmbeddingConfig(provider="local", model=SAMPLE_MODEL, revision=SAMPLE_REVISION),
    )
    stable = config.embedding_model_path
    stable.mkdir(parents=True)
    (stable / "config.json").write_text("{}", encoding="utf-8")
    (stable / "model.safetensors").write_bytes(b"pesos")

    embedder = flow_app._build_embedder(config)

    assert embedder._trust_remote_code is False


def test_litellm_provider_builds_lite_llm_embedder_with_key_from_env(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """`litellm` ⇒ `LiteLLMEmbedder(model, api_key=…)` with the key from `env_name_api_key`.

    The key comes ONLY from the environment (config stores the variable's name,
    never the value — spec-embeddings §Security); the constructor is inert
    (no API call ⇒ zero network in the test). Lazy import of the type:
    loading `litellm` at collection would contaminate the M3 canaries (see fixture).
    """
    from cocoindex.ops.litellm import LiteLLMEmbedder

    monkeypatch.setenv(DEFAULT_ENV_NAME_API_KEY, FAKE_KEY)

    embedder = flow_app._build_embedder(_config("litellm", model=LITELLM_MODEL))

    assert isinstance(embedder, LiteLLMEmbedder)
    assert embedder.__coco_memo_key__() == (LITELLM_MODEL, {"api_key": FAKE_KEY})


def test_litellm_provider_reads_the_key_from_the_toml_when_the_env_is_unset(
    monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    """With no env var, `[embedding].api_key` (what the wizard writes) feeds the embedder.

    Prove-It of the cross-layer defect: `swap.rs`/`embedder_menu.rs` persist the
    literal key in the gitignored toml and this reader only looked at the environment ⇒
    a `provider = "litellm"` broken end to end.
    """
    from cocoindex.ops.litellm import LiteLLMEmbedder

    monkeypatch.delenv(DEFAULT_ENV_NAME_API_KEY, raising=False)

    embedder = flow_app._build_embedder(
        _config("litellm", model=LITELLM_MODEL, api_key=LEAK_SECRET)
    )

    assert isinstance(embedder, LiteLLMEmbedder)
    assert embedder.__coco_memo_key__() == (LITELLM_MODEL, {"api_key": LEAK_SECRET})
    assert LEAK_SECRET not in caplog.text


def test_litellm_provider_prefers_the_env_key_over_the_toml(
    monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    """A single resolver (env > file): the loader's same precedence."""
    from cocoindex.ops.litellm import LiteLLMEmbedder

    env_secret = "sk-LEAK-TEST-entorno-gana"
    monkeypatch.setenv(DEFAULT_ENV_NAME_API_KEY, env_secret)

    embedder = flow_app._build_embedder(
        _config("litellm", model=LITELLM_MODEL, api_key=LEAK_SECRET)
    )

    assert isinstance(embedder, LiteLLMEmbedder)
    assert embedder.__coco_memo_key__() == (LITELLM_MODEL, {"api_key": env_secret})
    assert LEAK_SECRET not in caplog.text


def test_litellm_without_the_env_key_raises_typed_error_naming_only_the_variable(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """With no `env_name_api_key` in the environment ⇒ typed error, with NO network and NO.

    values named.

    The check is an `os.environ.get` — litellm is never reached. The message names ONLY the
    variable's name; a bait in ANOTHER variable proves no key value can leak.
    """
    monkeypatch.delenv(DEFAULT_ENV_NAME_API_KEY, raising=False)
    monkeypatch.setenv("OTRA_VAR_CON_CLAVE", FAKE_KEY)  # bait

    with pytest.raises(flow_app.EmbeddingApiKeyMissingError) as exc_info:
        flow_app._build_embedder(_config("litellm", model=LITELLM_MODEL))

    message = str(exc_info.value)
    assert DEFAULT_ENV_NAME_API_KEY in message, "names WHICH variable is missing (actionable)"
    # Truthful about the source: the file fallback is also a key route.
    assert "api_key" in message
    assert FAKE_KEY not in message
    assert FAKE_KEY not in repr(exc_info.value)


def test_litellm_provider_with_api_base_uses_the_shared_construction(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """F1.2 write path: with an `api_base`, the op receives `openai/<id>` + kwarg (memo key).

    Normalization is the SAME function as the read path; the TOML stores the bare id
    and the memo key proves it with no network (inert constructor, as above).
    """
    from cocoindex.ops.litellm import LiteLLMEmbedder

    monkeypatch.setenv(DEFAULT_ENV_NAME_API_KEY, FAKE_KEY)
    config = Config(
        models_dir=Path("/vault/.tepochcalli/models"),
        embedding=EmbeddingConfig(
            provider="litellm",
            model="qwen3-embedding-8b",
            api_base="https://opencode.ai/inference/go/openai/v1",
        ),
    )

    embedder = flow_app._build_embedder(config)

    assert isinstance(embedder, LiteLLMEmbedder)
    assert embedder.__coco_memo_key__() == (
        "openai/qwen3-embedding-8b",
        {
            "api_key": FAKE_KEY,
            "api_base": "https://opencode.ai/inference/go/openai/v1",
        },
    )


def test_none_provider_raises_typed_error_without_building_anything() -> None:
    """`none` (D15) ⇒ typed error in the flow: nothing is half-built."""
    with pytest.raises(flow_app.EmbedderNotConfiguredError):
        flow_app._build_embedder(_config("none"))
