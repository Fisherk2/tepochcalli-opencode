"""TD-2 option B (2026-11-12): refresh progress trace — on stderr, not in the contract.

Source of truth: `docs/acceptance/documents.md` §6 — a 335-page
book takes **50.6 s just to extract** (108.5 s with indexing) and the
user saw silence; the 30-page PDF (3.14 s) does fit in the 30 s Δ
(D51). The owner's decision is **D51 + trace per binary document**, without
touching the MCP contract (ADR-005).

Three invariants, one per test:

1. `index_refresh` names in **stderr** each processed binary document with its
extraction time; `.md` files do NOT generate one line each (a vault of
10 000 notes would be 10 000 noise lines).
2. The answer JSON keeps EXACTLY
`{scanned, indexed, skipped, elapsed_ms, locked, roots}` — zero new
fields, same order (the frozen shape of `asdict(RefreshReport)`).
3. **stdout stays clean**: it is the JSON-RPC channel; a log line there
breaks the protocol. Proven with the refresh in a subprocess
(`REFRESH_SCRIPT`), where stdout is read byte for byte.

The lock is traced honestly: if another process holds the flock, the trace
says so and does NOT announce documents that will not be processed.
"""

from __future__ import annotations

import asyncio
import json
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

import pytest
from model_cache import link_model_cache, resolve_model_cache
from support.mcp_server import running_server, server_env, warm_model
from tepochcalli_flow import app as flow_app
from tepochcalli_flow import citation

REPORT_FIELDS = ["scanned", "indexed", "skipped", "elapsed_ms", "locked", "roots", "files"]
"""Exact order of `asdict(RefreshReport)`; F4.2 beta.17 adds additive `files` at the end."""

FIXTURE_PDF = Path(__file__).parents[1] / "fixtures" / "pdf" / "articulo_t7.pdf"
"""Real 1-page PDF (the case with the markitdown extractor, the slow one)."""

NOTA = "# Nota\n\nProsa markdown: se extrae en microsegundos y no se traza una a una.\n"

REFRESH_SCRIPT = """
import dataclasses, json, logging, sys
logging.basicConfig(stream=sys.stderr, level=logging.INFO)  # igual que __main__.main()
from tepochcalli_flow.app import refresh_blocking
print(json.dumps(dataclasses.asdict(refresh_blocking())), flush=True)
"""
"""Refresh in a subprocess with observable stdout: proof the log does not touch it."""


@pytest.fixture(scope="module")
def model_cache(tmp_path_factory: pytest.TempPathFactory) -> Path:
    """Model cache warmed ONCE (the cold download is not this test's)."""
    warm_model(tmp_path_factory.mktemp("vault-progress-warm"))
    return resolve_model_cache()


def _vault_with_md_and_pdf(root: Path, cache: Path) -> tuple[Path, Path]:
    """Minimal vault of the slow case: 1 `.md` (no trace) + 1 `.pdf` (with trace)."""
    resources = root / citation.RESOURCES_DIR
    resources.mkdir(parents=True)
    (resources / "nota.md").write_text(NOTA, encoding="utf-8")
    shutil.copy(FIXTURE_PDF, resources / "ejemplo.pdf")
    return root, link_model_cache(root, cache)


def test_index_refresh_traces_the_pdf_in_stderr_and_keeps_the_json_shape(
    tmp_path: Path, model_cache: Path
) -> None:
    """The PDF is named on stderr with its time; the JSON keeps the exact 6 keys."""
    vault, models_link = _vault_with_md_and_pdf(tmp_path, model_cache)
    stderr = tempfile.TemporaryFile()

    async def go() -> dict[str, object]:
        async with running_server(server_env(vault, models_link), errlog=stderr) as session:
            result = await session.call_tool("index_refresh", {})
            assert not result.is_error, result.content[0].text
            return json.loads(result.content[0].text)

    try:
        report = asyncio.run(go())
        stderr.seek(0)
        trace = stderr.read().decode("utf-8", "replace")
    finally:
        stderr.close()

    # F4.2 beta.17: the 6 historical keys intact and in order; the binary
    # adds `files` at the end (additive) — normal text does not appear in it.
    assert list(report) == REPORT_FIELDS, f"unexpected shape: {list(report)}"
    files = report["files"]
    assert len(files) == 1 and files[0]["path"] == "00-resources/ejemplo.pdf"
    assert files[0]["status"] == "indexed" and isinstance(files[0]["ms"], int)
    assert "reason" not in files[0], "with no reason in an indexing: the key is omitted"
    assert (report["scanned"], report["indexed"], report["skipped"]) == (2, 2, 0)

    flat = " ".join(trace.split())  # the child's handler adjusts lines: content is compared
    assert "ejemplo.pdf" in flat, f"the binary document must be named on stderr:\n{trace}"
    assert re.search(r"document .*ejemplo\.pdf.*extracted in \d+ ms", flat), (
        # the gap between name and time is the handler's `progress.py:NN` column
        f"the document trace carries its extraction time:\n{trace}"
    )
    assert "nota.md" not in flat, f"markdown files are not traced one by one:\n{trace}"
    assert f"scanned={report['scanned']}" in flat, trace
    assert f"elapsed_ms={report['elapsed_ms']}" in flat, trace


def test_refresh_stdout_carries_only_the_json_report(tmp_path: Path, model_cache: Path) -> None:
    """Only the report JSON goes out over stdout: the log never touches the JSON-RPC channel."""
    vault, models_link = _vault_with_md_and_pdf(tmp_path, model_cache)
    proc = subprocess.run(
        [sys.executable, "-c", REFRESH_SCRIPT],
        env=server_env(vault, models_link),
        capture_output=True,
        text=True,
        timeout=600,
        check=False,
    )
    assert proc.returncode == 0, proc.stderr

    stdout_lines = [line for line in proc.stdout.splitlines() if line.strip()]
    assert len(stdout_lines) == 1, f"stdout must carry ONLY the report JSON: {stdout_lines}"
    assert list(json.loads(stdout_lines[0])) == REPORT_FIELDS
    assert "ejemplo.pdf" in proc.stderr, f"the trace lives on stderr:\n{proc.stderr}"


def test_locked_refresh_traces_the_lock_and_announces_no_documents(
    tmp_path: Path, model_cache: Path
) -> None:
    """Held lock ⇒ the trace says so and feigns no document progress."""
    vault, models_link = _vault_with_md_and_pdf(tmp_path, model_cache)
    lock_fd = flow_app._acquire_refresh_lock(vault)
    assert lock_fd is not None, "nobody held the lock: the acquire must succeed"
    stderr = tempfile.TemporaryFile()

    async def go() -> dict[str, object]:
        async with running_server(server_env(vault, models_link), errlog=stderr) as session:
            result = await session.call_tool("index_refresh", {})
            assert not result.is_error, result.content[0].text
            return json.loads(result.content[0].text)

    try:
        report = asyncio.run(go())
        stderr.seek(0)
        trace = stderr.read().decode("utf-8", "replace")
    finally:
        stderr.close()
        flow_app._release_refresh_lock(lock_fd)

    # Blocked: with no detail (F4.2 omits empty `files`) ⇒ the 6 historical keys.
    assert list(report) == REPORT_FIELDS[:-1]
    assert report["locked"] is True
    assert "lock held" in trace.lower(), f"the trace must declare the block:\n{trace}"
    assert "ejemplo.pdf" not in trace, f"with no update there is no document to announce:\n{trace}"
