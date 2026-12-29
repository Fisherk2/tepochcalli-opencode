"""`add_source` handler: convert, write and reindex in one call (T5, Facade).

The ENTRY path of new material (tasks/plan.md §6 T5, UH.md criterion 7):
the user gives an http(s)/`file:` `uri`, the server converts it to
Markdown with markitdown in a **terminable worker** (F2.3 beta.17: same
library in a killable subprocess, not an MCP client), leaves it cited in
`00-resources/<subdir|_inbox>/` with
traceability frontmatter (spec-markitdown §Contract) and reindexes with the
SAME Δ cycle of T3 — a single tool call, Facade pattern (plan §8).

**Documented deviation from plan §5 (decision, not accident):** the plan diagram
draws `TOOLS --> CONV` (the handler importing `convert.py`), but
the TEXTUAL rule of the same §5 (“domain modules do not import
`markitdown`”) and the architecture test already standing forbid it
transitively: `convert.py` imports `markitdown`, a forbidden root for
`tepochcalli_mcp.tools.*`. THE GATE IS FOLLOWED: the handler receives the
`convert` seam (factory/function) injected from `server.py` —the
composition root, the only exempt one— exactly like `SearchBackend`
(T2) and the refresh seam (T3). The deviation also lives in the `server.py`
wiring.

Contract and precedence, in order:

1. **Validation edge** — scheme (`http(s):`/`file:`; D16: `file:` outside
   the vault ⇒ `VALIDATION_ERROR`, decided BEFORE the converter sees
   the path) and `subdir` (`paths.validate_subdir`, anti-traversal);
2. **declared root** — `add_source` ALWAYS writes to `00-resources/`
   (D9.1): if that root is not in `INDEXER_DIR` ⇒ `VALIDATION_ERROR` with
   `details.{requested,allowed,hint}` BEFORE converting or writing. The
   comparison normalizes both sides (`./00-resources/` ≡ `00-resources`);
   `details.allowed` shows the declared set as-is. The MCP adds no roots to the
   index (the user owns the set);
3. **`E_NO_EMBEDDER` cut** — with no embedder there is no indexing, and writing without
   indexing leaves an orphan in the vault: it cuts BEFORE converting and before
   writing (spec-mcp-server §Codes also lists this tool);
4. **conversion** — the injected seam; any fetch/convert failure
   ⇒ `SOURCE_UNREACHABLE` with the literal guide of spec-markitdown (the
   traceback goes to the stderr log, never to the client);
5. **atomic write** — slug + `.md` with numeric suffix on collision
   (`paths`), temporary in the SAME destination directory + `os.replace`
   (`writer.write_atomic`, the SAME function as the converter — D63/D66), with
   `ensure_within` as the last defense before writing. W-01: declared roots are
   RE-validated with `paths.validate_roots` before the
   `write_atomic` — a misspelled root explodes in the tail refresh with
   the file already orphaned; the edge answers `VALIDATION_ERROR` with
   `details.vault_dirs` + `suggestions` — zero files in the vault;
6. **reindexing** — the SAME refresh seam of T3, with EXACTLY the
   configured roots; report with `locked` ⇒ `ENGINE_LOCKED` (the frozen
   shape of §5 has no `locked` field in its `indexed` sub-object, so
   the lock travels AS AN ERROR with `details.written_to`: the file did
   remain, the Δ cycle is retryable). Cost note (W4/P-03, no
   D65 contract change): EACH call pays ONE full Δ cycle — there is no
   no-refresh flag nor debounce —; the memoized Δ avoids re-parsing what is already
   indexed, but the walk runs fully per call, so an agent that
   adds N sources in a row pays N walks (and N refresh rows in the log).

`@errors.internal_guard` (G1) wraps the complete handler — startup of
`vault_root` included—: any unmapped failure ⇒ canonical `INTERNAL`.
"""

from __future__ import annotations

import asyncio
import logging
from collections.abc import Awaitable, Callable
from pathlib import Path, PurePosixPath

from tepochcalli_flow.citation import RESOURCES_DIR

from tepochcalli_mcp import embedder, errors, paths, writer
from tepochcalli_mcp.tools._convert_tail import CONVERT_BOUND_SECONDS, conversion_tracker

logger = logging.getLogger(__name__)

INDEXED_FIELDS: tuple[str, ...] = ("scanned", "indexed", "skipped", "elapsed_ms")
"""The 4 fields of the `indexed` sub-object of §5 — WITHOUT `locked` (frozen contract)."""


def _normalized_root(entry: str) -> str:
    """Return the comparable root: `PurePosixPath` resolves `./` and trailing slashes.

    `..` is NOT normalized here: the edge (`paths.validate_roots`) rejects it
    before indexing; this helper only equates equivalent shapes of the same
    root (`./00-resources/` ≡ `00-resources`).
    """
    return PurePosixPath(entry.strip().replace("\\", "/")).as_posix()


@errors.internal_guard
async def add_source(
    uri: str,
    subdir: str | None = None,
    *,
    vault_root: Callable[[], Path],
    convert: Callable[[str], Awaitable[str]],
    refresh: Callable[[], dict[str, object]],
    embedder_available: Callable[[], bool],
    allowed_roots: Callable[[], tuple[str, ...]],
) -> dict[str, object]:
    """`{ok, written_to, indexed:{scanned, indexed, skipped, elapsed_ms}}` — §5 shape.

    `convert` is the markitdown seam injected by the composition root
    (see module: plan §5 draws `TOOLS → CONV`, the architecture gate
    imposes the seam); `refresh` is the SAME seam of T3 — the handler does not
    import `tepochcalli_flow.app` (architecture test). `allowed_roots` are the
    roots declared by the user (`INDEXER_DIR`), compared
    NORMALIZED (`./00-resources/` ≡ `00-resources`): `add_source` writes
    ALWAYS to `00-resources/`, so if that root is not declared it is
    rejected BEFORE writing anything — the MCP adds no roots to the index.
    """
    root = vault_root().resolve()
    try:
        paths.validate_source_uri(uri, root)
        subdir_rel = paths.validate_subdir(subdir)
    except ValueError as exc:
        return errors.validation_error(str(exc))
    allowed = allowed_roots()
    if _normalized_root(RESOURCES_DIR) not in {_normalized_root(root) for root in allowed}:
        return errors.validation_error(
            f"add_source writes to {RESOURCES_DIR}/, but that root is not declared "
            f"in INDEXER_DIR; the MCP does not add roots to the index: {list(allowed)}",
            {
                "requested": RESOURCES_DIR,
                "allowed": list(allowed),
                "hint": (
                    f"Declare {RESOURCES_DIR} in INDEXER_DIR (opencode.json) to use "
                    "add_source; the user defines the root set."
                ),
            },
        )
    if not embedder_available():
        # VALIDATION_ERROR precedes: the edge already validated, and with no indexing
        # converting/writing would only fabricate orphans. Just like its siblings.
        return errors.no_embedder()
    with conversion_tracker():
        try:
            content = await asyncio.wait_for(convert(uri), timeout=CONVERT_BOUND_SECONDS)
        except paths.VaultPathError as exc:
            # W-02: a redirect into the internal network rises as the guard's
            # `VaultPathError` per hop — a misdirected input the agent can correct
            # (VALIDATION_ERROR), not unreachable; `exc.details` comes from the guard.
            return errors.validation_error(str(exc), exc.details)
        except TimeoutError:
            # F2.3: the worker was terminated before this return (see tail).
            logger.error(
                "add_source: conversion finished cause=timeout_execution origin=%s bound_s=%s",
                paths.redact_uri(uri)[:300],
                CONVERT_BOUND_SECONDS,
            )
            return errors.source_unreachable(
                paths.redact_uri(uri), "timeout_execution", guide=errors.GUIDE_CONVERT_TIMEOUT
            )
        except asyncio.CancelledError:
            logger.error(
                "add_source: conversion cancelled cause=cancelled origin=%s bound_s=%s",
                paths.redact_uri(uri)[:300],
                CONVERT_BOUND_SECONDS,
            )
            raise
        except Exception as exc:  # fetch/convert: any reason ⇒ SOURCE_UNREACHABLE
            # Phase 2 review (axis 4): log and payload REDACT the URI (userinfo/secret
            # query); the original stays only within this call (fetch already ran).
            redacted = paths.redact_uri(uri)
            logger.exception("add_source: fetch/convert failed for %s", redacted)
            # Extraction limit: honest with kind/value, never “unreachable”.
            limit_payload = errors.extraction_limit_from(exc)
            if limit_payload is not None:
                return limit_payload
            kind = getattr(exc, "kind", None)
            cause = kind if isinstance(kind, str) and kind else type(exc).__name__
            return errors.source_unreachable(redacted, cause)
    dest_dir = root / paths.resources_destination(subdir_rel)
    name = paths.available_name(
        paths.slugify_uri(uri), lambda candidate: (dest_dir / candidate).exists()
    )
    try:
        final = paths.ensure_within(root / RESOURCES_DIR, dest_dir / name)
    except paths.VaultPathError as exc:
        return errors.validation_error(str(exc), exc.details)
    except ValueError as exc:
        return errors.validation_error(str(exc))
    # Boundary accepted FIRST: a symlinked `subdir` cannot make mkdir create
    # directories outside the vault.
    final.parent.mkdir(parents=True, exist_ok=True)
    try:
        # W-01: a declared but MISSPELLED root explodes in the tail refresh
        # (`normalize_roots` ⇒ FileNotFoundError ⇒ INTERNAL) with the file
        # already written — orphaned. The edge judges it just like `index_refresh`
        # (VALIDATION_ERROR with `details.vault_dirs` + `suggestions`) before
        # the write: `00-resources/_inbox` already exists (the mkdir created it), so
        # a bad root is the ONLY thing that can trigger here.
        paths.validate_roots(allowed, root)
    except paths.VaultPathError as exc:
        return errors.validation_error(str(exc), exc.details)
    try:
        writer.write_atomic(final, content)
    except paths.VaultPathError as exc:
        return errors.validation_error(str(exc), exc.details)
    written_to = final.relative_to(root).as_posix()
    try:
        report = await asyncio.to_thread(refresh)
    except embedder.EmbedderAuthError as exc:
        # T6: flow missing key (litellm without env_name_api_key) translated by the
        # composition root — `E_API_AUTH` (spec §Codes lists add_source) and not
        # INTERNAL. The file was ALREADY written: after restoring the key, `index_refresh`
        # suffices — the fix text says so.
        return errors.api_auth(str(exc))
    except embedder.EmbedderInsufficientVramError as exc:
        # beta.26 T04: shares the `_refresh_once` seam — the VRAM preflight
        # refused the local model. The file was ALREADY written; after freeing
        # memory (or choosing CPU/a smaller model), `index_refresh()` suffices.
        return errors.insufficient_vram(exc.cause, exc.free_mib, exc.required_mib)
    except embedder.EmbedderMismatchError as exc:
        # beta.23: shares the `_refresh_once` seam with `index_refresh` — the
        # rebuild on mismatch could not complete. The file was ALREADY
        # written; after materializing the model, `index_refresh()` suffices.
        return errors.model_mismatch(exc.index_models, exc.expected_model)
    except embedder.EmbedderModelError as exc:
        # Non-materializable model translated by the seam — typed, never
        # INTERNAL (a device failure is `E_INSUFFICIENT_VRAM` above since
        # 2026-12-29). Likewise: the file remained and is indexed with the
        # post-fix `index_refresh()`.
        return errors.model_invalid(cause=exc.cause)
    if report.get("locked"):
        return errors.engine_locked(details={"written_to": written_to})
    indexed = {field: report[field] for field in INDEXED_FIELDS}
    return {"ok": True, "written_to": written_to, "indexed": indexed}
