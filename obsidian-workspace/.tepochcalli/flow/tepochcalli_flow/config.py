"""Flow configuration: loading of `tepochcalli.toml` with fallbacks to defaults (T3).

Sources of truth for keys and defaults:

* specs/spec-embeddings.md §"`tepochcalli.toml` structure (root of `.tepochcalli/`)" (D11):
  canonical template — no default model / 1536 bytes / 192 bytes / top_k 5.
* specs/spec-rag-engine.md §Embeddings — E1: `[embedding] device`, default `"cpu"`.
* ADR-020: embeddings with no default model nor revision (C5.5: no fallback).

Error policy (T3 decision): the loader **never raises**, except `ModelDirError`
(`MODEL_DIR` escaping the vault, B′ boundary). Missing file =
defaults (no model ⇒ warning and `provider = "none"`); malformed TOML = warning +
defaults (all overrides are lost); unknown key/section, wrong
type or `provider` outside
{local, litellm, none} = warning + default of that field (sibling overrides are
respected). Everything is logged with `logging.getLogger(__name__)`.

Environment config: besides the toml, `load_config` reads `INDEXER_DIR` (indexable
roots by default, `Config.indexer_roots`). `TEPOCHCALLI_TOP_K` (the `search`
default) is NOT read here: `tepochcalli_mcp.budget` consumes it at import,
where there is also no vault to read the toml from.

Security: two key sources, env > file (2026-10-28 cross-layer fix).
`env_name_api_key` is the NAME of the variable; `api_key` is the literal key
the wizard writes in the
gitignored toml. Neither is rendered: `api_key` carries `repr=False` and
the loader log only names `env_name_api_key` (docs/SECURITY.md;
spec-embeddings.md §Security Considerations).

This module is domain code: it does NOT import `cocoindex` nor `lancedb` (architecture
test, T9).
"""

from __future__ import annotations

import logging
import os
import re
import tomllib
from collections.abc import Iterator
from dataclasses import Field, dataclass, field, fields, replace
from pathlib import Path
from typing import Any, ClassVar, Final, Literal, Protocol
from urllib.parse import urlparse

logger = logging.getLogger(__name__)

CONFIG_RELPATH: Final = Path(".tepochcalli/tepochcalli.toml")
MODELS_RELPATH: Final = Path(".tepochcalli/models")

type EmbeddingProvider = Literal["local", "litellm", "none"]
"""Values of `[embedding].provider` — closed domain (D15/T6)."""

DEFAULT_EMBEDDING_PROVIDER: Final[EmbeddingProvider] = "none"
"""Default provider; `none` = degraded installation (D15/T6)."""

type EmbeddingPrecision = Literal["fp32", "fp16"]
"""Values of `[embedding].precision` — closed domain (T11b/A4b, CP-B26-6)."""

DEFAULT_EMBEDDING_PRECISION: Final[EmbeddingPrecision] = "fp32"
"""Default precision; `fp16` applies only on CUDA (see `_resolve_embedding`)."""

EMBEDDING_PRECISIONS: Final = ("fp32", "fp16")
"""Accepted values of `[embedding].precision` — exact lowercase only."""

DEFAULT_EMBEDDING_DEVICE: Final = "cpu"
DEFAULT_ENV_NAME_API_KEY: Final = "TEPOCHCALLI_EMBED_API_KEY"
DEFAULT_MAX_CHUNK_SIZE: Final = 1536
DEFAULT_CHUNK_OVERLAP: Final = 192
MIN_MAX_CHUNK_SIZE: Final = 256
MAX_MAX_CHUNK_SIZE: Final = 32768
MIN_CHUNK_OVERLAP: Final = 0
MAX_CHUNK_OVERLAP: Final = 32767
DEFAULT_TOP_K: Final = 5
DEFAULT_MAX_FILE_BYTES: Final = 104_857_600
"""Engine default for `[extraction].max_file_bytes` (100 MiB; F5)."""
DEFAULT_MAX_TOTAL_CHARS: Final = 20_000_000
"""Engine default for `[extraction].max_total_chars` (glyphs, double pass)."""
DEFAULT_MAX_OUTPUT_CHARS: Final = 10_000_000
"""Engine default for `[extraction].max_output_chars` (output chars)."""
DEFAULT_IDLE_UNLOAD_SECONDS: Final = 300
"""Default read-model idle TTL (`[embedding].idle_unload_seconds`, D-7 beta.26)."""
MIN_IDLE_UNLOAD_SECONDS: Final = 0
"""`0` disables the idle unload (release after a local write still applies)."""
MAX_IDLE_UNLOAD_SECONDS: Final = 86_400
"""Upper bound of the idle TTL (24 h)."""
MIN_MAX_FILE_BYTES: Final = 1_048_576
MAX_MAX_FILE_BYTES: Final = 1_073_741_824
MIN_MAX_TOTAL_CHARS: Final = 1_000_000
MAX_MAX_TOTAL_CHARS: Final = 200_000_000
MIN_MAX_OUTPUT_CHARS: Final = 1_000_000
MAX_MAX_OUTPUT_CHARS: Final = 100_000_000
DEFAULT_INDEXER_ROOTS: Final[tuple[str, ...]] = ("00-resources",)
"""Roots indexed when `INDEXER_DIR` declares none (`citation.RESOURCES_DIR`).

Own literal because `citation` imports this module (the domain points
inward): a reverse import would be circular.
"""

INDEXER_DIR_ENV: Final = "INDEXER_DIR"
"""Roots to index declared in `opencode.json` (`mcp.servers.*.environment`).

Multi-value separated by COMMAS — never `os.pathsep`: `:` collides with `C:\\`.
Paths are vault-relative; the edge (`paths.validate_roots`) rejects those
falling outside (B′).
"""

TOP_K_ENV: Final = "TEPOCHCALLI_TOP_K"
"""Name of the env with the `search.top_k` default (`opencode.json` → `environment`).

Consumed by `tepochcalli_mcp.budget` at import (not here: the toml does not declare it).
"""

MODEL_DIR_ENV: Final = "MODEL_DIR"
"""Model destination declared in `opencode.json` (`mcp.servers.*.environment`).

Canonical (ADR-023 §4.3): read by the wizard, the MCP and this loader. Vault-relative
or absolute INSIDE the vault; `..`/symlink escape ⇒ `ModelDirError`
(B′ boundary) BEFORE the first write. With no variable ⇒ default
`vault_root / MODELS_RELPATH` + DEBUG line, zero failure.
"""


class ModelDirError(ValueError):
    """`MODEL_DIR` escaping the vault — B′ boundary (ADR-023 §4.3).

    `ValueError`: the shared `internal_guard` guard translates it to
    `VALIDATION_ERROR` (before the generic `except Exception`), so the
    edge answers the canonical code without touching the error mapping.
    """


def is_under_runtime(path: Path, vault_root: Path) -> bool:
    """Check whether `path` hangs from the vault runtime (`.tepochcalli/`) — B′ (ADR-023 §4.3).

    Single derivation of “under the runtime”: used by the warning of
    `resolve_models_dir`, `model_dir_problems` and `display_model_dir` — before
    they were three distinct checks that could diverge. Only the anchor is normalized
    (`vault_root`); `path` is compared as-is so that the unresolved default
    —the `<vault>/.tepochcalli/models` symlink— keeps counting as inside
    the runtime despite pointing outside (`HF_HOME` requires the symlink path).
    """
    return path.is_relative_to((vault_root / ".tepochcalli").resolve())


def resolve_models_dir(vault_root: Path) -> Path:
    """Resolve the model destination from `MODEL_DIR` or the canonical default.

    With no variable ⇒ `vault_root / MODELS_RELPATH` UNRESOLVED + DEBUG, no
    failure (the symlink path is preserved: `apply_model_cache_env` publishes
    `HF_HOME` over it, contract of `<vault>/.tepochcalli/models`). With a value,
    if it resolves to the SAME destination as the canonical default it is accepted and returned
    unresolved (a symlink to another disk is legitimate): `..`, invalid path or
    symlink escape ⇒ `ModelDirError` before creating anything; inside the vault
    but outside `.tepochcalli/` ⇒ log warning and used anyway (accumulation
    with no surprises, ADR-023 §4.5).
    """
    raw = (os.environ.get(MODEL_DIR_ENV) or "").strip()
    default = vault_root / MODELS_RELPATH
    if not raw:
        logger.debug("MODEL_DIR absent: default %s", default)
        return default
    candidate = Path(raw)
    if ".." in candidate.parts:
        raise ModelDirError(f"MODEL_DIR with '..' segments (vault escape): {raw!r}")
    root = vault_root.resolve()
    try:
        resolved = (candidate if candidate.is_absolute() else root / candidate).resolve()
        canonical = default.resolve()
    except (ValueError, RuntimeError, OSError) as exc:
        # null byte / symlink loop / FS error when resolving: the path is
        # unusable, just like an escape — user validation, not INTERNAL.
        # Exception type only: `Path.resolve` text may carry absolute paths.
        raise ModelDirError(f"invalid MODEL_DIR: {raw!r} ({type(exc).__name__})") from None
    if resolved == canonical:
        # The payload declares the canonical default: accepted even though
        # `.tepochcalli/models` is a symlink to another disk (benchmarks and moved
        # models), and returned UNRESOLVED — `HF_HOME` publishes this path.
        logger.debug("canonical MODEL_DIR: %s", raw)
        return default
    if not resolved.is_relative_to(root):
        # The message travels to the client (`validation_error(str(exc))`): only the
        # raw value, never the resolved root — `rag_status` promises not to leak the home.
        raise ModelDirError(f"MODEL_DIR outside the vault (B′): {raw!r}")
    if not is_under_runtime(resolved, root):
        logger.warning("MODEL_DIR %r outside .tepochcalli/ (used anyway)", raw)
    return resolved


VAULT_ROOT_ENV: Final = "TEPOCHCALLI_VAULT_ROOT"
"""Override of the vault root (tests/alternative vaults); default: the payload's.

Lives here (S2) and not in `app`: the `embed-check` gate resolves the root without
importing the engine (`cocoindex`/`SentenceTransformerEmbedder` of `app.py`).
`app` re-exports it for its existing consumers.
"""


def resolve_vault_root() -> Path:
    """Resolve the vault root (absolute): env `TEPOCHCALLI_VAULT_ROOT` or the payload's.

    The `__file__`-based derivation is stable because the package is editable from
    `<vault>/.tepochcalli/flow/` (same layout the wizard installs, D2):
    this file hangs from the same directory as `app.py`, so
    `parents[3]` gives the same vault. Always resolved: `source_path` and the
    walk must be cwd-independent (same rule as the MCP composition
    root).
    """
    override = os.environ.get(VAULT_ROOT_ENV)
    if override:
        return Path(override).resolve()
    return Path(__file__).resolve().parents[3]


def is_sha40(revision: str) -> bool:
    """ADR-020 §4.5: `revision` is a 40-hex commit SHA, never a branch nor a tag.

    Same rule as the wizard (`domain::is_sha40_revision`, gate before the
    first connect); here the read path applies it when loading the TOML.
    """
    return re.fullmatch(r"[0-9a-fA-F]{40}", revision) is not None


def model_slug(model: str) -> str:
    """Safe directory name for a model id (no `/` nor separators).

    HuggingFace ids can carry `org/name` (`BAAI/bge-m3`): the `/`
    is replaced by `__` so that `<models>/<slug>@<sha>/` is ONE directory
    level and not a nested path. The wizard shares the formula (F6) when
    materializing the model.
    """
    return model.replace("/", "__")


EMBEDDING_PROVIDERS: Final = ("local", "litellm", "none")
"""Accepted values of `[embedding].provider` — `none` is the 3rd value (D15, T6).

`none` (degraded installation, wizard exit 5) was inexpressable until
T6: the loader warned about it and fell to `local` SILENTLY precisely when the
degraded config writes it. It is a fact correction (ADR-007 had already
decided the `none` state) ⇒ no new ADR (plan §2 D15).
"""
_KNOWN_SECTIONS: Final = ("embedding", "chunking", "extraction")


@dataclass(frozen=True)
class EmbeddingConfig:
    """`[embedding]` section — spec-embeddings.md §tepochcalli.toml; device: E1 (D11).

    `env_name_api_key` is the variable name and `api_key` the literal key the
    wizard writes in the gitignored toml; both are only used with
    `provider = "litellm"` and ALWAYS via `resolve_api_key()`.
    """

    provider: EmbeddingProvider = DEFAULT_EMBEDDING_PROVIDER
    model: str = ""
    revision: str = ""
    """SHA of the model's HF revision — `[embedding].revision` (T6/D59).

    No defaults (ADR-020/C5.5): the user declares their model and its 40-hex
    SHA; with no configured model the loader warns and degrades to `provider = "none"`.
    """

    device: str = DEFAULT_EMBEDDING_DEVICE
    """`cpu|cuda|cuda:N|mps|auto` (exact lowercase, ADR-015); invalid ⇒ `cpu` with warning."""
    env_name_api_key: str = DEFAULT_ENV_NAME_API_KEY
    """Environment name `^[A-Za-z_][A-Za-z0-9_]*$`; invalid ⇒ default with warning."""
    api_key: str | None = field(default=None, repr=False)
    """LITERAL key of the toml (the wizard writes it in the gitignored file).

    `repr=False`: neither `repr(EmbeddingConfig())` nor `repr(Config())` exposes it —
    in logs only the `env_name_api_key` symbol appears. Always resolved via
    `resolve_api_key()`, never reading the field raw.
    """

    api_base: str | None = None
    """Base URL of the API endpoint (`[embedding].api_base`, F1.1 beta.17) — `litellm` only.

    Additive and optional: absent ⇒ the id passes to LiteLLM as-is (native routes
    intact); present and valid ⇒ effective model `openai/<id>` + `api_base`
    kwarg (see `litellm_model_and_kwargs`). Malformed ⇒ warning and
    `provider = "none"` in the loader, never raises.
    """

    api_version: str | None = None
    """Azure API version (`[embedding].api_version`, beta.17 Azure exception).

    Additive and optional, consumed only by the Azure route: the stored `model` is
    the deployment and the kwarg is `api_version`. Present ⇒ non-empty string with no
    spaces (invalid ⇒ degrades to `none` with warning).
    """

    last_probe_dims: int = 0
    """Dims of the last manual API probe the wizard persists (F4.3 beta.17).

    Additive and optional: `0` = never probed (or the wizard does not write it yet —
    persistence belongs to the closing slice); `rag_status` omits it then.
    """

    last_probe_latency_ms: int = 0
    """Latency ms of the last manual probe (pair of `last_probe_dims`); `0` = absent."""

    last_probe_cause: str | None = None
    """Classified cause of the last failed probe (short token); `None` if no failure."""

    trust_remote_code: bool = False
    """Attestation of informed consent to execute repo HF code.

    Additive and `false` by default: it does NOT authorize downloading nor executing
    remote code in non-interactive mode. Only the wizard, after explicit consent,
    activates the gate's `--trust-remote-code` flag; Python merely records it.
    """

    idle_unload_seconds: int = DEFAULT_IDLE_UNLOAD_SECONDS
    """Idle TTL of the MCP read model (`[embedding].idle_unload_seconds`, D-7).

    Integer in [0, 86400]; `0` disables the idle release (the post-write
    release still applies). Absent ⇒ 300; any invalid value (bool/float/str/
    negative/out-of-range) ⇒ loader warning + 300 for this field (spec-
    model-lifecycle §Config key). Adds NO `rag_status` field.
    """

    precision: EmbeddingPrecision = DEFAULT_EMBEDDING_PRECISION
    """Local-load precision (`[embedding].precision`, T11b/A4b, CP-B26-6).

    `fp32` (default) or `fp16`, exact lowercase; invalid value/type ⇒
    loader warning + `fp32` for this field, siblings intact, provider
    never degraded for this key. Only `fp16` + `cuda*` changes the load
    (custom op in `embedder_op.py`); elsewhere it is ignored. Adds NO
    `rag_status` field and does not change the VRAM estimate.
    """

    def resolve_api_key(self) -> str | None:
        """Resolve the provider key: env named by `env_name_api_key`, else `api_key`, else `None`.

        Single implementation of the precedence (env > file) for both
        readers (`app.py` and `tepochcalli_mcp/embedder.py`). Trims whitespace and
        treats the empty string as absent; returns ONLY the value by hand, which
        must never be concatenated into messages, `repr` nor logs.
        """
        from_env = os.environ.get(self.env_name_api_key, "").strip()
        if from_env:
            return from_env
        return (self.api_key or "").strip() or None


def litellm_model_and_kwargs(
    model: str, api_base: str | None, api_version: str | None
) -> tuple[str, dict[str, str]]:
    """SINGLE construction of the API op (F1.2): `(effective model, kwargs)` for LiteLLM.

    * With `api_version` (Azure route): `azure/<deployment>` (anti-double) +
      `api_base` (if any) and `api_version` kwargs.
    * With `api_base`: `openai/<id>` (anti-double) + `api_base` kwarg — documented
      requirement for OpenAI-compatible endpoints (beta.16 report §3).
    * With neither base nor version: the id as-is and no kwargs (native routes intact).

    The TOML stores the user's bare id; this normalization lives only here
    and is used alike by the write path (`app._build_embedder`) and the read path
    (`tepochcalli_mcp.embedder.build_read_cut`).
    """
    base = api_base or None
    version = api_version or None
    if version is not None:
        effective = model if model.startswith("azure/") else f"azure/{model}"
        kwargs: dict[str, str] = {}
        if base is not None:
            kwargs["api_base"] = base
        kwargs["api_version"] = version
        return effective, kwargs
    if base is not None:
        effective = model if model.startswith("openai/") else f"openai/{model}"
        return effective, {"api_base": base}
    return model, {}


_LOOPBACK_HOSTS: Final = frozenset({"localhost", "127.0.0.1", "::1"})
"""Loopback hosts admitted with `http` in `api_base` (F1.1: https except loopback)."""


def _is_valid_api_base(value: str) -> bool:
    """Usable `api_base`? https/http-loopback, with no userinfo/query/fragment/suffix.

    C1 (corrector): ALL component reading of `urlparse` goes in a single
    `try/except ValueError` — `urlparse` raises on parse (unclosed IPv6,
    netloc with unsafe NFKC characters like `／`) and `.port` raises when read
    (non-numeric or out of range); the loader degrades to `none`, never raises.
    """
    if not value or not value.isascii() or any(ch.isspace() for ch in value):
        return False
    try:
        parsed = urlparse(value)
        hostname = parsed.hostname
        username = parsed.username
        password = parsed.password
        port = parsed.port
    except ValueError:
        return False
    if parsed.scheme not in ("https", "http") or hostname is None:
        return False
    if port is not None and not 1 <= port <= 65535:
        return False
    if parsed.scheme == "http" and hostname not in _LOOPBACK_HOSTS:
        return False
    if username is not None or password is not None:
        return False
    if parsed.query or parsed.fragment:
        return False
    return not parsed.path.rstrip("/").endswith("/embeddings")


def _is_valid_api_version(value: str) -> bool:
    """Usable `api_version`? Non-empty string with no spaces (Azure route, F1.1)."""
    return bool(value) and not any(character.isspace() for character in value)


_DEVICE_RE: Final = re.compile(r"^(cpu|cuda|cuda:\d+|mps|auto)$")
"""Admitted devices of `[embedding].device` — exact lowercase (ADR-015, like the wizard).
`auto` is admitted by validation but rejected by `sentence-transformers` 6.3 at load."""


def _is_valid_device(value: str) -> bool:
    """Usable `device`? Only `cpu` | `cuda` | `cuda:N` (N≥0) | `mps` | `auto`."""
    return _DEVICE_RE.fullmatch(value) is not None


_API_KEY_ENV_RE: Final = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*$")
"""Environment-variable name pattern for `[embedding].env_name_api_key`."""


def _is_valid_env_name_api_key(value: str) -> bool:
    """Is `env_name_api_key` a searchable environment name? `^[A-Za-z_][A-Za-z0-9_]*$`."""
    return _API_KEY_ENV_RE.fullmatch(value) is not None


LATENCY_GATE_THRESHOLD_MS: Final = 10_000
"""Beta.18 D-GATE gate (spec-mcp-server §beta.18 amendment): API probe >10 s aborts the refresh."""

EMBED_TIMEOUT_SECONDS: Final = 120.0
"""Timeout of an embed inference (beta.17 corrector): ONE shared constant.

Used by the wizard's manual probe (`flow/__main__.cmd_embed_probe`, which
passes it as a `timeout` kwarg to the pinned call) and by the MCP read path
(`tepochcalli_mcp.embedder.EMBED_TIMEOUT`, same value injectable in tests).
120 s = the probe's historical in-process bound.
"""


_OOM_CLASS_NAMES: Final = frozenset({"OutOfMemoryError"})
"""Class names that mean allocator refusal (beta.26): matched by NAME only.

Pinned torch stub (`torch/_C/__init__.pyi`, read-only) defines
`OutOfMemoryError`/`AcceleratorError` under `torch._C`; matching by name
keeps this domain module free of any torch import.
"""

OOM_MESSAGE_TOKENS: Final = (
    "out of memory",
    "cudaerrormemoryallocation",
    "outofmemory",
    "cublas_status_alloc_failed",
)
"""Lowercased OOM message fragments, shared by flow and MCP (e.g. a CUDA `AcceleratorError`).

Beta.27 S2b adds `cublas_status_alloc_failed` (beta.26 field log: a
`RuntimeError: CUDA error: CUBLAS_STATUS_ALLOC_FAILED …` that travelled
`cause=null`); it classifies the SAME closed wire token `out_of_memory`."""

DEVICE_MESSAGE_TOKENS: Final = (
    "cudaerrornodevice",
    "no cuda device",
    "no cuda gpus are available",
    "device unavailable",
    "no device available",
    "torch not compiled with cuda",
    "found no nvidia driver",
)
"""Lowercased device-missing message fragments shared by flow and MCP (beta.26 closed token),
including torch's CPU-build and no-driver messages."""

VRAM_CAUSES: Final = ("out_of_memory", "device_unavailable")
"""Closed VRAM refusal causes, in canonical order (consumed by the MCP validation and parsing)."""


def vram_cause_from_text(text: str) -> str | None:
    """Return the closed VRAM cause from message text (OOM fragments first, then device).

    Shared by `_local_resource_token` (flow) and the MCP child-stderr parser
    (`refresh_child.child_cause_token`): lowercased fragments only, an explicit
    `cause=` token is read by the caller first.
    """
    lowered = text.lower()
    if any(token in lowered for token in OOM_MESSAGE_TOKENS):
        return "out_of_memory"
    if any(token in lowered for token in DEVICE_MESSAGE_TOKENS):
        return "device_unavailable"
    return None


def cause_chain(exc: BaseException) -> Iterator[BaseException]:
    """Yield `exc` and its `__cause__`/`__context__` chain once each (cycle-safe)."""
    seen: set[int] = set()
    current: BaseException | None = exc
    while current is not None and id(current) not in seen:
        seen.add(id(current))
        yield current
        current = current.__cause__ or current.__context__


def _local_resource_token(node: BaseException) -> str | None:
    """Beta.26 closed local token for one chain node, by class name/message only.

    A bare `AcceleratorError` with neither an OOM nor a device-missing
    message classifies nothing; message matching is case-insensitive and
    stays on this classification path (never an import, never free text
    put on the wire as such).
    """
    if type(node).__name__ in _OOM_CLASS_NAMES:
        return "out_of_memory"
    return vram_cause_from_text(str(node))


def provider_cause_token(exc: BaseException) -> str | None:
    """Return the closed provider-cause token by `status_code`/class (F1.5), or `None`.

    ONE single table for both sides of the seam (corrector): consumed by
    `flow/__main__._probe_cause` (`network` fallback if `None`) and
    `tepochcalli_mcp.embedder._provider_cause` (→ `INTERNAL` with no cause if
    `None`). Robust across pinned litellm versions: `status_code` rules
    when the exception carries it.

    Beta.26 adds two closed local tokens —`out_of_memory` and
    `device_unavailable` (ADR-035)— recognised across the cause chain by
    exception class name/message (see `_local_resource_token`). The
    historical tokens above still rule on the surface exception exactly
    as before; only when they do not classify does the chain walk run.
    """
    status = getattr(exc, "status_code", None)
    name = type(exc).__name__
    if status in (401, 403) or name in {"AuthenticationError", "PermissionDeniedError"}:
        return "auth"
    if status == 404 or name == "NotFoundError":
        return "not_found"
    if status == 400 or name == "BadRequestError":
        return "bad_request"
    if status == 429 or name == "RateLimitError":
        return "rate_limited"
    if isinstance(exc, TimeoutError) or name in {"Timeout", "APITimeoutError"}:
        return "timeout"
    if isinstance(exc, ConnectionError) or name in {"APIConnectionError", "ConnectError"}:
        return "network"
    for node in cause_chain(exc):
        token = _local_resource_token(node)
        if token is not None:
            return token
    return None


@dataclass(frozen=True)
class ChunkingConfig:
    """`[chunking]` section — in BYTES, not chars (F4/D11, spec-rag-engine.md §Chunking).

    Admitted ranges (loader = spec F4 = example): `max_chunk_size` in
    [256, 32768] bytes, `overlap` in [0, 32767] bytes and the pair requires
    effective `overlap < max_chunk_size`; out of range or non-`int`
    type ⇒ warning + default (the invalid pair restores BOTH defaults).
    """

    max_chunk_size: int = DEFAULT_MAX_CHUNK_SIZE
    overlap: int = DEFAULT_CHUNK_OVERLAP


@dataclass(frozen=True)
class ExtractionConfig:
    """`[extraction]` section: per-file size and PDF extraction limits.

    With no key in the TOML the engine default rules (historical behavior);
    out-of-range value or non-`int` type ⇒ warning + default of that field
    (never raises). Admitted ranges: `max_file_bytes` in [1 MiB, 1 GiB],
    `max_total_chars` in [1M, 200M] glyphs, `max_output_chars` in [1M, 100M].
    `max_chars_per_page` (100000) is internal and NOT configurable.
    """

    max_file_bytes: int = DEFAULT_MAX_FILE_BYTES
    max_total_chars: int = DEFAULT_MAX_TOTAL_CHARS
    max_output_chars: int = DEFAULT_MAX_OUTPUT_CHARS


@dataclass(frozen=True)
class Config:
    """Resolved flow configuration for a vault.

    Equality compares the parsed sections, not `models_dir` (two configs with
    the same configuration over different vault roots are equal).
    """

    models_dir: Path = field(compare=False)
    embedding: EmbeddingConfig = EmbeddingConfig()
    chunking: ChunkingConfig = ChunkingConfig()
    extraction: ExtractionConfig = ExtractionConfig()
    indexer_roots: tuple[str, ...] = DEFAULT_INDEXER_ROOTS
    """Default indexable roots (`INDEXER_DIR`), vault-relative (ADR-010)."""

    @property
    def embedding_model_path(self) -> Path:
        """Stable local snapshot of the embedder: `<models>/<slug>@<sha>/` (T6/D59).

        It is the ONLY reference of both paths: the write path materializes/loads
        this directory and the read path requires it (without downloading). `embedding.model`
        stays the ID for display/`rag_status`; the SHA comes from
        `embedding.revision`.
        """
        return self.models_dir / f"{model_slug(self.embedding.model)}@{self.embedding.revision}"

    def apply_model_cache_env(self) -> None:
        """Fix the vault model cache in the process environment.

        To be called BEFORE building any embedder (entrypoint/lifespan,
        spec-rag-engine.md §Embeddings — E1/T3): `SENTENCE_TRANSFORMERS_HOME` and
        `HF_HOME` point to `<vault>/.tepochcalli/models` so that download
        happens once under the self-contained vault and never in `~/.cache`
        (spec-embeddings.md §Model cache and §Alternatives Considered).
        Creates the directory if it does not exist.
        """
        self.models_dir.mkdir(parents=True, exist_ok=True)
        os.environ["SENTENCE_TRANSFORMERS_HOME"] = str(self.models_dir)
        os.environ["HF_HOME"] = str(self.models_dir)


def load_config(vault_root: Path) -> Config:
    """Resolve the flow config for `vault_root` (see module docstring).

    Reads `<vault_root>/.tepochcalli/tepochcalli.toml` (optional) and merges it
    over the canonical defaults; returns an immutable `Config` ready for the
    entrypoint, which must call `config.apply_model_cache_env()` before
    building the embedder.

    Migration: `[search]` is no longer a contract section (`top_k` is declared
    in `opencode.json` via `TEPOCHCALLI_TOP_K`); an old toml carrying it
    only gets the unknown-section warning — the loader still does not raise.

    The exception is `MODEL_DIR`: a value escaping the vault (`..`/symlink)
    ⇒ `ModelDirError` (B′ boundary, ADR-023 §4.3) BEFORE any write.
    """
    config_path = vault_root / CONFIG_RELPATH
    raw = _read_toml(config_path)
    _warn_unknown_sections(raw, config_path)
    resolved = Config(
        models_dir=resolve_models_dir(vault_root),
        embedding=_resolve_embedding(_section(raw, "embedding", config_path), config_path),
        chunking=_resolve_chunking(_section(raw, "chunking", config_path), config_path),
        extraction=_resolve_extraction(_section(raw, "extraction", config_path), config_path),
        indexer_roots=_indexer_roots_from_env(),
    )
    logger.debug(
        "Config from %s: provider=%s model=%s device=%s env_name_api_key=%s "
        "(only the variable name is propagated, never its value)",
        config_path,
        resolved.embedding.provider,
        resolved.embedding.model,
        resolved.embedding.device,
        resolved.embedding.env_name_api_key,
    )
    return resolved


def _indexer_roots_from_env() -> tuple[str, ...]:
    """Roots of `INDEXER_DIR`: split by `,`, `strip()` and discard empties.

    Absent, empty or separators-only ⇒ `DEFAULT_INDEXER_ROOTS`. No path is validated
    here (the loader does no I/O nor raises, except `ModelDirError`
    from `MODEL_DIR` — B′): the MCP edge
    (`paths.validate_roots`) demands existence and that the root fall inside the
    vault, accepting an absolute one resolving inside (B′/D47).
    """
    raw = os.environ.get(INDEXER_DIR_ENV, "")
    roots = tuple(part.strip() for part in raw.split(",") if part.strip())
    return roots or DEFAULT_INDEXER_ROOTS


def _read_toml(config_path: Path) -> dict[str, object]:
    """Return the parsed TOML or `{}` if the file is missing, unreadable or malformed."""
    try:
        raw: dict[str, object] = tomllib.loads(config_path.read_text(encoding="utf-8"))
    except FileNotFoundError:
        return {}
    except (UnicodeDecodeError, tomllib.TOMLDecodeError) as exc:
        logger.warning(
            "Malformed TOML in %s (%s); overrides discarded, defaults used",
            config_path,
            exc,
        )
        return {}
    except OSError as exc:
        logger.warning("Could not read %s (%s); defaults used", config_path, exc)
        return {}
    return raw


def _warn_unknown_sections(raw: dict[str, object], config_path: Path) -> None:
    """Warns about sections outside the canonical contract (spec-embeddings.md)."""
    for name in raw:
        if name not in _KNOWN_SECTIONS:
            logger.warning(
                "Unknown section [%s] in %s; ignored (contract: spec-embeddings.md)",
                name,
                config_path,
            )


def _section(raw: dict[str, object], name: str, config_path: Path) -> dict[str, object]:
    """Extract the TOML table of a known section; `{}` if absent or non-table."""
    value = raw.get(name)
    if value is None:
        return {}
    if not isinstance(value, dict):
        logger.warning("Section [%s] of %s is not a TOML table; ignored", name, config_path)
        return {}
    return value


class _DataclassSection(Protocol):
    """Structural protocol of a config section (always a frozen dataclass).

    `dataclasses.fields`/`dataclasses.replace` demand `DataclassInstance` —the
    typeshed internal protocol— and an unbounded `SectionT` does not satisfy it
    (`--strict` rejects it at the edge). The ONLY member that
    protocol inspects is declared here, so that the TypeVar bound of
    `_merge_section` is real without relaxing the check nor introducing `cast`.
    """

    __dataclass_fields__: ClassVar[dict[str, Field[Any]]]


def _merge_section[SectionT: _DataclassSection](
    section_name: str, defaults: SectionT, values: dict[str, object], config_path: Path
) -> SectionT:
    """Apply the valid overrides of a section over its defaults, warning per bad key."""
    known_fields = {item.name for item in fields(defaults)}
    updates: dict[str, object] = {}
    for key, value in values.items():
        if key not in known_fields:
            logger.warning(
                "Unknown key '%s' in [%s] of %s; ignored", key, section_name, config_path
            )
            continue
        expected = type(getattr(defaults, key))
        if expected is type(None):
            expected = str  # `str | None` field (default None): text only accepted
        if not _matches_type(value, expected):
            logger.warning(
                "Value of '%s' in [%s] of %s: expected %s, got %s; default used",
                key,
                section_name,
                config_path,
                expected.__name__,
                type(value).__name__,
            )
            continue
        updates[key] = value
    return replace(defaults, **updates)


def _matches_type(value: object, expected: type) -> bool:
    """Check the type of an override against the default (`bool` does not count as `int`)."""
    if expected is int:
        return isinstance(value, int) and not isinstance(value, bool)
    return isinstance(value, expected)


_CHUNKING_RANGES: Final[dict[str, tuple[int, int]]] = {
    "max_chunk_size": (MIN_MAX_CHUNK_SIZE, MAX_MAX_CHUNK_SIZE),
    "overlap": (MIN_CHUNK_OVERLAP, MAX_CHUNK_OVERLAP),
}
"""Admitted ranges of `[chunking]` (loader = spec F4 = example, a single figure)."""


def _resolve_chunking(values: dict[str, object], config_path: Path) -> ChunkingConfig:
    """Merge `[chunking]` by type + range, with a pair guard (warning + default).

    Same pattern as `_resolve_extraction`: `_merge_section` cuts the type
    (`bool`/`float`/`str` ⇒ default with warning, siblings intact) and the range
    cuts zero/negative/huge values. On top, the pair demands
    EFFECTIVE `overlap < max_chunk_size`: if unmet BOTH
    defaults (1536/192) are restored, with no invented intermediate values — deterministic.
    The loader never raises for this section.
    """
    defaults = ChunkingConfig()
    merged = _merge_section("chunking", defaults, values, config_path)
    updates: dict[str, int] = {}
    for name, (low, high) in _CHUNKING_RANGES.items():
        value = getattr(merged, name)
        if not low <= value <= high:
            logger.warning(
                "Value of '%s' in [chunking] of %s: %s out of range [%s, %s]; default %s used",
                name,
                config_path,
                value,
                low,
                high,
                getattr(defaults, name),
            )
            updates[name] = getattr(defaults, name)
    effective = replace(merged, **updates) if updates else merged
    if effective.overlap >= effective.max_chunk_size:
        logger.warning(
            "Invalid [chunking] pair in %s: overlap=%s must be less than "
            "max_chunk_size=%s; both defaults restored (%s/%s)",
            config_path,
            effective.overlap,
            effective.max_chunk_size,
            defaults.max_chunk_size,
            defaults.overlap,
        )
        return defaults
    return effective


_EXTRACTION_RANGES: Final[dict[str, tuple[int, int]]] = {
    "max_file_bytes": (MIN_MAX_FILE_BYTES, MAX_MAX_FILE_BYTES),
    "max_total_chars": (MIN_MAX_TOTAL_CHARS, MAX_MAX_TOTAL_CHARS),
    "max_output_chars": (MIN_MAX_OUTPUT_CHARS, MAX_MAX_OUTPUT_CHARS),
}
"""Admitted ranges of `[extraction]` (loader = specs = example, a single figure)."""


def _resolve_extraction(values: dict[str, object], config_path: Path) -> ExtractionConfig:
    """Merge `[extraction]` and bounds each field to its range (warning + default if not).

    Reuses `_merge_section` for the type (only positive `int` with no `bool`; the
    rest —negative already cut by the range, zero/float/str cut by the
    type— ⇒ default with warning, siblings intact) and adds the range check.
    The loader never raises for this section.
    """
    defaults = ExtractionConfig()
    merged = _merge_section("extraction", defaults, values, config_path)
    updates: dict[str, int] = {}
    for name, (low, high) in _EXTRACTION_RANGES.items():
        value = getattr(merged, name)
        if not low <= value <= high:
            logger.warning(
                "Value of '%s' in [extraction] of %s: %s out of range [%s, %s]; default %s used",
                name,
                config_path,
                value,
                low,
                high,
                getattr(defaults, name),
            )
            updates[name] = getattr(defaults, name)
    return replace(merged, **updates) if updates else merged


def _resolve_embedding(values: dict[str, object], config_path: Path) -> EmbeddingConfig:
    """Merge `[embedding]` and validates provider/model/revision (spec, D15, ADR-020).

    With no model, invalid SHA or endpoint in the id: warning and `provider = "none"`.
    The loader never invents a model nor a SHA (C5.5) and still does not raise.

    `device`/`env_name_api_key`/`idle_unload_seconds`/`precision` are sanitized
    BEFORE the early exits, with warning + field default and WITHOUT degrading
    the provider: they are peripheral fields — an invalid `device` falls to
    `cpu` (RAG stays useful), an impossible `env_name_api_key` falls to the
    default name, keeping `api_key` (whose value is never logged; the NAME
    `env_name_api_key` is loggable), and an invalid `precision` falls to
    `fp32`.
    """
    embedding = _merge_section("embedding", EmbeddingConfig(), values, config_path)
    if not _is_valid_device(embedding.device):
        logger.warning(
            "invalid device %r in [embedding] of %s; default '%s' used "
            "(values: cpu, cuda, cuda:N, mps, auto)",
            embedding.device,
            config_path,
            DEFAULT_EMBEDDING_DEVICE,
        )
        embedding = replace(embedding, device=DEFAULT_EMBEDDING_DEVICE)
    if not _is_valid_env_name_api_key(embedding.env_name_api_key):
        logger.warning(
            "invalid env_name_api_key %r in [embedding] of %s; default '%s' used",
            embedding.env_name_api_key,
            config_path,
            DEFAULT_ENV_NAME_API_KEY,
        )
        embedding = replace(embedding, env_name_api_key=DEFAULT_ENV_NAME_API_KEY)
    if not MIN_IDLE_UNLOAD_SECONDS <= embedding.idle_unload_seconds <= MAX_IDLE_UNLOAD_SECONDS:
        # Type (`bool`/`float`/`str`) was already cut by `_merge_section`
        # (`_matches_type`: bool is not an int) with warning + default;
        # this range cut mirrors `_resolve_chunking`/`_resolve_extraction`.
        # Peripheral field like `device`: warn + default, never degrade
        # the provider, valid siblings intact — before the early exits below.
        logger.warning(
            "Value of 'idle_unload_seconds' in [embedding] of %s: %s out of range [%s, %s]; "
            "default %s used",
            config_path,
            embedding.idle_unload_seconds,
            MIN_IDLE_UNLOAD_SECONDS,
            MAX_IDLE_UNLOAD_SECONDS,
            DEFAULT_IDLE_UNLOAD_SECONDS,
        )
        embedding = replace(embedding, idle_unload_seconds=DEFAULT_IDLE_UNLOAD_SECONDS)
    if embedding.precision not in EMBEDDING_PRECISIONS:
        # Exact lowercase only (`fp32`/`fp16`). Wrong type (`bool`/`int`/…)
        # was already cut by `_merge_section` with warning + default; this
        # value cut mirrors `device`: warn + `fp32`, valid siblings intact,
        # provider never degraded — before the early exits below.
        logger.warning(
            "invalid precision %r in [embedding] of %s; default '%s' used (values: %s)",
            embedding.precision,
            config_path,
            DEFAULT_EMBEDDING_PRECISION,
            ", ".join(EMBEDDING_PRECISIONS),
        )
        embedding = replace(embedding, precision=DEFAULT_EMBEDDING_PRECISION)
    if not embedding.model:
        logger.warning(
            "empty model in [embedding] of %s; no default model, provider 'none'",
            config_path,
        )
        return replace(embedding, provider="none")
    if embedding.provider not in EMBEDDING_PROVIDERS:
        logger.warning(
            "invalid provider '%s' in [embedding] of %s; default '%s' used (values: %s)",
            embedding.provider,
            config_path,
            DEFAULT_EMBEDDING_PROVIDER,
            ", ".join(EMBEDDING_PROVIDERS),
        )
        return replace(embedding, provider=DEFAULT_EMBEDDING_PROVIDER)
    if embedding.provider == "litellm" and (
        "://" in embedding.model or "http" in embedding.model or "@" in embedding.model
    ):
        # A `model` with an endpoint component would make LiteLLM embed the
        # user's text toward THAT URL — exfiltration by config; the value is
        # discarded and degraded, replaced by no other model.
        logger.warning(
            "model with an endpoint component (://, http or @) in [embedding] of %s with "
            "provider='litellm'; provider 'none', model discarded",
            config_path,
        )
        return replace(embedding, model="", provider="none")
    # Minor corrector: these fields only apply to `litellm` — elsewhere they are
    # ignored with warning, without losing the local/none embedder to a dead base.
    if (
        embedding.provider == "litellm"
        and embedding.api_base is not None
        and not _is_valid_api_base(embedding.api_base)
    ):
        # F1.1: malformed base ⇒ warning and `none` degradation; an op with
        # that base is never built (loader policy: never raise).
        logger.warning(
            "invalid api_base in [embedding] of %s; provider 'none' (base discarded)",
            config_path,
        )
        return replace(embedding, provider="none")
    if (
        embedding.provider == "litellm"
        and embedding.api_version is not None
        and not _is_valid_api_version(embedding.api_version)
    ):
        logger.warning(
            "invalid api_version in [embedding] of %s; provider 'none' (version discarded)",
            config_path,
        )
        return replace(embedding, provider="none")
    if embedding.provider != "litellm":
        if embedding.api_base is not None and not _is_valid_api_base(embedding.api_base):
            logger.warning(
                "invalid api_base in [embedding] of %s ignored (provider != 'litellm')",
                config_path,
            )
        if embedding.api_version is not None and not _is_valid_api_version(embedding.api_version):
            logger.warning(
                "invalid api_version in [embedding] of %s ignored (provider != 'litellm')",
                config_path,
            )
    if embedding.provider != "litellm" and not is_sha40(embedding.revision):
        # Empty `revision` or branch/tag ⇒ the read path would never resolve a
        # mutable repo (ADR-020 §4.5). The declared value is kept, no invented SHA.
        logger.warning(
            "non-SHA revision in [embedding] of %s; provider 'none' (no default SHA)",
            config_path,
        )
        return replace(embedding, provider="none")
    return embedding
