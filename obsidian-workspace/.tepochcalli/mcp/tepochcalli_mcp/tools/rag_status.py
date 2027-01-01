"""`rag_status` handler: cheap diagnosis of the 4 blocks (T4, plan §6).

The tool D7.3/ADR-007 make mandatory before any `E_*`: the agent calls it
WITHOUT penalizing the conversation (§Budget: <250 tokens by
construction, ADR-030) and reports the exact `fix_hint` — never the raw error.

The handler depends on seams/DTO (T2 architecture test): it does NOT import
`tepochcalli_flow.app`, `lancedb` nor `cocoindex`. The composition root delivers
`Config` (lazily under the guard), the derived read-only `IndexMeta` and the
toml validity. **Contract decisions, documented here and in the
tool description (what the agent reads):**

* **`mode`** — single source `embedder.mode(config)`: `litellm` ⇒ `api`,
  `local` ⇒ `local`, `none` ⇒ `none` (reachable via loader since T6/D15 —
  the value of the contract's 3rd provider).
* **`provider`** — `null` in `local` and `none` (LITERAL examples of the spec
  §rag_status); in `api` = `config.embedding.provider`, today only `litellm`
  (the only thing D11 config can name; if it names the upstream in the
  future, this field will follow — T8 fixes the shape, additive only).
* **`trust_remote_code`** (C6 W1) — attestation of the informed consent
  recorded in the config; `false` by default. It does not authorize executing remote
  code nor downloading in non-interactive mode: it only reports it.
* **`dims`** — `null`: with no default model (ADR-020/C5.5) the tool does not know
  the dims of any embedder without loading it or asking the network. The field
  shape is preserved; a future dims source will enrich it without changing it.
* **`model_matches_config`** — `models ⊆ {config.model}`: EMPTY index ⇒
  `true` (literal spec example: `rows: 0` with `matches: true`; with no
  rows there is no evidence of mismatch), with rows ⇒ all of the expected model
  (equivalent to the AC's `==` in the only non-empty case).
* **`config.valid`** — `true` if the toml is ABSENT (optional: defaults
  are canonical) or parsed clean **and** there are no BLOCKING problems in
  `problems` (an accepted-path warning —`MODEL_DIR` outside `.tepochcalli/`—
  is published anyway but does not invalidate, spec §2026-12-07 amendment); `false` if
  it exists and could not be read/parsed or if there are environment problems. **It is not an
  existence check** — the loader does not raise for TOML, the field measures PARSING +
  config coherence, and `load_config` gives no signal: the composition root checks it
  (`_config_valid` + `_config_problems_seam`). Exception:
  `MODEL_DIR` escaping the vault ⇒ `ModelDirError` (B′, ADR-023 §4.3), which the
  shared guard translates to `VALIDATION_ERROR`.
* **`config.model_dir`** — resolved canonical model destination (ADR-023 §4.3)
  in short relative form (owner decision): `.tepochcalli/models` by
  default; absolute only if it hangs outside the runtime.
* **`config.problems`** — short messages of `diagnostics.config_problems`
  (contract root, `MODEL_DIR`, each root of `INDEXER_DIR`,
  `TEPOCHCALLI_TOP_K`), cap 3.
  It makes visible on the FIRST call what before only blew up when indexing.
* **`config.unknown_env`** — names that look like ours and are not
  (`INDEXER_DRI`, `TEPOCHALLI_ROOT`…): a mistyped key is not silently ignored
  Cap 3. Neither degrades `health` (a bad `INDEXER_DIR`
  does not break `search`: the existing index keeps serving, D39).
* **`config.extraction`** (additive, beta.22; ADR-030) — EFFECTIVE limits of
  `[extraction]` post-loader-sanitization (`Config.extraction`,
  `max_file_bytes`/`max_total_chars`/`max_output_chars`, the TOML names),
  always present as the LAST key of `config` (engine defaults if the
  section is missing). Loader warnings on an invalid value are NOT
  surfaced in `problems` (current limitation: they live only in the log).
  No `[chunking]` on the wire (not requested).
* **`health`** — precedence `E_NO_EMBEDDER` > `E_MODEL_MISMATCH` >
  recorded last-refresh cause > `ok` (2026-12-29).
  `reason` only admits `E_*` (spec §Codes): an empty index with a healthy embedder
  is `ok` (no `E_*` applies) and `config.valid=false` does NOT degrade
  health — it is informative (no `E_*` covers a broken toml; T6 does not change this).
* **`health.cause`** (additive, 2026-12-29) — the recorded last-refresh cause
  (`device_unavailable` | `out_of_memory`, closed vocabulary, parent-side
  state cleared at the start of every refresh attempt and degraded only when
  the cause classifies; observed from the refresh child, never a live `torch`
  probe on this path), present ONLY when it is what
  degrades `health` (`degraded` + `E_INSUFFICIENT_VRAM`; the short
  `fix_hint` names the CPU device remedy, ADR-030 budget), absent otherwise. An
  empty index that never failed a refresh stays `ok` with
  `model_matches_config: true`; the row count alone never degrades.
* **`last_refresh`** — `max(indexed_at)` DERIVED in the composition root with its
  own projection (no new state); `null` if the index is empty. Semantics
  declared in the tool description: “last effective indexing”.
* **`last_refresh_roots`** (T8/D42) — roots of the last indexing **of the
  session**, in memory: `[]` if there was no refresh yet. NOT persisted (roots
  live only in the invocation, ADR-010 §4.1); the composition root notes them
  when closing an unblocked refresh and delivers them by seam.
* **`available_roots`** (T8/D67) — first-level vault directories that
  are indexable (`paths.vault_dirs`: dot ones out). The agent asks
  what exists instead of guessing which folder to index. **It is not the
  configured set**: it is the vault inventory. With three roots the payload
  stays under the 250-token ceiling (the budget test pins it; ADR-030).
* **`configured_roots`** (additive, beta.15) — roots declared in
  `INDEXER_DIR` exactly as `Config.indexer_roots` parses them (those
  `index_refresh` really indexes). Published at the end of the `index` block;
  a pathological list of roots could strain the 250-token ceiling — the
  budget is pinned with the tests' canonical lists (ADR-030).
* **`api_base_host`** (additive, F4.3 beta.17) — only the host of the
  configured `embedder.api_base` (`embedder.api_base_host`); omitted with no base
  or no parseable host. Never scheme/port/path/query (minimal surface).
* **`last_probe`** (additive, F4.3) — summary of the last persisted manual probe
  in config (`last_probe_dims`/`last_probe_latency_ms` on success,
  `last_probe_cause` on failure); omitted if never probed or the wizard does not yet
  persist it (closing slice: today no path writes it).
* **`index.conversion_in_progress`** (additive, F4.3) — present at `true` ONLY
  while a blocking conversion runs in this process (counter of the
  `_convert_tail` tail, via seam); absent at any other time.
"""

from __future__ import annotations

from collections.abc import Awaitable, Callable
from pathlib import Path
from typing import Literal, TypedDict

from tepochcalli_flow import citation
from tepochcalli_flow.config import CONFIG_RELPATH, VRAM_CAUSES, Config

from tepochcalli_mcp import embedder, errors
from tepochcalli_mcp.diagnostics import Problem, display_model_dir


class IndexMeta(TypedDict):
    """Read-only DTO of the index the composition root builds (T4).

    `models` lives INSIDE the DTO (it is not JSON: it becomes
    `model_matches_config` bool before the payload). `rows`/`models` come from the
    SAME cached read that feeds `search` (`backend._VaultSearchBackend.
    _index_state`) — they are not reimplemented; `last_refresh` has its own
    projection, outside the search path.
    """

    rows: int
    """Rows of the `chunks` table (projection, not `stats.total`)."""

    models: set[str]
    """Set of `model` of the rows — ∅ if the index does not exist."""

    last_refresh: str | None
    """Derived `max(indexed_at)` ISO-8601 UTC; `null` if there are no rows.

    It is read with its own projection (`backend._VaultSearchBackend._last_refresh`),
    NOT from `search`'s cached state: the search path does not require
    `indexed_at` (a legacy table without the column keeps serving `search`).
    """

    db_size_bytes: int
    """Recursive size of ALL of `.tepochcalli/db/` (spec §rag_status: `db/`)."""


def _provider_of(mode: embedder.EmbedderMode, config: Config) -> str | None:
    """`null` in local/none (literal spec examples); in api, the config key."""
    return config.embedding.provider if mode == "api" else None


def _last_probe_of(config: Config) -> dict[str, object] | None:
    """Summary of the last persisted probe, or `None` if never probed (F4.3).

    Success ⇒ `{dims, latency_ms}` (only those present); failure ⇒ `{cause}`.
    The fields live in `[embedding]` (`last_probe_*`, S7 additives): today
    no path writes them yet — the wizard fills them in the closing slice — so
    in practice the field is omitted until then.
    """
    probe: dict[str, object] = {}
    if config.embedding.last_probe_dims:
        probe["dims"] = config.embedding.last_probe_dims
    if config.embedding.last_probe_latency_ms:
        probe["latency_ms"] = config.embedding.last_probe_latency_ms
    if config.embedding.last_probe_cause:
        probe["cause"] = config.embedding.last_probe_cause
    return probe or None


@errors.internal_guard
async def rag_status(
    *,
    config_factory: Callable[[], Config],
    vault_root: Callable[[], Path],
    index_meta: Callable[[], Awaitable[IndexMeta]],
    config_valid: Callable[[], bool],
    last_refresh_roots: Callable[[], tuple[str, ...]],
    available_roots: Callable[[], tuple[str, ...]],
    configured_roots: Callable[[], tuple[str, ...]],
    problems: Callable[[], tuple[Problem, ...]],
    unknown_env: Callable[[], tuple[str, ...]],
    conversion_in_progress: Callable[[], bool] | None = None,
    last_refresh_cause: Callable[[], str | None] | None = None,
) -> dict[str, object]:
    """`{embedder, index, config, health}` — the 4 frozen blocks of §rag_status.

    The seams are invoked INSIDE the handler, under `@errors.internal_guard`
    (G1): any startup/read failure ⇒ canonical `INTERNAL`, never
    free text to the client. Single exception: `ModelDirError` from the config seam
    (`MODEL_DIR` escaping, B′) ⇒ `VALIDATION_ERROR`, which the shared guard
    translates before the generic `except Exception`. See contract decisions in the
    module docstring; those of `mode`/`last_refresh`/`config.valid` are
    repeated in the tool description because the agent interprets them.
    """
    config = config_factory()  # `ModelDirError` (B′) is translated by the G1 guard
    mode = embedder.mode(config)
    model = None if mode == "none" else citation.model_id(config)
    meta = await index_meta()
    config_problems = problems()
    config_unknown = unknown_env()
    matches = meta["models"].issubset({citation.model_id(config)})
    # Recorded last-refresh cause (2026-12-29): parent-side state observed
    # from the refresh child — never a live torch probe here. An unknown
    # token (defensive: the seam is ours, but the vocabulary is closed)
    # degrades nothing instead of inventing a cause.
    recorded = last_refresh_cause() if last_refresh_cause is not None else None
    if recorded not in VRAM_CAUSES:
        recorded = None
    # Precedence (spec §Amendment 2026-12-29): E_NO_EMBEDDER > E_MODEL_MISMATCH
    # > recorded cause (degraded + E_INSUFFICIENT_VRAM) > ok. `health.cause`
    # is present only in the branch it degrades; the row count alone never
    # degrades (an empty-but-never-failed index is `ok` above).
    cause: str | None = None
    if mode == "none":
        state: Literal["ok", "degraded"] = "degraded"
        reason: str | None = "E_NO_EMBEDDER"
        fix_hint: str | None = errors.FIX_NO_EMBEDDER
    elif not matches:
        state = "degraded"
        reason = "E_MODEL_MISMATCH"
        fix_hint = errors.FIX_MODEL_MISMATCH
    elif recorded is not None:
        state = "degraded"
        reason = "E_INSUFFICIENT_VRAM"
        # Short form (ADR-030): the verbatim hint breaks <250 on the
        # diagnostic-max payload; this still names the CPU remedy.
        fix_hint = errors.FIX_INSUFFICIENT_VRAM_SHORT
        cause = recorded
    else:
        state = "ok"
        reason = None
        fix_hint = None
    health: dict[str, object] = {"state": state, "reason": reason, "fix_hint": fix_hint}
    if cause is not None:
        health["cause"] = cause
    embedder_block: dict[str, object] = {
        "mode": mode,
        "model": model,
        # `dims` null: with no default model (ADR-020/C5.5) there are no dims without
        # loading the embedder; the shape is kept for a future source.
        "dims": None,
        "provider": _provider_of(mode, config),
        "trust_remote_code": config.embedding.trust_remote_code,
    }
    # F4.3 additives, omitted if absent (the historical shape does not change without them).
    if (host := embedder.api_base_host(config)) is not None:
        embedder_block["api_base_host"] = host
    if (probe := _last_probe_of(config)) is not None:
        embedder_block["last_probe"] = probe
    index_block: dict[str, object] = {
        "rows": meta["rows"],
        "model_matches_config": matches,
        "last_refresh": meta["last_refresh"],
        "db_size_bytes": meta["db_size_bytes"],
        "last_refresh_roots": list(last_refresh_roots()),
        "available_roots": list(available_roots()),
        "configured_roots": list(configured_roots()),
    }
    if conversion_in_progress is not None and conversion_in_progress():
        index_block["conversion_in_progress"] = True
    return {
        "embedder": embedder_block,
        "index": index_block,
        # `CONFIG_RELPATH.as_posix()`: relative BY CONSTRUCTION and always with
        # `/` — never leaks the home nor changes shape with the OS (literal spec).
        # `model_dir` is the resolved CANONICAL destination (ADR-023 §4.3) in
        # short relative form (owner decision): `.tepochcalli/models` by
        # default; absolute only if it hangs outside the runtime.
        "config": {
            "path": CONFIG_RELPATH.as_posix(),
            "model_dir": display_model_dir(config.models_dir, vault_root()),
            # `valid` = parsed toml with no BLOCKING problems. Severity is
            # declared by the origin (`Problem.blocking`), not by the text: an accepted-path
            # warning (`MODEL_DIR` outside `.tepochcalli/`) stays in
            # `problems` with `valid: true` (spec §2026-12-07 amendment).
            "valid": config_valid() and not any(p.blocking for p in config_problems),
            "problems": [p.message for p in config_problems],
            "unknown_env": list(config_unknown),
            # EFFECTIVE limits post-sanitization (`Config.extraction` already comes
            # bounded by the loader; the TOML is never re-parsed here). Last
            # key of `config`, always present (ADR-030).
            "extraction": {
                "max_file_bytes": config.extraction.max_file_bytes,
                "max_total_chars": config.extraction.max_total_chars,
                "max_output_chars": config.extraction.max_output_chars,
            },
        },
        "health": health,
    }
