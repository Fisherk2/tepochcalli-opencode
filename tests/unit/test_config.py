"""Tests of the flow's config loader (Phase 1, T3) — written red before the module.

Sources of truth for keys and defaults:

* specs/spec-embeddings.md §“`tepochcalli.toml` structure (config/)” (D11):
MiniLM / 1536 bytes / 192 bytes / top_k 5 and the commented litellm alternative.
* specs/spec-rag-engine.md §Embeddings — E1: `[embedding] device`, default "cpu".
* ADR-006: 384 dims for the default model (constant, not a TOML key).
"""

from __future__ import annotations

import logging
import os
import tomllib
from pathlib import Path

import pytest
from tepochcalli_flow import config as flow_config

CONFIG_RELPATH = Path(".tepochcalli/tepochcalli.toml")
LEAK_SECRET = "sk-LEAK-TEST-no-debe-aparecer-en-repr-ni-logs"
"""FAKE key: the wizard writes the literal key in `[embedding].api_key` (gitignored)."""
EXAMPLE_PATH = (
    Path(__file__).resolve().parents[2]
    / "obsidian-workspace"
    / ".tepochcalli"
    / "tepochcalli.toml.example"
)


def _write_config(vault_root: Path, content: str) -> Path:
    """Materializes the real `tepochcalli.toml` inside the temporary vault."""
    path = vault_root / CONFIG_RELPATH
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(content, encoding="utf-8")
    return path


def _module_messages(caplog: pytest.LogCaptureFixture, level: int = logging.WARNING) -> list[str]:
    """Messages emitted by `tepochcalli_flow.config` at the given level or above."""
    return [
        record.getMessage()
        for record in caplog.records
        if record.name == "tepochcalli_flow.config" and record.levelno >= level
    ]


def test_defaults_when_no_config_file(tmp_path: Path, caplog: pytest.LogCaptureFixture) -> None:
    """With no file: degraded `none` provider, no invented model, and a warning."""
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")

    cfg = flow_config.load_config(tmp_path)

    assert cfg.embedding.provider == "none"
    assert cfg.embedding.model == ""
    assert cfg.embedding.revision == ""
    assert cfg.embedding.device == "cpu"  # E1 (D11)
    assert cfg.embedding.env_name_api_key == "TEPOCHCALLI_EMBED_API_KEY"
    assert cfg.chunking.max_chunk_size == 1536  # BYTES, not chars (F4/D11)
    assert cfg.chunking.overlap == 192
    assert cfg.models_dir == tmp_path / ".tepochcalli" / "models"
    assert any("model" in message for message in _module_messages(caplog))


def test_trust_remote_code_defaults_false_and_is_only_a_recorded_consent(
    tmp_path: Path,
) -> None:
    """Record of informed consent: `false` by default, never authorizes downloads.

    The wizard activates the flag ONLY after explicit consent; in non-interactive
    mode nobody activates it. Python only records and reports it.
    """
    assert flow_config.EmbeddingConfig().trust_remote_code is False

    _write_config(tmp_path, '[embedding]\nprovider = "none"\ntrust_remote_code = true\n')
    cfg = flow_config.load_config(tmp_path)

    assert cfg.embedding.trust_remote_code is True


def test_partial_section_merges_with_defaults(tmp_path: Path) -> None:
    """A partial section does not overwrite the rest: the rest keeps its defaults."""
    _write_config(tmp_path, "[chunking]\nmax_chunk_size = 1024\n")

    cfg = flow_config.load_config(tmp_path)

    assert cfg.chunking.max_chunk_size == 1024  # applied override
    assert cfg.chunking.overlap == 192  # default of the same section
    assert cfg.embedding.model == ""
    assert cfg.embedding.device == "cpu"


def test_config_is_read_from_the_runtime_root(tmp_path: Path) -> None:
    """ADR-021: the TOML is read from `<vault>/.tepochcalli/tepochcalli.toml` (runtime root)."""
    path = tmp_path / ".tepochcalli" / "tepochcalli.toml"
    path.parent.mkdir(parents=True)
    path.write_text("[chunking]\nmax_chunk_size = 1024\n", encoding="utf-8")

    cfg = flow_config.load_config(tmp_path)

    assert cfg.chunking.max_chunk_size == 1024


def test_legacy_config_path_is_ignored_without_warning_or_migration(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """The legacy toml in `.tepochcalli/config/` is IGNORED: with no warning nor migration."""
    caplog.set_level(logging.DEBUG, logger="tepochcalli_flow.config")
    legacy = tmp_path / ".tepochcalli" / "config" / "tepochcalli.toml"
    legacy.parent.mkdir(parents=True)
    legacy.write_text("[chunking]\nmax_chunk_size = 777\n", encoding="utf-8")

    cfg = flow_config.load_config(tmp_path)

    assert cfg.chunking.max_chunk_size == 1536  # the old path is not read
    messages = [record.getMessage() for record in caplog.records]
    assert not any("config/tepochcalli.toml" in message for message in messages), (
        "no warning names the legacy path"
    )
    assert not any("migra" in message.lower() for message in messages), "no migration"


def test_malformed_toml_warns_and_falls_back_to_defaults(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """A malformed TOML never raises: warning + full defaults."""
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    _write_config(tmp_path, "[embedding\nmodel = ")  # invalid syntax

    cfg = flow_config.load_config(tmp_path)

    assert cfg == flow_config.load_config(tmp_path / "sin-archivo")
    messages = _module_messages(caplog)
    assert any("malformado" in message for message in messages)


def test_non_utf8_toml_warns_and_falls_back_to_defaults(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """Non-UTF-8 bytes in the toml: warning + defaults, never raises (T3 contract)."""
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    path = tmp_path / CONFIG_RELPATH
    path.parent.mkdir(parents=True)
    path.write_bytes(b"\xff\xfe[embedding]")

    cfg = flow_config.load_config(tmp_path)

    assert cfg == flow_config.load_config(tmp_path / "sin-archivo")
    assert any("malformado" in message for message in _module_messages(caplog))


def test_empty_model_string_degrades_to_none(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """`model = ""` is treated as absent: warning and degraded, with no invented model."""
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    _write_config(tmp_path, '[embedding]\nmodel = ""\ndevice = "cuda"\n')

    cfg = flow_config.load_config(tmp_path)

    assert cfg.embedding.model == ""
    assert cfg.embedding.provider == "none"
    assert cfg.embedding.device == "cuda"  # sibling keys are respected
    assert any("model" in message for message in _module_messages(caplog))


def test_revision_no_sha_from_toml_degrades_without_invented_sha(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """C5.5 read-path mirror: a branch/tag in the TOML never gets pinned nor invented.

    (ADR-020 §4.5).
    """
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    _write_config(tmp_path, '[embedding]\nmodel = "modelo-de-prueba"\nrevision = "main"\n')

    cfg = flow_config.load_config(tmp_path)

    assert cfg.embedding.revision == "main"  # the loader does NOT invent a SHA
    assert cfg.embedding.model == "modelo-de-prueba"
    assert cfg.embedding.provider == "none"
    assert any("revision no-SHA" in message for message in _module_messages(caplog))


def test_removed_model_default_symbols_are_not_imported_from_config() -> None:
    """C5.5: neither the MiniLM id nor its SHA live on as loader symbols."""
    assert not hasattr(flow_config, "DEFAULT_EMBEDDING_MODEL")
    assert not hasattr(flow_config, "MODEL_REVISION")
    # ADR-020: dims depend on the chosen model; there is no factory 384.
    assert not hasattr(flow_config, "DEFAULT_EMBEDDING_DIMS")


def test_unknown_key_warns_and_is_ignored(tmp_path: Path, caplog: pytest.LogCaptureFixture) -> None:
    """Key outside the canonical contract (e.g. a typo): warning + field default."""
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    _write_config(tmp_path, "[chunking]\nmaxsize = 1024\n")

    cfg = flow_config.load_config(tmp_path)

    assert cfg.chunking.max_chunk_size == 1536
    assert any("desconocida" in message for message in _module_messages(caplog))


def test_unknown_section_warns_and_is_ignored(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """Section outside the canonical contract: warning + intact defaults."""
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    _write_config(tmp_path, "[bench]\nfoo = 1\n")

    cfg = flow_config.load_config(tmp_path)

    assert cfg.embedding.model == ""
    assert any("Sección desconocida" in message for message in _module_messages(caplog))


def test_legacy_search_section_warns_and_the_loader_still_loads(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """Migration: `[search]` is no longer a contract section ⇒ warning, defaults and NO raise.

    `top_k` is declared in `opencode.json` (`TEPOCHCALLI_TOP_K`); an
    old `tepochcalli.toml` with `[search]` keeps starting (loader invariant).
    """
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    _write_config(tmp_path, "[search]\ntop_k_default = 9\n")

    cfg = flow_config.load_config(tmp_path)

    assert cfg == flow_config.load_config(tmp_path / "sin-archivo")
    assert any("Sección desconocida" in message for message in _module_messages(caplog))


def test_invalid_provider_falls_back_to_none_but_keeps_sibling_keys(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """`provider` outside {local, litellm, none} → `none` default, with a warning."""
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    _write_config(tmp_path, '[embedding]\nprovider = "azure"\ndevice = "cuda"\n')

    cfg = flow_config.load_config(tmp_path)

    assert cfg.embedding.provider == "none"
    assert cfg.embedding.device == "cuda"  # valid sibling keys are respected
    assert any("provider" in message for message in _module_messages(caplog))


def test_invalid_value_type_warns_and_uses_default(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """Wrong type (text where an integer is due) → warning + field default."""
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    _write_config(tmp_path, '[chunking]\nmax_chunk_size = "1536"\n')

    cfg = flow_config.load_config(tmp_path)

    assert cfg.chunking.max_chunk_size == 1536
    assert _module_messages(caplog)


def test_env_name_api_key_value_never_reaches_renderings_or_logs(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    """The env var's real value never appears in repr/str/f-string nor in logs; the symbol does."""
    sentinel = "sk-SENTINEL-secreto-NO-IMPRIMIBLE"
    monkeypatch.setenv("TEPOCHCALLI_EMBED_API_KEY", sentinel)
    caplog.set_level(logging.DEBUG, logger="tepochcalli_flow.config")
    _write_config(
        tmp_path,
        '[embedding]\nprovider = "litellm"\n'
        'model = "openai/text-embedding-3-small"\n'
        'env_name_api_key = "TEPOCHCALLI_EMBED_API_KEY"\n',
    )

    cfg = flow_config.load_config(tmp_path)

    for rendering in (repr(cfg), str(cfg), f"{cfg}"):
        assert "TEPOCHCALLI_EMBED_API_KEY" in rendering  # the name does
        assert sentinel not in rendering  # the value never
    logs = "\n".join(_module_messages(caplog, level=logging.DEBUG))
    assert "TEPOCHCALLI_EMBED_API_KEY" in logs  # the name does get logged
    assert sentinel not in logs


def test_api_key_from_toml_is_parsed_and_never_rendered(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """`[embedding].api_key` (wizard literal) is parsed and NEVER leaves in repr/logs.

    The real toml is gitignored and may carry the literal key; the `env_name_api_key`
    name stays the public symbol (the one that does get logged).
    """
    caplog.set_level(logging.DEBUG, logger="tepochcalli_flow.config")
    _write_config(
        tmp_path,
        f'[embedding]\nprovider = "litellm"\n'
        f'model = "openai/text-embedding-3-small"\napi_key = "{LEAK_SECRET}"\n',
    )

    cfg = flow_config.load_config(tmp_path)

    assert cfg.embedding.api_key == LEAK_SECRET
    for rendering in (repr(cfg.embedding), repr(cfg), str(cfg), f"{cfg}"):
        assert LEAK_SECRET not in rendering
    assert "TEPOCHCALLI_EMBED_API_KEY" in repr(cfg)  # the name does
    assert LEAK_SECRET not in caplog.text
    assert _module_messages(caplog) == [], "api_key is a known key: no warnings"


def test_resolve_api_key_prefers_the_environment_over_the_file(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Precedence env > file: the environment variable wins if defined."""
    env_secret = "sk-LEAK-TEST-gana-el-entorno"
    monkeypatch.setenv(flow_config.DEFAULT_ENV_NAME_API_KEY, env_secret)
    _write_config(tmp_path, f'[embedding]\napi_key = "{LEAK_SECRET}"\n')

    cfg = flow_config.load_config(tmp_path)

    assert cfg.embedding.resolve_api_key() == env_secret


def test_resolve_api_key_falls_back_to_the_file_when_the_env_is_unset(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """With no env var, the toml's literal key is the one resolving (defect fix)."""
    monkeypatch.delenv(flow_config.DEFAULT_ENV_NAME_API_KEY, raising=False)
    _write_config(tmp_path, f'[embedding]\napi_key = "{LEAK_SECRET}"\n')

    cfg = flow_config.load_config(tmp_path)

    assert cfg.embedding.resolve_api_key() == LEAK_SECRET


def test_resolve_api_key_treats_empty_and_whitespace_as_absent(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Empty or whitespace-only string = absent, in both sources; the value is trimmed."""
    monkeypatch.setenv(flow_config.DEFAULT_ENV_NAME_API_KEY, "   ")
    _write_config(tmp_path, f'[embedding]\napi_key = "  {LEAK_SECRET}  "\n')

    cfg = flow_config.load_config(tmp_path)

    assert cfg.embedding.resolve_api_key() == LEAK_SECRET
    assert flow_config.EmbeddingConfig(api_key="  ").resolve_api_key() is None


def test_resolve_api_key_is_none_when_neither_source_defines_it(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """With no env var and no `api_key` in the toml ⇒ `None` (the reader raises E_API_AUTH)."""
    monkeypatch.delenv(flow_config.DEFAULT_ENV_NAME_API_KEY, raising=False)

    cfg = flow_config.load_config(tmp_path)

    assert cfg.embedding.resolve_api_key() is None


def test_model_cache_env_resolves_under_vault(tmp_path: Path) -> None:
    """`models_dir` and both cache env vars point at `<vault>/.tepochcalli/models`.

    Saves and restores both keys BY HAND (not with `monkeypatch.delenv`):
    pytest registers nothing on its undo stack when the key does NOT exist
    (`delitem` only appends if `name in dic`), so `apply_model_cache_env`'s raw
    `os.environ[...] =` would survive teardown and leak
    `HF_HOME`/`SENTENCE_TRANSFORMERS_HOME` to the rest of the suite —
    `resolve_model_cache()` would trust a phantom cache and children with
    `HF_HUB_OFFLINE=1` would not find their models (root of the in-suite PDF failure,
    2026-10-27).
    """
    saved = {key: os.environ.pop(key, None) for key in ("SENTENCE_TRANSFORMERS_HOME", "HF_HOME")}
    try:
        expected = tmp_path / ".tepochcalli" / "models"

        cfg = flow_config.load_config(tmp_path)
        assert cfg.models_dir == expected

        # The entrypoint will call this BEFORE building any embedder (E1/T3).
        cfg.apply_model_cache_env()

        assert Path(os.environ["SENTENCE_TRANSFORMERS_HOME"]) == expected
        assert Path(os.environ["HF_HOME"]) == expected
        assert expected.is_dir()
    finally:
        for key, value in saved.items():
            if value is None:
                os.environ.pop(key, None)
            else:
                os.environ[key] = value


def test_unreadable_config_file_warns_and_falls_back_to_defaults(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """Loader contract (never raises): unreadable config → defaults + «No se pudo leer» warning.

    A `tepochcalli.toml` that exists but cannot be read produces an `OSError`
    different from `FileNotFoundError` (here a directory with the file's name
    ⇒ `IsADirectoryError`): flow startup does not break, ALL overrides are discarded
    and the reason stays in the log for diagnostics.
    """
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    (tmp_path / CONFIG_RELPATH).mkdir(parents=True)  # read_text() → IsADirectoryError

    cfg = flow_config.load_config(tmp_path)

    assert cfg == flow_config.load_config(tmp_path / "sin-archivo")
    assert any("No se pudo leer" in message for message in _module_messages(caplog))


def test_section_that_is_not_a_table_warns_and_is_ignored(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """Loader contract: a section that is not a TOML table is ignored with a warning.

    `embedding = "local"` is valid TOML (top-level key with a string),
    but it is not the contract's `[embedding]` table (spec-embeddings.md): the
    whole section is discarded and the dataclass defaults are used, with no
    startup abort nor a foreign type dragged into the merge.
    """
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    _write_config(tmp_path, 'embedding = "local"\n')

    cfg = flow_config.load_config(tmp_path)

    assert cfg.embedding == flow_config.EmbeddingConfig()
    assert any("no es una tabla TOML" in message for message in _module_messages(caplog))


def test_example_file_matches_canonical_template() -> None:
    """The committed `.example` reproduces the spec's keys exactly (D11).

    `[search]` does NOT go in the example: `top_k` is declared in `opencode.json`
    (`TEPOCHCALLI_TOP_K`) like the rest of the environment config.
    """
    raw = tomllib.loads(EXAMPLE_PATH.read_text(encoding="utf-8"))

    assert raw["embedding"] == {"provider": "none", "device": "cpu"}
    assert raw["chunking"] == {"max_chunk_size": 1536, "overlap": 192}
    assert "search" not in raw, "[search] lives in the environment (opencode.json), not in the toml"


# --- environment config: INDEXER_DIR ---------------------------------------------------


def test_indexer_dir_env_is_split_on_commas(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    r"""Multi-value `INDEXER_DIR`: split on `,` (never `os.pathsep`: `:` breaks `C:\\`)."""
    monkeypatch.setenv("INDEXER_DIR", "00-resources,03-Citations")

    cfg = flow_config.load_config(tmp_path)

    assert cfg.indexer_roots == ("00-resources", "03-Citations")


def test_indexer_dir_env_trims_spaces_and_drops_empty_values(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Trimmed spaces and discarded empty segments."""
    monkeypatch.setenv("INDEXER_DIR", " 00-resources , , 03-Citations ")

    assert flow_config.load_config(tmp_path).indexer_roots == ("00-resources", "03-Citations")


def test_indexer_roots_default_when_env_is_absent(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """With no `INDEXER_DIR`: the product default is `00-resources`."""
    monkeypatch.delenv("INDEXER_DIR", raising=False)

    assert flow_config.load_config(tmp_path).indexer_roots == ("00-resources",)


def test_indexer_roots_default_when_env_is_blank(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Empty or whitespace/separators-only `INDEXER_DIR` ⇒ default."""
    monkeypatch.setenv("INDEXER_DIR", " , ")

    assert flow_config.load_config(tmp_path).indexer_roots == ("00-resources",)


# --- anti-exfiltration guard of `[embedding].model` (TD-50) -----------------------------


@pytest.mark.parametrize(
    "malicious_model",
    [
        "openai/http://evil.example/v1",  # `://` marker
        "user@host/model",  # `@` marker (credential channel)
        "openai/httpembed-model",  # `http` marker with no `://`
    ],
)
def test_litellm_model_with_endpoint_component_degrades_to_none(
    tmp_path: Path, caplog: pytest.LogCaptureFixture, malicious_model: str
) -> None:
    """TD-50: a `model` with an endpoint is discarded — text exfiltration to that URL.

    LiteLLM derives the endpoint from `model`; if we accepted a URL/credential there,
    every user embedding would travel to a foreign host. The guard degrades to
    `none`, discards the value and warns (inventing no other model).
    """
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    _write_config(
        tmp_path,
        '[embedding]\nprovider = "litellm"\nmodel = "' + malicious_model + '"\n',
    )

    cfg = flow_config.load_config(tmp_path)

    assert cfg.embedding.model == ""
    assert cfg.embedding.provider == "none"
    assert malicious_model not in repr(cfg)  # the malicious value survives nowhere
    messages = _module_messages(caplog)
    assert any("componente de endpoint" in message for message in messages)


def test_litellm_legit_model_is_preserved(tmp_path: Path, caplog: pytest.LogCaptureFixture) -> None:
    """TD-50 positive control: a legitimate model id is NOT touched (it does not reject.

    everything).
    """
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    _write_config(
        tmp_path,
        '[embedding]\nprovider = "litellm"\nmodel = "openai/text-embedding-3-small"\n',
    )

    cfg = flow_config.load_config(tmp_path)

    assert cfg.embedding.model == "openai/text-embedding-3-small"
    assert not any("componente de endpoint" in message for message in _module_messages(caplog))


def test_endpoint_guard_only_applies_to_litellm_provider(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """The guard is exclusive to `litellm`: with `provider = "local"` the `model` is respected.

    The risk (endpoint derived from `model`) only exists on the LiteLLM path; with
    `local`, strange HuggingFace ids must be declarable without truncation.
    """
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    _write_config(tmp_path, '[embedding]\nprovider = "local"\nmodel = "user@host/model"\n')

    cfg = flow_config.load_config(tmp_path)

    assert cfg.embedding.model == "user@host/model"
    assert not any("componente de endpoint" in message for message in _module_messages(caplog))


# --- [extraction]: configurable limits with sanitization (warning + default) ----------


def test_extraction_defaults_when_absent(tmp_path: Path) -> None:
    """With no `[extraction]`: engine defaults intact (historical behaviour)."""
    cfg = flow_config.load_config(tmp_path)

    assert cfg.extraction.max_file_bytes == 104_857_600
    assert cfg.extraction.max_total_chars == 20_000_000
    assert cfg.extraction.max_output_chars == 10_000_000


def test_extraction_valid_override_is_respected(tmp_path: Path) -> None:
    """Valid override in range: respected field by field."""
    _write_config(
        tmp_path,
        "[extraction]\n"
        "max_file_bytes = 209715200\n"
        "max_total_chars = 30000000\n"
        "max_output_chars = 15000000\n",
    )

    cfg = flow_config.load_config(tmp_path)

    assert cfg.extraction.max_file_bytes == 209_715_200
    assert cfg.extraction.max_total_chars == 30_000_000
    assert cfg.extraction.max_output_chars == 15_000_000


@pytest.mark.parametrize(
    "field,literal,default",
    [
        ("max_file_bytes", "-1", 104_857_600),
        ("max_file_bytes", "0", 104_857_600),
        ("max_file_bytes", "true", 104_857_600),
        ("max_file_bytes", "1.5", 104_857_600),
        ("max_file_bytes", '"100"', 104_857_600),
        ("max_file_bytes", "1048575", 104_857_600),  # under the floor (1 MiB)
        ("max_file_bytes", "1073741825", 104_857_600),  # over the ceiling (1 GiB)
        ("max_total_chars", "-1", 20_000_000),
        ("max_total_chars", "0", 20_000_000),
        ("max_total_chars", "true", 20_000_000),
        ("max_total_chars", "1.5", 20_000_000),
        ("max_total_chars", '"100"', 20_000_000),
        ("max_total_chars", "999999", 20_000_000),  # under the floor (1M)
        ("max_total_chars", "200000001", 20_000_000),  # over the ceiling (200M)
        ("max_output_chars", "-1", 10_000_000),
        ("max_output_chars", "0", 10_000_000),
        ("max_output_chars", "true", 10_000_000),
        ("max_output_chars", "1.5", 10_000_000),
        ("max_output_chars", '"100"', 10_000_000),
        ("max_output_chars", "999999", 10_000_000),  # under the floor (1M)
        ("max_output_chars", "100000001", 10_000_000),  # over the ceiling (100M)
    ],
)
def test_extraction_invalid_value_restores_default_without_raising(
    tmp_path: Path, caplog: pytest.LogCaptureFixture, field: str, literal: str, default: int
) -> None:
    """Negative/zero/bool/float/str/out-of-range ⇒ field default, warning, never raises."""
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    _write_config(tmp_path, f"[extraction]\n{field} = {literal}\n")

    cfg = flow_config.load_config(tmp_path)  # does not raise

    assert getattr(cfg.extraction, field) == default
    assert any(field in message for message in _module_messages(caplog)), (
        "warning naming the rejected field"
    )


# --- [chunking]: type+range ranges and pair guard (warning + default) ------------


def test_chunking_valid_override_is_respected(tmp_path: Path) -> None:
    """Valid override in range (and at the edges): respected field by field."""
    _write_config(tmp_path, "[chunking]\nmax_chunk_size = 1024\noverlap = 128\n")

    cfg = flow_config.load_config(tmp_path)

    assert cfg.chunking.max_chunk_size == 1024
    assert cfg.chunking.overlap == 128


@pytest.mark.parametrize(
    "field,literal,default",
    [
        ("max_chunk_size", "-1", 1536),
        ("max_chunk_size", "0", 1536),
        ("max_chunk_size", "true", 1536),
        ("max_chunk_size", "1.5", 1536),
        ("max_chunk_size", '"1536"', 1536),
        ("max_chunk_size", "255", 1536),  # under the floor (256)
        ("max_chunk_size", "32769", 1536),  # over the ceiling (32768)
        ("overlap", "-1", 192),
        ("overlap", "true", 192),
        ("overlap", "1.5", 192),
        ("overlap", '"192"', 192),
        ("overlap", "32768", 192),  # over the ceiling (32767)
    ],
)
def test_chunking_invalid_value_restores_field_default(
    tmp_path: Path, caplog: pytest.LogCaptureFixture, field: str, literal: str, default: int
) -> None:
    """Negative/zero-in-size/bool/float/str/out-of-range ⇒ field default, with no raise."""
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    _write_config(tmp_path, f"[chunking]\n{field} = {literal}\n")

    cfg = flow_config.load_config(tmp_path)  # does not raise

    assert getattr(cfg.chunking, field) == default
    assert any(field in message for message in _module_messages(caplog))


@pytest.mark.parametrize("size,overlap", [(1024, 1024), (1024, 2000), (256, 256)])
def test_chunking_overlap_not_smaller_than_size_restores_both_defaults(
    tmp_path: Path, caplog: pytest.LogCaptureFixture, size: int, overlap: int
) -> None:
    """`overlap >= max_chunk_size` pair ⇒ BOTH defaults 1536/192 (no intermediates)."""
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    _write_config(tmp_path, f"[chunking]\nmax_chunk_size = {size}\noverlap = {overlap}\n")

    cfg = flow_config.load_config(tmp_path)

    assert cfg.chunking.max_chunk_size == 1536
    assert cfg.chunking.overlap == 192
    assert any("Pareja [chunking] inválida" in message for message in _module_messages(caplog))


# --- [embedding].device / env_name_api_key: sanitization with no degradation ------


@pytest.mark.parametrize("device", ["cpu", "cuda", "cuda:0", "cuda:12", "mps", "auto"])
def test_valid_device_is_respected(tmp_path: Path, device: str) -> None:
    """The six admitted values (exact lowercase, `cuda:N` ≥0) pass intact."""
    _write_config(tmp_path, f'[embedding]\ndevice = "{device}"\n')

    assert flow_config.load_config(tmp_path).embedding.device == device


@pytest.mark.parametrize("device_literal", ['"gpu"', '"cuda:"', '"cuda:x"', '"CUDA"', '""', "137"])
def test_invalid_device_defaults_to_cpu_keeping_provider_and_model(
    tmp_path: Path, caplog: pytest.LogCaptureFixture, device_literal: str
) -> None:
    """Invalid device ⇒ `cpu` with a warning; intact provider/model (does NOT degrade)."""
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    _write_config(
        tmp_path,
        '[embedding]\nprovider = "local"\nmodel = "org/modelo"\n'
        f'revision = "{"a" * 40}"\ndevice = {device_literal}\n',
    )

    cfg = flow_config.load_config(tmp_path)

    assert cfg.embedding.device == "cpu"
    assert cfg.embedding.provider == "local"
    assert cfg.embedding.model == "org/modelo"
    assert any("device inválido" in m or "device" in m for m in _module_messages(caplog))


def test_valid_env_name_api_key_is_respected(tmp_path: Path) -> None:
    """Valid environment name: respected as-is."""
    _write_config(tmp_path, '[embedding]\nenv_name_api_key = "MI_CLAVE_1"\n')

    assert flow_config.load_config(tmp_path).embedding.env_name_api_key == "MI_CLAVE_1"


@pytest.mark.parametrize("bad_name", ["", "1ABC", "CON ESPACIO", "con-guion"])
def test_invalid_env_name_api_key_defaults_and_keeps_api_key(
    tmp_path: Path, caplog: pytest.LogCaptureFixture, bad_name: str
) -> None:
    """Impossible name ⇒ default with a warning; intact `api_key` and never in logs/repr."""
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    _write_config(
        tmp_path,
        f'[embedding]\nenv_name_api_key = "{bad_name}"\napi_key = "{LEAK_SECRET}"\n',
    )

    cfg = flow_config.load_config(tmp_path)

    assert cfg.embedding.env_name_api_key == "TEPOCHCALLI_EMBED_API_KEY"
    assert cfg.embedding.api_key == LEAK_SECRET
    assert LEAK_SECRET not in caplog.text
    assert LEAK_SECRET not in repr(cfg.embedding)
    assert any("env_name_api_key inválido" in m for m in _module_messages(caplog))
