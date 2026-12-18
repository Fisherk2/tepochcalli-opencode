"""Source layer: filtered walk of N vault roots with typed skips (T2).

Serves specs/spec-rag-engine.md §Sources (ADR-010):

* **N roots per call**, vault-relative (`walk_sources(vault_root,
  roots)`); `00-resources/` is the default value. `roots.normalize_roots`
  validates and deduplicates before touching the disk; a root can be a **loose
  file** (emitted as a single entry, never passed to `walk_dir`).
* Whitelist `.md/.markdown/.txt/.pdf` and dot-segment and `.git/`
  exclusions via cocoindex `PatternFilePathMatcher` — **F3**: include
  patterns alone do NOT exclude dot-directories (Rust's globset matches
  `*` to dot-leading segments), so `excluded_patterns` is
  mandatory and explicit. The connector **prunes** the excluded subtree
  (`is_dir_included` before enqueuing), so indexing the whole vault does not
  traverse `.tepochcalli/venv/` nor `.obsidian/` (ADR-010 §4.9).
* **F5**: `localfs.walk_dir` offers no size limit nor error hook — the
  connector silently swallows broken symlinks and only logs an error on
  a chmod-000 file. The rule “>100MB / broken symlink / unreadable →
  `skipped` with reason, without aborting the delta” is OURS: the per-file check
  lives here, in front of the `stat()` lock (the option the spec F5 itself
  sanctions: *custom matcher with `stat()` or check over `FileLike`*). We chose
  the check over the already-resolved path —and not a `FilePathMatcher`— because the
  matcher only sees paths the connector decides to deliver: a broken symlink does
  not even reach the matcher (verified empirically), so it could not
  be reported with a reason either.
* To be able to emit `broken_symlink` with a reason, this module combines the
  connector's real walk (which supplies the candidates per the globset) with a
  lightweight symlink sweep that only reads dirents, never contents.
* **T8 (finding #5 of CP-B):** `unvisited_skips` extends that sweep with the
  **unreadable directories** `localfs` discards with `except
  PermissionError: continue` —new reason `SkipReason.UNREADABLE_DIR`— so
  that the refresh `scanned` metric does not underestimate them (spec-mcp-server
  §`index_refresh`).
* **Trust boundary = the VAULT (D16/D47):** the connector follows working
  symlinks (file and directory), so a synced or manipulated vault could contain
  `secret.md -> ~/.ssh/id_rsa`. `classify_file`
  rejects any symlink whose RESOLVED target (full chain) leaves the
  vault with reason `symlink_escape`; a link from one root to another is legitimate
  (both inside the vault) and is indexed normally (docs/SECURITY.md).
* **`source_path` is VAULT-relative (D41):** with N roots, the root-relative
  would collide (`materials/a.pdf` and `documents/a.pdf` ⇒ `a.pdf`).

T3 decision (replaces T7's): binary documents (`pdf/docx/pptx/xlsx/
xls`) are extracted with markitdown in `parsers.extract_text`; the walk delivers them
like any whitelist file and an extractor failure is reported as
`SkipReason.EXTRACTION_FAILED` (with `probe_extraction=True`) without aborting the
pass. `.md/.markdown/.txt` keep strict UTF-8 reading.

This layer IS infrastructure (unlike `citation`/`config`, domain with
a forbidden boundary for the engine): it imports `cocoindex` deliberately — matching
and the walk are the real connector's, not a reimplementation.
"""

from __future__ import annotations

import asyncio
import os
from collections.abc import Sequence
from dataclasses import dataclass
from enum import StrEnum
from functools import cache
from pathlib import Path
from typing import Final

from cocoindex.connectors import localfs
from cocoindex.resources.file import FilePathMatcher, PatternFilePathMatcher

from .citation import SOURCE_OFFSETS_DOC_KINDS, DocKind, doc_kind_for, normalize_source_path
from .config import DEFAULT_MAX_FILE_BYTES as DEFAULT_MAX_FILE_BYTES
from .config import ExtractionConfig
from .roots import IndexRoot, normalize_roots
from .walk_skips import unvisited_skips

# Threshold `>100MB → skipped` (§Sources F5), injectable in tests. The constant
# lives in `config` (default of the `[extraction]` engine) and is re-exported here
# for historical consumers (`source.DEFAULT_MAX_FILE_BYTES`).

WHITELIST_PATTERNS: Final[tuple[str, ...]] = (
    "**/*.md",
    "**/*.markdown",
    "**/*.txt",
    "**/*.pdf",
    "**/*.docx",
    "**/*.pptx",
    "**/*.xlsx",
    "**/*.xls",
)
"""Whitelist of the 8 supported extensions (§Sources, D43). A single place."""

EXCLUDED_PATTERNS: Final[tuple[str, ...]] = ("**/.*", "**/.git/**")
"""Mandatory exclusions: dot-segments and `.git/` (F3).

Without them the real globset includes hidden paths — verified with the connector.
"""


class SkipReason(StrEnum):
    """Typed per-file discard reason (§Sources: “skipped, does not fail the delta”, F5)."""

    OVERSIZED = "oversized"
    """File over `max_file_bytes` (100MB by default)."""

    BROKEN_SYMLINK = "broken_symlink"
    """Symlink whose target does not exist — the connector silently omits it (F5)."""

    UNREADABLE = "unreadable"
    """No read permission or other I/O error accessing the file (F5)."""

    SYMLINK_ESCAPE = "symlink_escape"
    """Symlink (file or directory) whose resolved target leaves the VAULT.

    Trust boundary (D16/D47): the connector follows working symlinks,
    so content from outside the vault must never reach the
    index nor `search` answers. A link from one root to another is
    legitimate: both live inside the vault.
    """

    UNREADABLE_DIR = "unreadable_dir"
    """Directory the connector silently swallows (`except PermissionError: continue`).

    T8/CP-B finding #5: `localfs.walk_dir` omits the directory WITHOUT delivering
    either its files or a reason, which underestimated `scanned`. It is counted as
    ONE pass entry —its inner files are unenumerable and are not
    invented— so that `{scanned, indexed, skipped}` does not lie (spec-mcp-server).
    """

    EXTRACTION_FAILED = "extraction_failed"
    """markitdown could not extract text (corrupt, encrypted, or no text layer).

    T3/D48: a binary document whose extractor fails does not abort the pass; it is
    emitted with this reason and `detail` distinguishes “corrupt/encrypted” from “no
    text layer (possible scan, manual OCR)”. A textless document is NEVER
    indexed as an empty row (OM-11).
    """


@dataclass(frozen=True)
class SourceEntry:
    """Indexable file of a vault root, ready for `extract_text`."""

    path: Path
    """Absolute path on disk."""

    source_path: str
    """Vault-relative POSIX citation via `citation.normalize_source_path` (D41)."""

    doc_kind: DocKind
    """Type derived from the extension via `citation.doc_kind_for` (§Chunking)."""

    size_bytes: int
    """Size observed in the pass `stat()` (audit and refresh metrics)."""


@dataclass(frozen=True)
class SkippedSource:
    """File discarded with an explicit reason: the pass NEVER aborts on a single file (F5)."""

    path: Path
    """Absolute path on disk (even if the file is not readable)."""

    source_path: str
    """Vault-relative POSIX citation to locate the discard (D41)."""

    reason: SkipReason
    """Typed reason — contract for the `scanned/indexed/skipped` metrics (spec-mcp-server)."""

    detail: str
    """Human explanation of the reason, for the refresh log (§Rollback / Monitoring)."""

    size_bytes: int | None = None
    """Observed size when the pass `stat()` knows it (`files[]` feedback)."""

    limit_kind: str | None = None
    """PDF quota that bound in an extraction probe; `None` if not applicable."""

    limit_chars: int | None = None
    """Effective value of the quota that bound; only together with `limit_kind`."""


type WalkItem = SourceEntry | SkippedSource
"""Element of a walk pass: indexable entry or discard with reason (§Sources)."""


def build_path_matcher() -> PatternFilePathMatcher:
    """Build the resource path matcher: whitelist + exclusions (§Sources, F3).

    Example (F3 contract verified with the real globset):

        matcher = build_path_matcher()
        matcher.is_file_included(Path(".hidden/ignore.md"))  # False
        matcher.is_file_included(Path("sub/folder/a.md"))    # True
    """
    return PatternFilePathMatcher(
        included_patterns=list(WHITELIST_PATTERNS),
        excluded_patterns=list(EXCLUDED_PATTERNS),
    )


def walk_sources(
    vault_root: Path,
    roots: Sequence[str | Path] | None = None,
    *,
    max_file_bytes: int = DEFAULT_MAX_FILE_BYTES,
    path_matcher: FilePathMatcher | None = None,
    probe_extraction: bool = True,
    extraction: ExtractionConfig | None = None,
) -> list[WalkItem]:
    """Walk the vault `roots` (recursive) and classifies each file (§Sources).

    Thin wrapper over `scan_items` —the SAME assembly (connector + classify +
    silent ones) the engine's per-file component consumes—, so that
    verifier and engine do not diverge on which files exist (P7, P26).

    `roots` is a sequence of **vault-relative** paths; `None` indexes
    `00-resources/` (ADR-010 §4.1). Each root is validated before touching the disk
    (inside the vault, with no `..`, existing) and a root can be a loose
    file. Returns ONE list with both faces of the pass —indexable entries and
    discards with `SkipReason`— sorted by `source_path` (deterministic pass).
    A problematic file never aborts the pass: it is emitted as `SkippedSource`.

    `probe_extraction` (default True, T3): tries extracting binary
    documents to report `EXTRACTION_FAILED` in the diagnostic walk. The
    engine leaves it at False — extraction lives INSIDE `index_file` and the
    per-file memo avoids re-parsing: a probe in the walk would duplicate the cost.

    `max_file_bytes` makes the spec's 100MB threshold injectable to be able to
    test “oversized” with tiny files (F5); `path_matcher` allows
    reproducing the F3 check with an inclusion-only matcher. A missing root
    raises `FileNotFoundError` and one escaping the vault `ValueError`:
    a broken vault must fail loudly.
    """
    items, _scanned = asyncio.run(
        scan_items(
            vault_root,
            roots,
            max_file_bytes=max_file_bytes,
            path_matcher=path_matcher,
            probe_extraction=probe_extraction,
            extraction=extraction,
        )
    )
    return sorted(items, key=lambda item: item.source_path)


async def scan_items(
    vault_root: Path,
    roots: Sequence[str | Path] | None = None,
    *,
    max_file_bytes: int = DEFAULT_MAX_FILE_BYTES,
    path_matcher: FilePathMatcher | None = None,
    probe_extraction: bool = False,
    extraction: ExtractionConfig | None = None,
) -> tuple[list[WalkItem], int]:
    """Core of the multi-root pass: candidates + classification + silent entries.

    Validates and deduplicates `roots` BEFORE walking (atomic fail-fast, D65) and
    returns `(items, scanned)`: indexable entries and discards with reason
    (including those the connector SILENTLY SWALLOWS — broken symlink, unreadable
    directory—), plus the visited total for the RefreshReport identity
    `scanned == indexed + skipped` (CP-B finding #5).
    A file-root is emitted as a single entry and is NEVER passed to `walk_dir`.

    `probe_extraction` off by default: the engine extracts inside
    `index_file` (memoized); the walk does not duplicate document parsing.
    """
    matcher = build_path_matcher() if path_matcher is None else path_matcher
    items: list[WalkItem] = []
    scanned = 0
    for root in normalize_roots(vault_root, roots):
        if root.is_file:
            items.append(
                classify_file(
                    vault_root,
                    root.path,
                    max_file_bytes=max_file_bytes,
                    probe_extraction=probe_extraction,
                    extraction=extraction,
                )
            )
            scanned += 1
            continue
        scanned += await _scan_directory(
            vault_root, root, items, max_file_bytes, matcher, probe_extraction, extraction
        )
    return items, scanned


async def _scan_directory(
    vault_root: Path,
    root: IndexRoot,
    items: list[WalkItem],
    max_file_bytes: int,
    matcher: FilePathMatcher,
    probe_extraction: bool,
    extraction: ExtractionConfig | None = None,
) -> int:
    """Walk ONE directory-root: candidates + classification + silent ones."""
    candidates = await _connector_candidates(root.path, matcher)
    resolved_parents: dict[Path, Path] = {}
    for candidate in candidates:
        parent = candidate.parent
        resolved = resolved_parents.get(parent)
        if resolved is None:
            # Parent resolve ONCE per unique directory (W4/P-01): files in the
            # same directory share it; each file's D47 check
            # falls to ONE `islink` on the common path.
            resolved = resolved_parents[parent] = parent.resolve()
        items.append(
            classify_file(
                vault_root,
                candidate,
                max_file_bytes=max_file_bytes,
                probe_extraction=probe_extraction,
                resolved_parent=resolved,
                extraction=extraction,
            )
        )
    silent = unvisited_skips(vault_root, root.path, path_matcher=matcher)
    items.extend(silent)
    return len(candidates) + len(silent)


@cache
def _resolve_vault(vault_root: Path) -> Path:
    """VAULT root resolved ONCE per path and process (W4/P-01).

    `Path.resolve()` walks ancestors with `lstat` — per file they were
    repeated ~descent syscalls over the SAME root in each `classify_file`.
    The vault does not move during a pass; direct test/verify calls
    use unique tmp roots, so the path key never crosses.
    """
    return vault_root.resolve()


def classify_file(
    vault_root: Path,
    file_path: Path,
    *,
    max_file_bytes: int,
    size_bytes: int | None = None,
    probe_extraction: bool = False,
    resolved_parent: Path | None = None,
    extraction: ExtractionConfig | None = None,
) -> WalkItem:
    """Apply the F5 rule to a file and returns its entry or its skip with reason.

    `source_path` is cited VAULT-relative (D41) and the symlink boundary is
    the vault (D47). Reason order: target outside the vault → unreadable →
    oversized → failed extraction (only with `probe_extraction=True`). Any
    `stat()`/read error translates into a `SkipReason` instead of propagating
    (§Sources: “recorded as `skipped`, they do not fail the delta”). `size_bytes`
    allows reusing an already-known size (e.g. `FileLike.size()` in T6)
    without re-doing `stat()`. `resolved_parent` (W4/P-01): the file's already-
    resolved parent — `_scan_directory` computes it ONCE per unique
    directory and the D47 check avoids re-resolving the file (see
    `_symlink_escape_target`); `None` falls back to the full resolve as always.

    `probe_extraction` (T3): for binaries, runs the extractor and turns a
    failure into `EXTRACTION_FAILED`. The engine leaves it at False — real
    extraction happens once, inside memoized `index_file`.
    """
    escaped = _symlink_escape_target(file_path, _resolve_vault(vault_root), resolved_parent)
    if escaped is not None:
        return SkippedSource(
            file_path,
            _escape_reference(file_path, vault_root),
            SkipReason.SYMLINK_ESCAPE,
            f"resolves outside the vault ({escaped}) — trust boundary: "
            "the vault does not ingest material from outside",
        )
    try:
        source_path = normalize_source_path(file_path.relative_to(vault_root))
        kind = doc_kind_for(file_path)
    except (OSError, ValueError) as exc:
        # walk→classify race: the file disappeared or mutated between the walk and here.
        return SkippedSource(
            file_path,
            str(file_path.name),
            SkipReason.UNREADABLE,
            f"changed during the pass: {exc}",
        )
    stat_result = _stat_or_skip(file_path, source_path)
    if isinstance(stat_result, SkippedSource):
        return stat_result
    observed_size = stat_result.st_size if size_bytes is None else size_bytes
    if not os.access(file_path, os.R_OK):
        return SkippedSource(
            file_path,
            source_path,
            SkipReason.UNREADABLE,
            "no read permission (chmod/ownership) — the pass continues without it (F5)",
            size_bytes=observed_size,
        )
    if observed_size > max_file_bytes:
        return SkippedSource(
            file_path,
            source_path,
            SkipReason.OVERSIZED,
            f"{observed_size} bytes exceed the {max_file_bytes} bytes threshold (F5)",
            size_bytes=observed_size,
        )
    if probe_extraction and kind not in SOURCE_OFFSETS_DOC_KINDS:
        from .parsers import ExtractionError, extract_text

        try:
            extract_text(file_path, extraction=extraction)
        except ExtractionError as exc:
            return SkippedSource(
                file_path,
                source_path,
                SkipReason.EXTRACTION_FAILED,
                exc.detail,
                size_bytes=observed_size,
                limit_kind=exc.limit_kind,
                limit_chars=exc.limit_chars,
            )
    return SourceEntry(file_path, source_path, kind, observed_size)


def _symlink_escape_target(
    file_path: Path,
    resolved_vault: Path,
    resolved_parent: Path | None = None,
) -> Path | None:
    """Return the resolved target if it escapes the VAULT, or `None` inside (D47 boundary).

    `resolved_parent` (W4/P-01): the already-resolved PARENT DIRECTORY — ONCE per
    unique directory (`_scan_directory` caches it), not per file. For a file
    that is NOT a symlink (one `lstat` per file, the common path), the
    target is exactly `resolved_parent/name`: the whole relevant symlink chain
    lives in the parent's, already resolved. If the parent does not arrive (direct
    test/verify calls) or the file IS a symlink, the FULL chain
    is resolved as before — D47 semantics intact for the case that needs it.

    shortcut: NO is_symlink early-return — the connector emits candidates ALREADY
    RESOLVED (links outside the vault arrive as regular external paths) and
    `vault_root` is pre-resolved (one resolve less per file).
    """
    if resolved_parent is not None and not os.path.islink(file_path):
        target = resolved_parent / file_path.name
    else:
        target = file_path.resolve()
    return None if target.is_relative_to(resolved_vault) else target


def _escape_reference(file_path: Path, vault_root: Path) -> str:
    """Locatable reference of an escaping symlink: the LINK citation if it fits, else the target.

    The connector emits already-resolved candidates (`FilePath.__fspath__` resolves
    symlinks), in which case no citation is possible and the absolute target is the
    only thing locating the discard; a link-path passed directly to
    `classify_file` does produce its vault-relative citation.
    """
    try:
        return normalize_source_path(file_path.relative_to(vault_root))
    except ValueError:
        return file_path.resolve().as_posix()


def _stat_or_skip(file_path: Path, source_path: str) -> os.stat_result | SkippedSource:
    """Defensive `stat()`: gone → `broken_symlink` or `unreadable`; I/O → `unreadable` (F5).

    Distinguishes the two causes of `FileNotFoundError`, which the log must NOT mix:
    a **symlink** whose target does not exist is `BROKEN_SYMLINK` (the connector
    silently swallows it, F5), while a **regular** file that disappeared
    between walk and classify —walk→classify race— is `UNREADABLE` with a
    detail saying the file went away. `UNREADABLE` covers “no read permission
    or other I/O error”, so no new reason is needed; the
    `scanned == indexed + skipped` count is identical in both cases.
    """
    try:
        return file_path.stat()
    except FileNotFoundError:
        if file_path.is_symlink():
            return SkippedSource(
                file_path,
                source_path,
                SkipReason.BROKEN_SYMLINK,
                "broken symlink: the target does not exist — the connector silently omits it (F5)",
            )
        return SkippedSource(
            file_path,
            source_path,
            SkipReason.UNREADABLE,
            "disappeared during the pass: it no longer exists when stat runs (the connector "
            "delivered it; walk→classify race, F5)",
        )
    except OSError as exc:
        return SkippedSource(
            file_path,
            source_path,
            SkipReason.UNREADABLE,
            f"stat() failed ({exc.strerror or exc}) — the pass continues without it (F5)",
        )


async def _connector_candidates(resources_dir: Path, matcher: FilePathMatcher) -> list[Path]:
    """Candidates of cocoindex's REAL walk: recursive `localfs.walk_dir` (§Sources)."""
    walker = localfs.walk_dir(resources_dir, recursive=True, path_matcher=matcher)
    return [Path(os.fspath(entry.file_path)) async for entry in walker]
