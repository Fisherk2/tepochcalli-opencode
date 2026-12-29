"""`index_refresh` handler: the Phase 1 Δ cycle as a tool (T3 + T8, plan §6).

Exposing the delta WITHOUT reinterpreting it: the report comes out `as-is` from
`RefreshReport` (identity `scanned == indexed + skipped` BY CONSTRUCTION in
`models.py`; monotonic `elapsed_ms`; `locked` ⇒ three zeros with no update) and the
handler does no arithmetic at all on the counts. The additive `roots` field
(ADR-010 §4.1) travels in the same DTO: the handler does not fabricate it.

The handler does NOT import `tepochcalli_flow.app` nor `.models` — both reach
`cocoindex`, forbidden in `tepochcalli_mcp.tools.*` (T2 architecture test).
The composition root (`server.py`, exempt) injects four seams:

* `vault_root`: vault root for the roots edge (`paths.validate_roots`).
* `refresh`: blocking cycle ALREADY serialized with `dataclasses.asdict`, which
  receives the **normalized** roots (vault-relative tuple) → the handler runs it
  with `asyncio.to_thread` (AC: does not saturate the event loop).
* `embedder_available`: seam of the `E_NO_EMBEDDER >
  INDEX_EMPTY` precedence — demonstrated with a FAKE in the unit test.
* `index_exists`: is the `chunks` table still there after the refresh? False ⇒
  `INDEX_EMPTY` (vault with nothing indexable: the tool says so instead of lying).

**Roots are the USER's property** (`Config.indexer_roots`, which comes from
`INDEXER_DIR` in `opencode.json`): the tool has no roots argument — the MCP
neither adds nor removes index roots. They are validated at the EDGE, BEFORE the seam
(T8/D44/D64/D65): `paths.validate_roots` is pure and checks existence, type,
`..` and vault escape; its `VaultPathError` maps to `VALIDATION_ERROR` with
`details.suggestions`. Leaving it to the engine would turn a mistyped folder into
`INTERNAL` via `walk_dir`'s `ValueError` (OM-15). The failure is atomic: one
bad root ⇒ none is indexed. `VALIDATION_ERROR` precedes `E_NO_EMBEDDER` —
configuration is judged before looking at the provider.

**Validation ALWAYS runs**, also when the set is the `00-resources` fallback
: the handler does not repeat the literal, it receives it from the `default_roots`
seam and passes it through the same edge.

The shared guard `@errors.internal_guard` (G1) wraps the complete handler:
any unexpected failure (refresh, seams) → canonical `INTERNAL`
with a traceback in the stderr log, never free text to the client (T4/T5 reuse
this same guard).
"""

from __future__ import annotations

import asyncio
from collections.abc import Callable
from pathlib import Path

from tepochcalli_mcp import embedder, errors, paths


@errors.internal_guard
async def index_refresh(
    *,
    vault_root: Callable[[], Path],
    default_roots: Callable[[], tuple[str, ...]],
    refresh: Callable[[tuple[str, ...]], dict[str, object]],
    embedder_available: Callable[[], bool],
    index_exists: Callable[[], bool],
) -> dict[str, object]:
    """Return `{scanned, indexed, skipped, elapsed_ms, locked, roots}`.

    Precedence: `VALIDATION_ERROR` (misspelled configured roots, before
    touching the engine) → `E_NO_EMBEDDER` (no embedder, not even a refresh) → refresh
    report (with lock ⇒ three zeros, without looking at the index) → `INDEX_EMPTY` if
    the table is still absent → otherwise, the report RETURNED AS-IS. An
    empty directory is not an error: it yields `scanned: 0` and the agent does not read it as
    failure. Roots ALWAYS come from `default_roots`
    (`Config.indexer_roots`, declared in `INDEXER_DIR`): the tool accepts no
    roots, the user owns the set.
    """
    try:
        roots = paths.validate_roots(default_roots(), vault_root())
    except paths.VaultPathError as exc:
        return errors.validation_error(str(exc), exc.details)
    if not embedder_available():
        return errors.no_embedder()  # precedes everything: no embedder, no Δ cycle
    try:
        report = await asyncio.to_thread(refresh, roots)  # blocking ⇒ OUTSIDE the event loop
    except embedder.EmbedderLatencyError as exc:
        # beta.19/beta.20: gate aborted (slowness or 429) — the flow aborted
        # before the walk (`last_refresh` intact).
        return errors.provider_latency(
            exc.latency_ms, exc.threshold_ms, exc.attempts_ms, cause=exc.cause
        )
    except embedder.EmbedderAuthError as exc:
        # T6: the composition root translated the flow's missing key (litellm
        # without env_name_api_key) — the E_API_AUTH dialect instead of INTERNAL.
        return errors.api_auth(str(exc), cause=exc.cause)
    except embedder.EmbedderInsufficientVramError as exc:
        # beta.26 T04: the VRAM preflight refused the local model on both
        # child paths (normal Δ or rebuild) — typed wire code with the numbers.
        return errors.insufficient_vram(exc.cause, exc.free_mib, exc.required_mib)
    except embedder.EmbedderMismatchError as exc:
        # beta.23: the index belongs to another model and the seam's rebuild could not
        # complete (snapshot/device/dims) — typed with both names.
        return errors.model_mismatch(exc.index_models, exc.expected_model)
    except embedder.EmbedderModelError as exc:
        # F1.5: provider 404/BadRequest (failed probe) — never latency.
        # Since 2026-12-29 a device failure is `E_INSUFFICIENT_VRAM` above,
        # never this code (non-embedding/corrupt snapshot only).
        return errors.model_invalid(cause=exc.cause)
    except embedder.EmbedderApiError as exc:
        # F1.5: provider timeout/network ⇒ INTERNAL with `details.cause`.
        return errors.internal(cause=exc.cause)
    if report.get("locked"):
        return report  # held lock: Phase 1 already guarantees the zeros and the no-update
    if not index_exists():
        return errors.index_empty()
    return report
