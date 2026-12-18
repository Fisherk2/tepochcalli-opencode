"""Guard of the `tepochcalli` crate's publication metadata.

Why it exists: crates.io **rejects** `cargo publish` if the manifest does not
declare `description`, `license`/`license-file`, `repository` and `readme` (and
demands 1..=5 `keywords` with valid `categories` from the catalog). That failure is only
seen when publishing, late and in public: this test brings it forward to the suite.
The wizard's channel is the `uvx tepochcalli` wheel (ADR-014); the
`cargo binstall` metadata ADR-013's retired channel demanded no longer exists.

Stdlib only (`tomllib`): the manifest is read as data, with no `cargo` invocation.
"""

from __future__ import annotations

import tomllib
from pathlib import Path
from typing import Any

CRATE_DIR = Path(__file__).resolve().parents[2] / "crates" / "tepochcalli"
MANIFEST = CRATE_DIR / "Cargo.toml"

# Fields crates.io demands (plus those the crate sheet needs to be
# useful): without them the index rejects the publish with `missing or empty metadata`.
REQUIRED_FIELDS = (
    "description",
    "license",
    "repository",
    "homepage",
    "readme",
    "keywords",
    "categories",
)


def _package() -> dict[str, Any]:
    with MANIFEST.open("rb") as handle:
        return tomllib.load(handle)["package"]


def test_package_declares_crates_io_metadata() -> None:
    """Without these fields the crates.io index rejects the publish."""
    package = _package()

    missing = [field for field in REQUIRED_FIELDS if not package.get(field)]
    assert not missing, f"{MANIFEST} without the mandatory fields to publish: {missing}"

    assert package["license"] == "MIT"
    assert 1 <= len(package["keywords"]) <= 5, "crates.io accepts between 1 and 5 keywords"


def test_package_name_matches_crate_directory() -> None:
    """`name` and path must coincide (cargo publishes the crate under that name)."""
    assert _package()["name"] == CRATE_DIR.name == "tepochcalli"


def test_readme_path_resolves() -> None:
    """The declared `readme` must exist (it is what crates.io renders)."""
    readme = CRATE_DIR / _package()["readme"]

    assert readme.is_file(), f"nonexistent crate readme: {readme}"


def test_package_excludes_integration_tests() -> None:
    """Integration tests do not travel in the `.crate`."""
    assert "tests/" in _package().get("exclude", []), (
        "the .crate must exclude tests/: cargo install ignores them; they duplicate the package"
    )
