"""T7 (Phase 6): `verify.py --spot-check N` — the citation is re-verified against the LIVE file.

Sources of truth: `tasks/plan.md` §Task T7 · `docs/TECH_DEBT.md` TD-13 ·
`specs/spec-mcp-server.md` §`search` (`offsets_ref`) · `specs/spec-rag-engine.md` §citation.

Test decisions, documented on purpose:

* **The vault is COPIED from the recorded golden and indexed ONCE in a subprocess**
(`index_vault`, T8/T9 pattern: cocoindex's environment admits no two
vaults in the same process). Each test works over its own copy —with
its `db/`— to edit/delete files without contaminating the others.
* **The pair the AC demands lives in a single test:** no edition ⇒ exit 0;
post-indexing edition ⇒ exit 1. A `--spot-check` that never
fails proves nothing.
* **Read-only:** `(mtime_ns, size)` snapshot of `db/` before/after each
run ⇒ 0 changes (T9/`test_read_port` pattern).
* **`offsets_ref` is not mixed:** the golden carries md/txt (`source`) and pdf
(`extract`); the clean run must assert BOTH coordinate
spaces. The PDF is re-extracted with markitdown, never sliced from the binary.
"""

from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path

import pytest
from support.mcp_server import index_vault

GOLDEN_VAULT = Path(__file__).parents[1] / "fixtures" / "golden_vault"
"""RECORDED golden vault (md + txt + pdf) — copied, never regenerated."""

GOLDEN_MD = "00-resources/nota_dorada.md"
GOLDEN_TXT = "00-resources/transcripcion_dorada.txt"
GOLDEN_PDF = "00-resources/articulo_dorado.pdf"

SPOT_SAMPLE = 100
"""Asks for more rows than indexed: the sampling covers ALL golden chunks."""

EVIDENCE_ENV = "TEPOCHCALLI_CITATIONS_EVIDENCE"
"""Path of the evidence JSON; absent ⇒ the test only asserts (writes nothing)."""

VERIFY_TIMEOUT_S = 900
# 900 s, not 300: importing cocoindex+lancedb+pyarrow takes ~250 s on fuseblk and
# `test-engine` runs with 3 xdist workers (the product uses 900 s for the same reason).


@dataclass(frozen=True)
class IndexedGolden:
    """Golden vault already indexed (once per module) and its model cache."""

    vault: Path
    model_cache: Path


@pytest.fixture(scope="module")
def indexed_golden(tmp_path_factory: pytest.TempPathFactory) -> IndexedGolden:
    """Copy the golden and indexes it in a subprocess (md + txt + pdf)."""
    vault = tmp_path_factory.mktemp("vault-t7-golden")
    shutil.copytree(GOLDEN_VAULT, vault, dirs_exist_ok=True)
    return IndexedGolden(vault=vault, model_cache=index_vault(vault))


@pytest.fixture()
def vault_copy(indexed_golden: IndexedGolden, tmp_path: Path) -> Path:
    """Per-test copy of the ALREADY-indexed vault (index + model symlink included)."""
    copy = tmp_path / "vault"
    shutil.copytree(indexed_golden.vault, copy, symlinks=True)
    return copy


def _spot_check(vault: Path, model_cache: Path) -> subprocess.CompletedProcess[str]:
    """Run the real CLI (`python -m tepochcalli_flow.verify --spot-check`) over `vault`."""
    env = {
        **os.environ,
        "HF_HOME": str(model_cache),
        "SENTENCE_TRANSFORMERS_HOME": str(model_cache),
        "HF_HUB_OFFLINE": "1",
    }
    return subprocess.run(
        [
            sys.executable,
            "-m",
            "tepochcalli_flow.verify",
            str(vault),
            "--spot-check",
            str(SPOT_SAMPLE),
        ],
        env=env,
        capture_output=True,
        text=True,
        timeout=VERIFY_TIMEOUT_S,
        check=False,
    )


def _snapshot(root: Path) -> dict[str, tuple[int, int | None]]:
    """(mtime_ns, size) per relative path — detects any write or creation."""
    out: dict[str, tuple[int, int | None]] = {}
    for path in sorted(root.rglob("*")):
        out[str(path.relative_to(root))] = (
            path.stat().st_mtime_ns,
            path.stat().st_size if path.is_file() else None,
        )
    return out


def _summarise(proc: subprocess.CompletedProcess[str]) -> dict[str, object]:
    """Summarizes one spot-check run for the evidence (figures, not prose)."""
    rows = [line for line in proc.stdout.splitlines() if line.startswith("  [")]
    rate = re.search(
        r"Tasa de citas reproducibles: (\d+/\d+ \([\d.]+%\)) — (\d+) rotas", proc.stdout
    )
    return {
        "rows_sampled": len(rows),
        "source_rows": sum("offsets_ref=source" in line for line in rows),
        "extract_rows": sum("offsets_ref=extract" in line for line in rows),
        "rate": rate.group(1) if rate else None,
        "broken": int(rate.group(2)) if rate else None,
        "exit_code": proc.returncode,
    }


def _write_evidence(
    clean: subprocess.CompletedProcess[str], broken: subprocess.CompletedProcess[str]
) -> None:
    """Dump the measured figures to the evidence JSON if the env requests it (T7 AC)."""
    target = os.environ.get(EVIDENCE_ENV)
    if not target:
        return
    path = Path(target)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        json.dumps(
            {
                "command": f'{EVIDENCE_ENV}="{path}" just python-test-file spot_check',
                "vault": "tests/fixtures/golden_vault (md + txt + pdf)",
                "spot_check_requested": SPOT_SAMPLE,
                "read_only": "snapshot (mtime_ns, size) de db/ sin cambios en las 3 corridas",
                "clean": _summarise(clean),
                "after_external_edit": {
                    "edited_file": GOLDEN_MD,
                    **_summarise(broken),
                },
            },
            ensure_ascii=False,
            indent=2,
        )
        + "\n",
        encoding="utf-8",
    )


def test_spot_check_verifies_every_sampled_row_and_never_writes(
    vault_copy: Path, indexed_golden: IndexedGolden
) -> None:
    """With no edition: 100 % of rows reproducible, both `offsets_ref`, `db/` intact."""
    db_dir = vault_copy / ".tepochcalli" / "db"
    before = _snapshot(db_dir)

    proc = _spot_check(vault_copy, indexed_golden.model_cache)

    assert proc.returncode == 0, (
        f"spot-check failed over a clean golden:\n{proc.stdout}\n{proc.stderr}"
    )
    assert "Spot-check" in proc.stdout
    # Both coordinate spaces of the contract appear and NONE comes out broken.
    assert "offsets_ref=source" in proc.stdout, "md/txt must be cited against the original"
    assert "offsets_ref=extract" in proc.stdout, "the pdf must be cited against the extracted text"
    assert "BROKEN" not in proc.stdout and "MISSING" not in proc.stdout, proc.stdout
    assert re.search(r"Tasa de citas reproducibles: (\d+)/\1 \(100\.0%\)", proc.stdout), (
        f"the rate must be 100 % over the clean golden:\n{proc.stdout}"
    )
    # The golden's three sources are covered by the sampling.
    for source in (GOLDEN_MD, GOLDEN_TXT, GOLDEN_PDF):
        assert source in proc.stdout, f"{source} did not enter the sampling:\n{proc.stdout}"

    assert _snapshot(db_dir) == before, (
        "the spot-check modified .tepochcalli/db/ (the verifier only reads!)"
    )


def test_spot_check_exits_nonzero_when_a_cited_file_changes_after_indexing(
    vault_copy: Path, indexed_golden: IndexedGolden
) -> None:
    """The AC PAIR: exit 0 with no edition → exit 1 after editing the cited file."""
    db_dir = vault_copy / ".tepochcalli" / "db"
    before = _snapshot(db_dir)

    clean = _spot_check(vault_copy, indexed_golden.model_cache)
    assert clean.returncode == 0, f"clean baseline must exit 0:\n{clean.stdout}\n{clean.stderr}"

    # EXTERNAL edition after indexing: stored offsets no longer
    # reproduce the file's text. The index is untouched (TD-4/TD-13).
    edited = vault_copy / GOLDEN_MD
    original = edited.read_text(encoding="utf-8")
    edited.write_text("# Encabezado añadido tras indexar\n\n" + original, encoding="utf-8")

    broken = _spot_check(vault_copy, indexed_golden.model_cache)

    assert broken.returncode == 1, (
        f"a citation that no longer exists in the live file must exit ≠ 0:\n{broken.stdout}"
    )
    assert "[BROKEN]" in broken.stdout, broken.stdout
    assert GOLDEN_MD in broken.stdout, "the report must name the edited file"
    assert re.search(r"Tasa de citas reproducibles: \d+/\d+ \((?!100\.0%)\d", broken.stdout), (
        f"the rate must drop below 100 % and be published:\n{broken.stdout}"
    )

    assert _snapshot(db_dir) == before, "the spot-check must not touch `db/` on breakages"

    _write_evidence(clean, broken)


def test_spot_check_reports_missing_source_as_broken(
    vault_copy: Path, indexed_golden: IndexedGolden
) -> None:
    """A missing `source_path` is a broken citation (MISSING severity), not a crash."""
    (vault_copy / GOLDEN_TXT).unlink()

    proc = _spot_check(vault_copy, indexed_golden.model_cache)

    assert proc.returncode == 1, proc.stdout
    assert f"[MISSING] {GOLDEN_TXT}" in proc.stdout, proc.stdout
    assert "Traceback" not in proc.stderr, proc.stderr
