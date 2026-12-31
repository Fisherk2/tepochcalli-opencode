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
