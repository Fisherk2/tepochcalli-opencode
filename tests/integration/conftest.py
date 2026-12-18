"""Shared fixtures of the integration tests (P0-1, 2026-11-16).

The ADVERSARIAL vault (golden + cjk + dense + tabular PDF) is indexed ONCE per
SESSION and consumed by `test_mcp_budget_adversarial` (T7) and
`test_mcp_token_budget` (T6): before, each module built its own index
over the same content — two subprocess indexings of ~50 s each.

Why the builder lives HERE and not as a fixture imported between modules: a
fixture imported in another module registers one `FixtureDef` PER MODULE
(`_pytest/fixtures.py::_register_fixture`, no dedupe by function) and would run
twice even if it says `scope="session"`. Only conftest registers ONE
`FixtureDef` with its node in this directory, equally visible to all
child modules.

The helpers the builder uses (`TABLE_PDF`, `_dense_content`, `_cjk_content`)
are imported from T7's module: acyclic (T7 does not import this conftest) and
`test_*.py` matches pytest's assertion-rewriting pattern, so
T7's asserts keep detailed messages.
"""

from __future__ import annotations

import shutil

import pytest
from support.mcp_server import index_vault
from tepochcalli_flow import citation
from test_mcp_budget_adversarial import TABLE_PDF, _cjk_content, _dense_content
from test_mcp_search import FIXTURE_VAULT, IndexedVault


@pytest.fixture(scope="session")
def adversarial_vault(tmp_path_factory: pytest.TempPathFactory) -> IndexedVault:
    """Adversarial vault indexed ONCE per session — shared by T7 and T6 (P0-1).

    Indexing ALWAYS in a subprocess with canonical env (T2 pattern):
    cocoindex's global environment admits no two vaults in the parent process.
    Both modules ONLY read the index (search + rows), each with its own
    module-scoped `_backend_on` — the shared index does not mutate.
    """
    vault = tmp_path_factory.mktemp("vault-t7-adversarial")
    shutil.copytree(FIXTURE_VAULT, vault, dirs_exist_ok=True)
    resources = vault / citation.RESOURCES_DIR
    (resources / "cjk.md").write_text(_cjk_content(), encoding="utf-8")
    (resources / "denso.md").write_text(_dense_content(), encoding="utf-8")
    shutil.copy(TABLE_PDF, resources / "tablas.pdf")

    models_link = index_vault(vault)
    return IndexedVault(vault=vault, model_cache=models_link)
