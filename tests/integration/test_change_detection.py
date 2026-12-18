"""T5 e2e: editing the parser logic invalidates the file memo (D58/D60).

Sources of truth:

* tasks/todo.md → T5 AC (a)-(c): `extract_text`, `chunk_document` and the citation
helper deriving the chunk are decorated with `@coco.fn` (no `memo=True`) so that
their logic enters the fingerprint of the memoized `index_file`.
* tasks/plan.md §5.4 (D58/D60): a plain function is **invisible** to the memo; the
index goes stale silently when the parser is edited.
* Pin `cocoindex==1.0.25`: `_compute_logic_fingerprint` hashes the canonical AST
(`cocoindex/_internal/function.py:660-710`), each call to a
`SyncFunction` adds its fingerprint to the caller's context
(`function.py:845`) and the memo stores/validates those deps (`function.py:950`).

**Why two processes.** The real invalidation happens between deployments: the
old process registers the old logic's fingerprint and dies; the new one
registers the new one. Changing the live function INSIDE THE SAME process does not invalidate
(both fingerprints stay registered and the memo does not re-run the body), so
the test indexes with `v1` in a subprocess, lets it die and re-indexes the SAME
vault with `v2` in another subprocess: the stored dep is no longer registered ⇒ the
file is redone. The third pass, in the `v2` process, proves
idempotency (`indexed == 0`).
"""

from __future__ import annotations

import asyncio
import inspect
import json
import os
import subprocess
import sys
from pathlib import Path

from cocoindex._internal.function import SyncFunction
from model_cache import link_model_cache, offline_env, resolve_model_cache
from tepochcalli_flow import app as flow_app
from tepochcalli_flow import citation, parsers
from tepochcalli_flow.layout import DB_RELPATH, TABLE_NAME

_SCRIPT_HEADER = """
import dataclasses, json
import cocoindex as coco
from cocoindex._internal.function import SyncFunction
from tepochcalli_flow import app as flow_app
from tepochcalli_flow import app_chunks, parsers

for helper in (parsers.extract_text, parsers.chunk_document, parsers._to_document_chunk):
    assert isinstance(helper, SyncFunction), f"{helper!r} no está decorado con @coco.fn"

@coco.fn
def _extract(path, **_kwargs):
    return path.read_text(encoding="utf-8")__SUFFIX__

flow_app.extract_text = _extract
app_chunks.extract_text = _extract  # I6: el núcleo vive en app_chunks y resuelve ahí

def run(tag):
    report = flow_app.refresh_blocking()
    print(json.dumps({"tag": tag, "report": dataclasses.asdict(report)}), flush=True)

run(__FIRST_TAG__)
__EXTRA_RUN__
"""

NOTE = "# Nota\n\nProsa original que el parser trocea.\n"
SENTINEL_V2 = "SENTINEL_V2"


def test_parser_helpers_are_logic_tracked_coco_functions() -> None:
    """AC (a): parser, chunker and citation derivation are `SyncFunction`s (not plain helpers).

    `SyncFunction` is the class `@coco.fn` produces in `cocoindex==1.0.25`
    (`cocoindex/_internal/function.py:707`). A plain helper has NO
    fingerprint and editing it does not invalidate the memoized caller (D58).
    """
    for helper in (parsers.extract_text, parsers.chunk_document, parsers._to_document_chunk):
        assert isinstance(helper, SyncFunction), f"{helper!r} is not decorated with @coco.fn"


def test_index_file_extracts_via_the_decorated_helpers_as_async() -> None:
    """AC (b): the core uses `extract_text.as_async` (decorator thread), not `to_thread`.

    F5.3: extraction lives in `_extract_and_embed` (per-content core);
    the thin `index_file` layer only re-seals its payload.
    """
    source = inspect.getsource(flow_app._extract_and_embed)

    assert "extract_text.as_async(" in source
    assert "asyncio.to_thread(extract_text" not in source


def test_editing_the_parser_logic_invalidates_the_file_memo_and_reindexes(
    tmp_path: Path,
) -> None:
    """Same input, different logic across processes ⇒ re-indexed; same ⇒ memo hit."""
    vault = tmp_path / "vault"
    resources = vault / citation.RESOURCES_DIR
    resources.mkdir(parents=True)
    (resources / "nota.md").write_text(NOTE, encoding="utf-8")
    cache = resolve_model_cache()
    models_link = link_model_cache(vault, cache)

    first = _run_driver(vault, cache, models_link, suffix="", first_tag="v1", extra_run="")
    assert first.returncode == 0, f"first process failed:\n{first.stdout}\n{first.stderr}"
    v1 = _reports(first)
    assert (v1["v1"]["indexed"], v1["v1"]["scanned"]) == (1, 1)

    second = _run_driver(
        vault,
        cache,
        models_link,
        suffix=f' + "\\n\\n{SENTINEL_V2}\\n"',
        first_tag="v2",
        extra_run='run("v2-again")',
    )
    assert second.returncode == 0, f"second process failed:\n{second.stdout}\n{second.stderr}"
    reports = _reports(second)
    assert reports["v2"]["indexed"] == 1, (
        "changing the extractor logic between deployments must invalidate the memo (D58)"
    )
    assert reports["v2-again"]["indexed"] == 0, "same logic ⇒ memo hit (idempotency)"
    for report in (*v1.values(), *reports.values()):
        assert report["scanned"] == report["indexed"] + report["skipped"]

    rows = _read_rows(vault)
    assert rows
    assert all(SENTINEL_V2 in str(row["text"]) for row in rows), (
        "the index must reflect the NEW logic, not the memoized old one"
    )


def _run_driver(
    vault: Path,
    cache: Path,
    models_link: Path,
    *,
    suffix: str,
    first_tag: str,
    extra_run: str,
) -> subprocess.CompletedProcess[str]:
    """Indexes the vault with the indicated extractor variant, in its own subprocess."""
    script = (
        _SCRIPT_HEADER.replace("__SUFFIX__", suffix)
        .replace("__FIRST_TAG__", json.dumps(first_tag))
        .replace("__EXTRA_RUN__", extra_run)
    )
    env = {
        **os.environ,
        "TEPOCHCALLI_VAULT_ROOT": str(vault),
        "HF_HOME": str(models_link),
        "SENTENCE_TRANSFORMERS_HOME": str(models_link),
        **offline_env(cache),
    }
    env.pop("COCOINDEX_DB", None)
    return subprocess.run(
        [sys.executable, "-c", script],
        env=env,
        capture_output=True,
        text=True,
        timeout=600,
        check=False,
    )


def _reports(proc: subprocess.CompletedProcess[str]) -> dict[str, dict[str, object]]:
    """Parse the JSON reports emitted by the driver."""
    return {
        record["tag"]: record["report"]
        for line in proc.stdout.splitlines()
        if (stripped := line.strip()).startswith("{")
        for record in [json.loads(stripped)]
    }


def _read_rows(vault: Path) -> list[dict[str, object]]:
    """Read the complete `chunks` table from disk (read-only)."""
    import lancedb

    async def _go() -> list[dict[str, object]]:
        connection = await lancedb.connect_async(str(vault / DB_RELPATH))
        try:
            table = await connection.open_table(TABLE_NAME)
            arrow = await table.to_arrow()
            return arrow.to_pylist()
        finally:
            connection.close()

    return asyncio.run(_go())
