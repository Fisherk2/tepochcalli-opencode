"""Validation and dedup of vault roots (ADR-010 §4.4/§4.8, T2).

`walk_sources` and `build_flow` receive N **vault-relative** roots. This
module validates them BEFORE touching the disk —inside the vault, with no `..` that
escapes, no symlink that leaves and with existence checked— and deduplicates them:
overlapping roots (one inside another or repeated) produce a single pass, or
`scanned == indexed + skipped` would lie (D46).

It is infrastructure: it does not import the indexing engine, only the citation domain.
The “edge” existence/type validation (with `details.suggestions`) lives in
the MCP (T7); here the failure is noisy and typed.
"""

from __future__ import annotations

import os
from collections.abc import Sequence
from dataclasses import dataclass
from pathlib import Path
from typing import Final

from .citation import RESOURCES_DIR, normalize_source_path
from .config import DEFAULT_INDEXER_ROOTS

DEFAULT_ROOTS: Final[tuple[str, ...]] = DEFAULT_INDEXER_ROOTS
"""With no argument, the index declares `00-resources/` (ADR-010 §4.1).

It is the SAME product default as `Config.indexer_roots`
(`config.DEFAULT_INDEXER_ROOTS`): a single copy of the datum (settlement of the
quality scan)."""


@dataclass(frozen=True)
class IndexRoot:
    """A validated root ready to walk.

    `relative` is the normalized POSIX citation (`.` for the whole vault), `path`
    the path walked and `resolved` the real path used only for dedup.
    """

    relative: str
    path: Path
    resolved: Path

    @property
    def is_file(self) -> bool:
        """True ⇔ the root is a loose file (never passed to `walk_dir`)."""
        return self.resolved.is_file()


def normalize_roots(
    vault_root: Path, roots: Sequence[str | Path] | None = None
) -> tuple[IndexRoot, ...]:
    """Validate, normalizes and deduplicates the roots of a pass (D44/D46/D47).

    Raises `ValueError` if a root is absolute, escapes the vault via `..` or via
    symlink, and `FileNotFoundError` if it does not exist. All roots are validated
    BEFORE the caller touches the disk: a bad root indexes none
    (atomic fail-fast, D65). The `.` root represents the whole vault.
    """
    resolved_vault = vault_root.resolve()
    candidates: list[IndexRoot] = []
    for root in DEFAULT_ROOTS if roots is None else roots:
        relative = _normalized_relative(root)
        path = resolved_vault if relative == "." else vault_root / relative
        resolved = path.resolve()
        if not path.exists():
            raise FileNotFoundError(
                f"The indexable root {path} does not exist — a path inside "
                f"{vault_root} was required (by default {RESOURCES_DIR}/)"
            )
        if not resolved.is_relative_to(resolved_vault):
            raise ValueError(
                f"The root {os.fspath(root)!r} resolves outside the vault ({resolved}) — "
                "the index does not ingest material from outside"
            )
        candidates.append(IndexRoot(relative=relative, path=path, resolved=resolved))
    return _deduplicated(candidates)


def _normalized_relative(root: str | Path) -> str:
    """Normalize a root to vault-relative POSIX; `.` is the whole vault."""
    raw = os.fspath(root).replace("\\", "/")
    if raw.startswith("/"):
        raise ValueError(f"the root must be relative to the vault, not absolute: {raw!r}")
    if raw.rstrip("/") in ("", "."):
        return "."
    return normalize_source_path(raw)


def _deduplicated(candidates: list[IndexRoot]) -> tuple[IndexRoot, ...]:
    """Remove repeated roots and roots nested inside a wider one (D46)."""
    kept: list[IndexRoot] = []
    for candidate in candidates:
        if any(candidate.resolved == root.resolved for root in kept):
            continue
        if any(candidate.resolved.is_relative_to(root.resolved) for root in kept):
            continue
        kept = [root for root in kept if not root.resolved.is_relative_to(candidate.resolved)]
        kept.append(candidate)
    return tuple(kept)
