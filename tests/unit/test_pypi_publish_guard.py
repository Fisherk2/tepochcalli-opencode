"""Guard for the irreversible beta-publishing recipe (Phase 6.15 gap 5).

Only read-only `just --show` and a no-argument `just --dry-run` are invoked:
`pypi-publish-beta` is NEVER executed with a version (it publishes to PyPI).
"""

from __future__ import annotations

import subprocess
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parents[2]


def test_pypi_publish_beta_declares_required_version_and_fails_closed_without_it(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Gap 5: an explicit `version` argument is mandatory; no-arg invocation aborts."""
    monkeypatch.delenv("UV_PUBLISH_TOKEN", raising=False)

    show = subprocess.run(
        ["just", "--show", "pypi-publish-beta"],
        cwd=REPO_ROOT,
        capture_output=True,
        text=True,
        timeout=30,
        check=False,
    )
    assert show.returncode == 0, show.stderr
    signature = next(
        (line for line in show.stdout.splitlines() if line.startswith("pypi-publish-beta ")),
        "",
    )
    assert signature.startswith("pypi-publish-beta version"), show.stdout
    assert "{{ version }}" in show.stdout, show.stdout

    dry = subprocess.run(
        ["just", "--dry-run", "pypi-publish-beta"],
        cwd=REPO_ROOT,
        capture_output=True,
        text=True,
        timeout=30,
        check=False,
    )
    assert dry.returncode != 0
    assert "got 0 positional arguments but takes 1" in dry.stderr, dry.stderr
    assert "uv publish" not in dry.stdout


def test_publish_and_release_workflows_pin_tag_version_and_main_ancestor_guards() -> None:
    """Both release workflows keep the tag/version/CHANGELOG/main-ancestor guards."""
    publish = (REPO_ROOT / ".github" / "workflows" / "publish.yml").read_text(encoding="utf-8")
    release = (REPO_ROOT / ".github" / "workflows" / "release.yml").read_text(encoding="utf-8")

    for name, text in (("publish.yml", publish), ("release.yml", release)):
        assert "fetch-depth: 0" in text, name
        assert "git merge-base --is-ancestor HEAD origin/main" in text, name
        assert "tepochcalli-v${version}" in text, name
        assert r"^## \[${version}\]" in text, name

    assert "tepochcalli-v*" in publish
    assert "ref: ${{ env.TAG }}" in release
    assert 'case "${version}" in *-*)' in release
    assert "--prerelease" in release
    assert "tepochcalli-v[0-9]*" in release
    for name, text in (("publish.yml", publish), ("release.yml", release)):
        code = "\n".join(line for line in text.splitlines() if not line.lstrip().startswith("#"))
        assert "--clobber" not in code, name


def test_script_rejects_the_stable_version_before_any_side_effect() -> None:
    """Gap 6: `0.1.0` (non-prerelease) aborts at the regex, no `.env`/publish."""
    run = subprocess.run(
        ["bash", "scripts/pypi-publish-beta.sh", "0.1.0"],
        cwd=REPO_ROOT,
        capture_output=True,
        text=True,
        timeout=30,
        check=False,
    )
    assert run.returncode == 1, (run.stdout, run.stderr)
    assert "is not a prerelease" in run.stderr, run.stderr
    assert ".env" not in run.stderr, run.stderr
