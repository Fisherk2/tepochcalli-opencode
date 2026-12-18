"""`app.py` wiring that only the real process exercises: vault root and boundary (T6/T8).

Importing `tepochcalli_flow.app` drags in torch/Docling/lancedb (lifespan and
components), so these tests live in `integration/` and not in `unit/`: the
surface is the flow's STARTUP, not pure logic.

Contracts pinned here:

* **Default vault root** (docs/ARCHITECTURE + `app.py` docstring):
with no `TEPOCHCALLI_VAULT_ROOT`, the root is the payload's, which the wizard
materializes (`<vault>/.tepochcalli/flow/tepochcalli_flow/app.py` ⇒
the `obsidian-workspace/`). The suite ALWAYS overrides it with the env var,
so without this test the derivation by `__file__` —the one ALL real
vaults use— would stay uncovered.
* **Trust boundary** (2026-10-22 decision, docs/SECURITY.md): the
walk feeding `mount_each` cannot index a symlink whose target lives
outside `00-resources/`. What is pinned here is the WIRING (`_indexable_items`), not the
isolated `classify_file` rule (already covered in `test_parsers.py`): it is the
regression that would index `~/.ssh/id_rsa` silently.
"""

from __future__ import annotations

import asyncio
import logging
from pathlib import Path

import pytest
from tepochcalli_flow import app, citation

VAULT_ROOT = Path(app.__file__).resolve().parents[3]
"""Root derived by `__file__` — the SAME computation as `resolve_vault_root`."""


def test_resolve_vault_root_derives_the_payload_vault_when_no_env_override_is_set(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Root contract (app.py): with no `TEPOCHCALLI_VAULT_ROOT` the root is the payload.

    `Path(app.__file__).resolve().parents[3]` is the documented derivation:
    `.../tepochcalli_flow/app.py` → `tepochcalli_flow/` → `flow/` →
    `.tepochcalli/` → the vault. It must be a real directory and contain the
    `.tepochcalli/` runtime the wizard materializes; otherwise every installed
    vault would point at a nonexistent root.
    """
    monkeypatch.delenv(app.VAULT_ROOT_ENV, raising=False)

    root = app.resolve_vault_root()

    assert root == VAULT_ROOT
    assert root.name == "obsidian-workspace"
    assert root.is_dir()
    assert (root / ".tepochcalli").is_dir()


def test_indexable_items_skips_a_symlink_that_escapes_the_vault_and_keeps_the_rest(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """Boundary contract (T2): `_indexable_items` discards the symlink escaping the VAULT.

    The connector's walk resolves the symlink and would deliver the file from OUTSIDE;
    the wiring must classify it as `symlink_escape`, log it as a skip and
    keep indexing the rest. `scanned` counts both candidates (the indexable
    one and the skip) so that `scanned == indexed + skipped` stays true.
    Each `localfs.File` delivered to `index_file` carries explicit `base_dir=ROOT_KEY`
    (D62): a bare `Path` would use the CWD as base.
    """
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.app")
    vault = tmp_path / "vault"
    resources_dir = vault / citation.RESOURCES_DIR
    resources_dir.mkdir(parents=True)
    (resources_dir / "ok.md").write_text("# Ok\n\nprosa.\n", encoding="utf-8")
    outside = tmp_path / "outside"
    outside.mkdir()
    (outside / "secret.md").write_text("# Secreto\n\nfuera del vault.\n", encoding="utf-8")
    try:
        (resources_dir / "escape.md").symlink_to(outside / "secret.md")
    except (OSError, NotImplementedError) as exc:  # pragma: no cover - FS with no symlinks
        pytest.skip(f"el filesystem no soporta symlinks: {exc}")

    items, scanned, _candidates, skips = asyncio.run(
        app._indexable_items(vault, (citation.RESOURCES_DIR,))
    )
    assert [skip.reason for skip in skips] == ["symlink_escape"]  # F4.2: the detail is carried by

    keys = {key for key, _file in items}
    assert "00-resources/ok.md" in keys
    assert not any(key.endswith("escape.md") for key in keys)
    assert scanned == 2  # ok.md + the escaping symlink, both visited
    for key, work in items:
        # F5.3: the item is (vault-relative path, sha256) — the per-content memo key
        # travels as a hash; the relative path remains the key (D62).
        assert work.relative_path == key
        assert len(work.content_hash) == 64 and all(
            character in "0123456789abcdef" for character in work.content_hash
        )
    messages = [record.getMessage() for record in caplog.records]
    assert any("symlink_escape" in message for message in messages), messages


def test_roots_for_defaults_to_resources_and_preserves_explicit_roots() -> None:
    """`refresh_blocking(None)` indexes `00-resources/`; given roots travel as-is (h)."""
    assert app._roots_for(None) == (citation.RESOURCES_DIR,)
    assert app._roots_for(["materiales", "documentos"]) == ("materiales", "documentos")
