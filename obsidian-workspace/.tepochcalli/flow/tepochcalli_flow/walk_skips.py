"""Shadow sweep of the walk: entries that `localfs.walk_dir` swallows in silence.

Extracted from `source.py` (T3) to keep the file below the line
threshold without changing behavior. The connector swallows two cases —no
candidate and no `SkipReason`— and the refresh `scanned` metric would leave them
invisible (finding #5 of CP-B): the **broken symlink** (not even `is_file()` follows it)
and the **unreadable directory** (`except PermissionError: continue` in
`localfs/_source.py`). This lightweight sweep —dirents only, never contents— emits them
with their reason so that `app._indexable_items` counts them in
`scanned`/`skipped`.

The `SkippedSource`/`SkipReason` types and the default matcher live in
`source.py`; they are imported inside the functions to avoid creating a cycle
`source → walk_skips → source` at import time.
"""

from __future__ import annotations

import os
from pathlib import Path
from typing import TYPE_CHECKING

from cocoindex.resources.file import FilePathMatcher

from .citation import normalize_source_path

if TYPE_CHECKING:
    from .source import SkippedSource


def unvisited_skips(
    vault_root: Path,
    root: Path,
    *,
    path_matcher: FilePathMatcher | None = None,
) -> list[SkippedSource]:
    """Entries the connector walk NEVER delivers, recovered with a reason (T8).

    `root` is the root directory; `vault_root` anchors the citation (D41).
    `path_matcher` respects the same whitelist/exclusions as the real walk
    (default: `build_path_matcher()`): a symlink pointing outside the
    whitelist or a dot-directory is not this layer's business.

    W4/P-01: before they were TWO full traversals (broken symlinks apart, unreadable dirs
    apart); now it is ONE `os.walk` —internally `scandir`, with the
    `DirEntry` cached per dirent— whose `onerror` reports unreadable
    directories and whose descent finds broken symlinks. Dot-
    directories are pruned from the descent so as not to traverse `.obsidian/` or
    `.git/`. Dirents only, never contents.
    """
    from .source import SkippedSource, SkipReason, build_path_matcher

    matcher = build_path_matcher() if path_matcher is None else path_matcher
    skips: list[SkippedSource] = []

    def _onerror(exc: OSError) -> None:
        """Directories that `localfs.walk_dir` discards with `except PermissionError` (T8).

        Only `PermissionError` counts —the only error the connector swallows—
        so that an `ENOENT` race is not feigned as a discard.
        """
        if not isinstance(exc, PermissionError) or not exc.filename:
            return
        dirpath = Path(exc.filename)
        try:
            relative = dirpath.relative_to(root)
        except ValueError:
            return
        if not matcher.is_dir_included(relative):
            return
        skips.append(
            SkippedSource(
                dirpath,
                normalize_source_path(dirpath.relative_to(vault_root)),
                SkipReason.UNREADABLE_DIR,
                f"unreadable directory ({exc.strerror or exc}) — the connector silently "
                "omits it; its non-enumerable files are represented by this entry (T8)",
            )
        )

    for dirpath, dirnames, filenames in os.walk(root, onerror=_onerror):
        relative_dir = Path(dirpath).relative_to(root)
        dirnames[:] = [name for name in dirnames if matcher.is_dir_included(relative_dir / name)]
        for name in filenames:
            path = Path(dirpath) / name
            if not path.is_symlink() or path.exists():
                continue
            relative = relative_dir / name
            if not matcher.is_file_included(relative):
                continue
            skips.append(
                SkippedSource(
                    path,
                    normalize_source_path(path.relative_to(vault_root)),
                    SkipReason.BROKEN_SYMLINK,
                    "broken symlink: the target does not exist — the connector silently "
                    "omits it (F5)",
                )
            )
    return skips
