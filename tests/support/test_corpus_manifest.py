"""Tests of the scale-corpus manifest (Phase 6, T1) — written red first.

Sources of truth:

* tasks/plan.md §5 T1 — deterministic corpus 10 000 md + 1 000 PDF with
`corpus-manifest.json` (relative path, sha256, bytes, kind + `seed`,
`generator_version`, totals), reproducible and reusable without re-indexing.
* tasks/todo.md T1 — two materializations ⇒ identical manifest (tree
hash, not folder comparison); the verified manifest skips
materialization; `obsidian-workspace/.tepochcalli/{db,models}` intact.

The corpus of these tests is **tiny** (parameters) to fit in <2 s: the
real scale (10k/1k) is a one-shot measurement, never a test.
"""

from __future__ import annotations

import hashlib
import json
from pathlib import Path

import pytest
from corpus import MANIFEST_NAME, materialize, materialize_or_verify, verify

MD_COUNT = 5
PDF_COUNT = 3
SEED = 424242


def test_manifest_has_one_entry_per_file_with_hashes(tmp_path: Path) -> None:
    """Manifest: global metadata + per-file `path`/`sha256`/`bytes`/`kind`."""
    manifest = materialize(tmp_path, md_count=MD_COUNT, pdf_count=PDF_COUNT, seed=SEED)
    data = json.loads((tmp_path / MANIFEST_NAME).read_text(encoding="utf-8"))

    assert data["seed"] == SEED
    assert data["generator_version"] == manifest.generator_version
    assert data["totals"]["md"] == MD_COUNT
    assert data["totals"]["pdf"] == PDF_COUNT
    assert data["totals"]["files"] == MD_COUNT + PDF_COUNT
    assert len(data["files"]) == MD_COUNT + PDF_COUNT

    paths = [entry["path"] for entry in data["files"]]
    assert paths == sorted(paths), "entries are sorted by path (canonical manifest)"
    for entry in data["files"]:
        assert set(entry) == {"path", "sha256", "bytes", "kind"}
        assert not entry["path"].startswith("/"), "path relative to the corpus root"
        file_path = tmp_path / entry["path"]
        payload = file_path.read_bytes()
        assert hashlib.sha256(payload).hexdigest() == entry["sha256"]
        assert len(payload) == entry["bytes"]
        assert entry["kind"] == file_path.suffix.lstrip(".")


def test_two_materializations_with_the_same_seed_are_identical(tmp_path: Path) -> None:
    """Same seed ⇒ same canonical JSON and same tree hash (folders are not compared)."""
    first = materialize(tmp_path / "a", md_count=MD_COUNT, pdf_count=PDF_COUNT, seed=SEED)
    second = materialize(tmp_path / "b", md_count=MD_COUNT, pdf_count=PDF_COUNT, seed=SEED)

    assert first.canonical_json() == second.canonical_json()
    assert first.tree_sha256 == second.tree_sha256
    # Canonical = `sort_keys=True` and no spaces, no timestamps or absolute paths inside.
    assert first.canonical_json() == json.dumps(
        json.loads(first.canonical_json()), sort_keys=True, separators=(",", ":")
    )
    assert str(tmp_path) not in first.canonical_json()


def test_valid_manifest_is_reused_without_rewriting(tmp_path: Path) -> None:
    """A valid manifest is verified and skips materialization (mtime_ns intact)."""
    materialize(tmp_path, md_count=MD_COUNT, pdf_count=PDF_COUNT, seed=SEED)
    before = _mtimes(tmp_path)

    manifest, reused = materialize_or_verify(
        tmp_path, md_count=MD_COUNT, pdf_count=PDF_COUNT, seed=SEED
    )

    assert reused is True
    assert verify(tmp_path, manifest) == []
    assert _mtimes(tmp_path) == before, "reuse does not rewrite any file"


def test_missing_manifest_materializes_the_corpus(tmp_path: Path) -> None:
    """With no previous manifest it materializes (and states it was not a reuse)."""
    manifest, reused = materialize_or_verify(
        tmp_path, md_count=MD_COUNT, pdf_count=PDF_COUNT, seed=SEED
    )

    assert reused is False
    assert len(manifest.files) == MD_COUNT + PDF_COUNT
    assert (tmp_path / MANIFEST_NAME).is_file()


def test_tampered_file_invalidates_the_manifest(tmp_path: Path) -> None:
    """An altered file ⇒ verification with discrepancies and NEVER silent regeneration."""
    manifest = materialize(tmp_path, md_count=MD_COUNT, pdf_count=PDF_COUNT, seed=SEED)
    victim = tmp_path / manifest.files[0].path
    victim.write_text("alterado fuera del generador\n", encoding="utf-8")

    problems = verify(tmp_path, manifest)

    assert problems, "the alteration must be detected"
    assert any(manifest.files[0].path in problem for problem in problems)
    with pytest.raises(RuntimeError):
        materialize_or_verify(tmp_path, md_count=MD_COUNT, pdf_count=PDF_COUNT, seed=SEED)
    assert victim.read_text(encoding="utf-8") == "alterado fuera del generador\n"


def _mtimes(root: Path) -> dict[str, int]:
    """`mtime_ns` of the whole tree: the proof that reuse does not write."""
    return {
        path.relative_to(root).as_posix(): path.stat().st_mtime_ns
        for path in root.rglob("*")
        if path.is_file()
    }
