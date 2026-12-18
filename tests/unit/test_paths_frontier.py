"""T7 (D31/D64/D65): B′ boundary — inside/outside, existence and type, suggestions, fail-fast.

Sources of truth:

* tasks/todo.md T7 AC (a), (b), (i), (j) — `validate_vault_path` returns the
ABSOLUTE path if inside the vault; outside (external absolute, `..`, escaping
symlink) ⇒ typed error the edge maps to `VALIDATION_ERROR`.
* tasks/plan.md §5.9 — three buckets: nonexistent ⇒ `details: {requested,
exists: false, suggestions[], vault_dirs[]}`; wrong type ⇒ `{requested,
exists: true, expected, found}`; similarity suggestions WITHOUT distinguishing
case (`Documentos` → `documentos`).
* ADR-010 §4.8 (D64) and D65 (atomic fail-fast: one bad root ⇒ nothing is
indexed).

The error is `paths.VaultPathError` (subclass of `ValueError`: what AC (a)
calls “`ValueError` → `VALIDATION_ERROR`”) and carries its `details` into the payload.
"""

from __future__ import annotations

from pathlib import Path

import pytest
from tepochcalli_mcp import paths


def _vault(tmp_path: Path) -> Path:
    """Minimal vault with two indexable top-level folders and one dot folder."""
    vault = tmp_path / "vault"
    for name in ("00-resources", "documentos", "materiales", ".tepochcalli"):
        (vault / name).mkdir(parents=True)
    (vault / "documentos" / "informe.docx").write_text("x", encoding="utf-8")
    return vault


def test_relative_path_inside_resolves_to_the_absolute_path(tmp_path: Path) -> None:
    """Inside ⇒ resolved ABSOLUTE path (the one the engine and converter consume)."""
    vault = _vault(tmp_path)

    resolved = paths.validate_vault_path(
        "documentos/informe.docx", vault, must_exist=True, expect="file"
    )

    assert resolved == (vault / "documentos" / "informe.docx").resolve()
    assert resolved.is_absolute()


def test_absolute_path_inside_is_accepted(tmp_path: Path) -> None:
    """An absolute path INSIDE the vault is legitimate (the agent sometimes knows it)."""
    vault = _vault(tmp_path)

    resolved = paths.validate_vault_path(vault / "documentos", vault, must_exist=True)

    assert resolved == (vault / "documentos").resolve()


def test_a_destination_with_existing_parent_returns_the_future_target(tmp_path: Path) -> None:
    """Destination (`must_exist=False`): the PARENT is validated; the file does not exist yet."""
    vault = _vault(tmp_path)

    target = paths.validate_vault_path("documentos/nuevo.md", vault, must_exist=False)

    assert target == (vault / "documentos" / "nuevo.md").resolve()
    assert not target.exists()


def test_absolute_path_outside_the_vault_is_rejected(tmp_path: Path) -> None:
    """External absolute ⇒ error; the external file is not created (B′, D31)."""
    vault = _vault(tmp_path)
    outside = tmp_path / "fuera.md"

    with pytest.raises(paths.VaultPathError):
        paths.validate_vault_path(outside, vault, must_exist=False)

    assert not outside.exists()


@pytest.mark.parametrize(
    "raw",
    [
        "00-resources/../fuera.md",
        "../fuera.md",
        "documentos/../../fuera.md",
        "/etc/passwd",
    ],
)
def test_parent_segments_and_external_absolutes_are_rejected(tmp_path: Path, raw: str) -> None:
    """`..` in any form and external absolutes outside the vault ⇒ typed error."""
    vault = _vault(tmp_path)

    with pytest.raises(paths.VaultPathError):
        paths.validate_vault_path(raw, vault, must_exist=True)


def test_symlink_that_escapes_the_vault_is_rejected(tmp_path: Path) -> None:
    """A link INSIDE the vault pointing OUTSIDE also falls (boundary = vault)."""
    vault = _vault(tmp_path)
    outside = tmp_path / "secreto.md"
    outside.write_text("no debe leerse", encoding="utf-8")
    (vault / "link.md").symlink_to(outside)

    with pytest.raises(paths.VaultPathError):
        paths.validate_vault_path("link.md", vault, must_exist=True)


def test_empty_path_is_rejected(tmp_path: Path) -> None:
    """An empty path is not a path: validation error, not a whole-vault read."""
    vault = _vault(tmp_path)

    with pytest.raises(paths.VaultPathError):
        paths.validate_vault_path("   ", vault, must_exist=False)


# --- existence and type (D64) ----------------------------------------------------


def test_missing_path_reports_exists_false_with_suggestions_and_vault_dirs(
    tmp_path: Path,
) -> None:
    """Nonexistent ⇒ `details: {requested, exists: false, suggestions[], vault_dirs[]}`."""
    vault = _vault(tmp_path)

    with pytest.raises(paths.VaultPathError) as excinfo:
        paths.validate_vault_path("Documentos/informe.docx", vault, must_exist=True)

    details = excinfo.value.details
    assert details is not None
    assert details["requested"] == "Documentos/informe.docx"
    assert details["exists"] is False
    assert details["suggestions"] == ["documentos"], "case-insensitive suggestion, REAL name"
    assert details["vault_dirs"] == ["00-resources", "documentos", "materiales"]


def test_missing_parent_of_a_destination_is_a_validation_error(tmp_path: Path) -> None:
    """The destination's parent must exist and be a directory (D64), before writing."""
    vault = _vault(tmp_path)

    with pytest.raises(paths.VaultPathError) as excinfo:
        paths.validate_vault_path("00-resources/fuentes/x.md", vault, must_exist=False)

    details = excinfo.value.details
    assert details is not None
    assert details["exists"] is False
    assert "suggestions" in details and "vault_dirs" in details


def test_wrong_type_reports_expected_and_found(tmp_path: Path) -> None:
    """Wrong type ⇒ `{requested, exists: true, expected, found}`."""
    vault = _vault(tmp_path)
    (vault / "00-resources" / "nota.md").write_text("x", encoding="utf-8")

    with pytest.raises(paths.VaultPathError) as excinfo:
        paths.validate_vault_path("00-resources/nota.md/sub.md", vault, must_exist=False)

    assert excinfo.value.details == {
        "requested": "00-resources/nota.md/sub.md",
        "exists": True,
        "expected": "directory",
        "found": "file",
    }


def test_expect_file_on_a_directory_is_a_validation_error(tmp_path: Path) -> None:
    """`expect` declares the edge's type: a directory where a document is expected ⇒ error."""
    vault = _vault(tmp_path)

    with pytest.raises(paths.VaultPathError) as excinfo:
        paths.validate_vault_path("documentos", vault, must_exist=True, expect="file")

    assert excinfo.value.details == {
        "requested": "documentos",
        "exists": True,
        "expected": "file",
        "found": "directory",
    }


# --- vault_dirs (D67, reused by rag_status at T8) --------------------------


def test_vault_dirs_lists_non_dotted_top_level_directories(tmp_path: Path) -> None:
    """Top level, sorted, with no dot ones (`.tepochcalli/`, `.obsidian/`…)."""
    vault = _vault(tmp_path)

    assert paths.vault_dirs(vault) == ("00-resources", "documentos", "materiales")


def test_vault_dirs_of_a_missing_vault_is_empty(tmp_path: Path) -> None:
    """Missing vault ⇒ empty list (T8 reports `available_roots: []`, not INTERNAL)."""
    assert paths.vault_dirs(tmp_path / "no-existe") == ()


# --- validate_roots (D44/D65) ----------------------------------------------------


def test_missing_directories_defaults_to_resources(tmp_path: Path) -> None:
    """`None` and empty list ⇒ `("00-resources",)` (D42: the product default)."""
    vault = _vault(tmp_path)

    assert paths.validate_roots(None, vault) == ("00-resources",)
    assert paths.validate_roots([], vault) == ("00-resources",)


def test_existing_roots_are_returned_normalized_in_order(tmp_path: Path) -> None:
    """N valid roots (folders and one loose file, D46) ⇒ vault-relative tuple."""
    vault = _vault(tmp_path)

    roots = paths.validate_roots(["documentos/", "materiales", "documentos/informe.docx"], vault)

    assert roots == ("documentos", "materiales", "documentos/informe.docx")


def test_one_bad_root_among_three_is_fail_fast_atomic(tmp_path: Path) -> None:
    """D65: 1 bad root among 3 ⇒ error NAMING the bad one; none is returned."""
    vault = _vault(tmp_path)

    with pytest.raises(paths.VaultPathError) as excinfo:
        paths.validate_roots(["00-resources", "Documentos", "materiales"], vault)

    details = excinfo.value.details
    assert "Documentos" in str(excinfo.value)
    assert details is not None
    assert details["requested"] == "Documentos"
    assert details["exists"] is False
    assert details["suggestions"] == ["documentos"]
    assert details["vault_dirs"] == ["00-resources", "documentos", "materiales"]


def test_a_root_outside_the_vault_is_rejected(tmp_path: Path) -> None:
    """Same rules as the entry: `..` and external absolutes are not roots (D31)."""
    vault = _vault(tmp_path)

    with pytest.raises(paths.VaultPathError):
        paths.validate_roots(["../fuera"], vault)


def test_the_vault_itself_is_not_a_root(tmp_path: Path) -> None:
    """`.` is not a root: the index reasons by folders, not by the whole vault (D67)."""
    vault = _vault(tmp_path)

    with pytest.raises(paths.VaultPathError, match="vault entero"):
        paths.validate_roots(["."], vault)
