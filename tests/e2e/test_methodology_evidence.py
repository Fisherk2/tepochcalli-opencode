"""T14: the D9-run verifier is born knowing how to fail (TDD pattern).

Runs the standalone `verify_methodology_evidence.py` script against the synthetic
evidence of `tests/fixtures/methodology_evidence/`: green on `good/` and exit != 0
on each defect, with the corresponding (a)-(d) point named in the output.
"""

from __future__ import annotations

import subprocess
import sys
from pathlib import Path

import pytest

SCRIPT = Path(__file__).with_name("verify_methodology_evidence.py")
FIXTURES = Path(__file__).resolve().parents[1] / "fixtures" / "methodology_evidence"


def _run(case: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [sys.executable, str(SCRIPT), str(FIXTURES / case)],
        capture_output=True,
        text=True,
        timeout=60,
        check=False,
    )


def test_methodology_good_evidence_exits_zero() -> None:
    """Well-formed evidence passes the four points with exit 0."""
    proc = _run("good")
    assert proc.returncode == 0, proc.stdout + proc.stderr
    assert "PASS (a)" in proc.stdout
    assert "PASS (b)" in proc.stdout
    assert "PASS (c)" in proc.stdout
    assert "PASS (d)" in proc.stdout


@pytest.mark.parametrize(
    ("case", "point", "name"),
    [
        ("bad-tray", "(a)", "02-drafts/rubric.md"),
        ("bad-frontmatter", "(b)", "style"),
        ("bad-transcript", "(c)", "07-review-transcript.txt"),
        ("bad-mcp-first", "(d)", "00-resources/fotosintesis.md"),
    ],
)
def test_methodology_defect_exits_nonzero(case: str, point: str, name: str) -> None:
    """Each synthetic defect turns the verifier red over its point."""
    proc = _run(case)
    assert proc.returncode != 0, proc.stdout + proc.stderr
    assert f"FAIL {point}" in proc.stdout, proc.stdout
    assert name in proc.stdout, proc.stdout
