"""Typed skips of `source.py` outside the full walk (F5/T8) — characterization + F1.

Sources of truth:

* specs/spec-rag-engine.md §Sources — F5: `>100MB / broken symlink / unreadable →
skipped` with a reason, without aborting the delta. The reported reason must be
the REAL one: a regular file disappearing in the walk→classify race is not
a broken symlink (F1, defect fixed here).
* specs/spec-mcp-server.md §`index_refresh` — `scanned == indexed + skipped`:
the counter only sums what the connector really swallows (T8: broken symlink and
unreadable directory), never discards of paths the whitelist excludes.

These tests descend to the direct classification functions (`classify_file`,
`unvisited_skips`) to cover the defensive branches a full walk does not reach
deterministically. (`_unreadable_dir_skips` and
`_broken_symlink_skips` merged into ONE traversal in `unvisited_skips`
—W4/P-01, performance gate—: this test was the only one pinning the internal
name, and it still tests the SAME contract via the single walk's `onerror`.)
"""

from __future__ import annotations

from collections.abc import Callable
from pathlib import Path
from typing import cast

import pytest
from tepochcalli_flow import citation, source, walk_skips

# --- F1: FileNotFoundError of a REGULAR file ≠ broken symlink ----------------


def test_classify_file_reports_a_vanished_regular_file_as_unreadable_not_a_broken_symlink(
    tmp_path: Path,
) -> None:
    """F5 contract + log honesty: a vanished regular → `unreadable`, not `broken_symlink`.

    A regular file deleted between the walk and classify (walk→classify race)
    produces `FileNotFoundError`, but it is NOT a broken symlink:
    reporting it as `BROKEN_SYMLINK` sends the user hunting for links that never
    existed. The correct reason is `UNREADABLE` and the `detail` must say the
    file VANISHED. The count does not change (`scanned == indexed +
    skipped`); only the reason and the message.

    `source_path` is asserted in its canonical form reusing the walk's same
    criterion: `citation.RESOURCES_DIR` + relative name.
    """
    recursos = tmp_path / citation.RESOURCES_DIR
    recursos.mkdir(parents=True)
    desaparecido = recursos / "nota.md"
    desaparecido.write_text("# Nota\n\nprosa.\n", encoding="utf-8")
    desaparecido.unlink()  # the path no longer exists and was NEVER a symlink

    item = source.classify_file(
        tmp_path,
        desaparecido,
        max_file_bytes=source.DEFAULT_MAX_FILE_BYTES,
    )

    assert isinstance(item, source.SkippedSource)
    assert item.reason is source.SkipReason.UNREADABLE
    assert "disappeared" in item.detail
    assert item.detail != ""
    assert item.source_path == "00-resources/nota.md"
    assert item.path == desaparecido


# --- TOCTOU walk→classify: the file changed during the pass -------------------


def test_classify_file_skips_unreadable_when_doc_kind_raises(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Walk→classify race: if `doc_kind_for`/`normalize` raises → skip, the pass does not abort."""
    recursos = tmp_path / citation.RESOURCES_DIR
    recursos.mkdir(parents=True)
    nota = recursos / "nota.md"
    nota.write_text("# Nota\n\nprosa.\n", encoding="utf-8")

    def _race(file_path: Path) -> citation.DocKind:
        raise ValueError("changed during the pass")

    monkeypatch.setattr(source, "doc_kind_for", _race)

    item = source.classify_file(tmp_path, nota, max_file_bytes=source.DEFAULT_MAX_FILE_BYTES)

    assert isinstance(item, source.SkippedSource)
    assert item.reason is source.SkipReason.UNREADABLE
    assert "changed during the pass" in item.detail


# --- T8: the acceptance rule of os.walk's `onerror` -----------------------


def test_unvisited_skips_ignores_io_errors_that_are_not_permission_denied(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """T8 contract: `_onerror` only counts `PermissionError` INSIDE the resource.

    `localfs.walk_dir` swallows exactly `PermissionError` (`except
    PermissionError: continue`), so `unvisited_skips`' single-walk `onerror` must ignore (a)
    exceptions that are not
    `PermissionError`, (b) a `PermissionError` with no `filename` and (c) one whose
    path falls outside `00-resources/`. The POSITIVE case is included in the same
    test so the `os.walk` double cannot pass vacuously: the
    identity the counter preserves is “1 `unreadable_dir` entry per connector
    `PermissionError` with a path inside the resource, and 0 for everything
    else”.
    """
    recursos = tmp_path / citation.RESOURCES_DIR
    recursos.mkdir(parents=True)
    (recursos / "sub").mkdir()
    matcher = source.build_path_matcher()

    def drive(errores: list[BaseException]) -> list[source.SkippedSource]:
        """Run `unvisited_skips` with an `os.walk` firing `errores`."""

        def fake_walk(
            top: str | Path,
            *,
            onerror: Callable[[OSError], None],
        ) -> list[tuple[str, list[str], list[str]]]:
            """Substitute of `os.walk`: reports each error via `onerror` and walks nothing."""
            for error in errores:
                # os.walk's real hook only delivers OSError; the cast reproduces the
                # entry of a substituted layer without relaxing the double's signature.
                onerror(cast(OSError, error))
            return []

        monkeypatch.setattr(walk_skips.os, "walk", fake_walk)
        return walk_skips.unvisited_skips(tmp_path, recursos, path_matcher=matcher)

    ignorados: list[BaseException] = [
        OSError(5, "error de E/S que el conector NO traga", str(recursos / "sub")),
        RuntimeError("fallo de otra capa"),  # it is not even an OSError
        PermissionError(13, "permiso denegado"),  # no filename
        PermissionError(13, "permiso denegado", str(tmp_path / "fuera-del-recurso")),
    ]
    assert drive(ignorados) == []

    aceptado = [PermissionError(13, "permiso denegado", str(recursos / "sub"))]
    assert [(skip.source_path, skip.reason) for skip in drive(aceptado)] == [
        ("00-resources/sub", source.SkipReason.UNREADABLE_DIR)
    ]


# --- W4/P-01: the shared resolved parent does not change D47's holder ----------


def test_classify_file_with_resolved_parent_agrees_whether_or_not_the_file_is_a_link(
    tmp_path: Path,
) -> None:
    """`resolved_parent` wins ONE `islink` per file instead of a full resolve.

    New path of `_scan_directory` (W4/P-01): resolving the PARENT directory
    is once per directory; the D47 boundary must still distinguish an indexable
    regular file from an escaping symlink — the linked file resolves
    its COMPLETE chain even though the parent comes already resolved.
    """
    vault = tmp_path / "vault"
    recursos = vault / citation.RESOURCES_DIR
    recursos.mkdir(parents=True)
    (recursos / "a.md").write_text("# A\n\nprosa.\n", encoding="utf-8")
    fuera = tmp_path / "fuera.md"
    fuera.write_text("# Fuera\n\nsecreto.\n", encoding="utf-8")
    try:
        (recursos / "secreto.md").symlink_to(fuera)
    except (OSError, NotImplementedError) as exc:  # pragma: no cover - FS with no symlinks
        pytest.skip(f"el filesystem no soporta symlinks: {exc}")
    padre = recursos.resolve()

    regular = source.classify_file(
        vault,
        recursos / "a.md",
        max_file_bytes=source.DEFAULT_MAX_FILE_BYTES,
        resolved_parent=padre,
    )
    enlazado = source.classify_file(
        vault,
        recursos / "secreto.md",
        max_file_bytes=source.DEFAULT_MAX_FILE_BYTES,
        resolved_parent=padre,
    )

    assert isinstance(regular, source.SourceEntry)
    assert regular.source_path == "00-resources/a.md"
    assert isinstance(enlazado, source.SkippedSource)
    assert enlazado.reason is source.SkipReason.SYMLINK_ESCAPE


# --- whitelist of the broken-symlink sweep -----------------------------------


def test_broken_symlink_outside_the_whitelist_is_not_reported_as_a_skip(tmp_path: Path) -> None:
    """F5 + whitelist contract: only the INDEXABLE broken symlink counts as a skip.

    `unvisited_skips` uses the same matcher as the walk: a `roto.xyz -> nada`
    is outside `.md/.markdown/.txt/.pdf`, so it is neither a candidate nor
    a discard. Reporting it would inflate `scanned`/`skipped` with files
    the spec never considered.
    """
    recursos = tmp_path / citation.RESOURCES_DIR
    recursos.mkdir(parents=True)
    try:
        (recursos / "roto.md").symlink_to(recursos / "objetivo_inexistente.md")
        (recursos / "roto.xyz").symlink_to(recursos / "objetivo_inexistente.xyz")
    except (OSError, NotImplementedError) as exc:  # pragma: no cover - FS with no symlinks
        pytest.skip(f"el filesystem no soporta symlinks: {exc}")

    skips = source.unvisited_skips(tmp_path, recursos)

    assert [(skip.source_path, skip.reason) for skip in skips] == [
        ("00-resources/roto.md", source.SkipReason.BROKEN_SYMLINK)
    ]
