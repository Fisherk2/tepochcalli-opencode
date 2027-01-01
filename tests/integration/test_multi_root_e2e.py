"""T2 e2e: multi-root index with vault-relative `source_path` (ADR-010 §4.10).

Source of truth: `specs/spec-rag-engine.md` §Sources/§Target,
`specs/spec-vault-structure.md` §Index roots and ADR-010 §4.10:

* `refresh_blocking(directories=[...])` indexes N roots recursively.
* `source_path` is relative to the VAULT (`materiales/…`, `documentos/…`), not to the
requested root.
* The slice of the ORIGINAL file reproduces `text` (F1 identity) with the
new `source_path`.
* `RefreshReport.roots` is additive; `scanned == indexed + skipped`.

The update runs in a SUBPROCESS (cocoindex global environment, T9/T8 pattern);
the model cache stays outside the repo (`model_cache`, T11).
"""

from __future__ import annotations

import asyncio
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

from model_cache import link_model_cache, offline_env, resolve_model_cache
from support.mcp_server import running_server, server_env
from tepochcalli_flow import citation, parsers
from tepochcalli_flow.layout import DB_RELPATH

FIXTURE_PDF = Path(__file__).parents[1] / "fixtures" / "pdf" / "articulo_t7.pdf"
"""Real 1-page PDF with extractable text (fixture shared with T3/T11)."""

CLIMA = "# Clima\n\nLa aridez del altiplano condiciona el calendario agrícola.\n"
ARTICULO = "# Artículo\n\nTexto del artículo que vive bajo documentos/pdf.\n"
NOTA = "# Nota\n\nMaterial por omisión del vault.\n"

REFRESH_SCRIPT = """
import dataclasses, json
from tepochcalli_flow.app import refresh_blocking
report = refresh_blocking(directories=["materiales", "documentos"])
print(json.dumps(dataclasses.asdict(report)), flush=True)
"""


def test_custom_roots_are_indexed_recursively_with_vault_relative_citations(
    tmp_path: Path,
) -> None:
    """`materiales/1-geografia/clima.md` and `documentos/pdf/articulo.md` enter with their path."""
    vault = tmp_path / "vault"
    (vault / "materiales" / "1-geografia").mkdir(parents=True)
    (vault / "documentos" / "pdf").mkdir(parents=True)
    resources = vault / citation.RESOURCES_DIR
    resources.mkdir()
    (resources / "nota.md").write_text(NOTA, encoding="utf-8")
    (vault / "materiales" / "1-geografia" / "clima.md").write_text(CLIMA, encoding="utf-8")
    (vault / "documentos" / "pdf" / "articulo.md").write_text(ARTICULO, encoding="utf-8")

    cache = resolve_model_cache()
    models_link = link_model_cache(vault, cache)
    env = {
        **os.environ,
        "TEPOCHCALLI_VAULT_ROOT": str(vault),
        "HF_HOME": str(models_link),
        "SENTENCE_TRANSFORMERS_HOME": str(models_link),
        **offline_env(cache),
    }
    env.pop("COCOINDEX_DB", None)
    proc = subprocess.run(
        [sys.executable, "-c", REFRESH_SCRIPT],
        env=env,
        capture_output=True,
        text=True,
        timeout=600,
        check=False,
    )
    assert proc.returncode == 0, f"multi-root refresh failed:\n{proc.stdout}\n{proc.stderr}"
    report = json.loads(proc.stdout.strip().splitlines()[-1])

    assert report["roots"] == ["materiales", "documentos"]
    assert (report["scanned"], report["indexed"], report["skipped"]) == (2, 2, 0)
    assert report["scanned"] == report["indexed"] + report["skipped"]

    rows = _read_rows(vault)
    by_source = {str(row["source_path"]): row for row in rows}
    assert set(by_source) == {
        "materiales/1-geografia/clima.md",
        "documentos/pdf/articulo.md",
    }
    for source_path, row in by_source.items():
        document = (vault / source_path).read_text(encoding="utf-8")
        assert citation.verify_slice_identity(
            document,
            int(str(row["char_start"])),
            int(str(row["char_end"])),
            str(row["text"]),
        ), f"F1 identity broken in {source_path}"
        assert row["doc_kind"] == "md"


REFRESH_ROOTS_SCRIPT = """
import dataclasses, json
from tepochcalli_flow.app import refresh_blocking
print(json.dumps(dataclasses.asdict(refresh_blocking(directories={roots!r}))), flush=True)
"""


def _refresh_roots(vault: Path, roots: list[str]) -> tuple[dict[str, object], Path]:
    """Indexes `roots` in a subprocess and returns `(report, models symlink)`."""
    cache = resolve_model_cache()
    models_link = link_model_cache(vault, cache)
    env = {
        **os.environ,
        "TEPOCHCALLI_VAULT_ROOT": str(vault),
        "HF_HOME": str(models_link),
        "SENTENCE_TRANSFORMERS_HOME": str(models_link),
        **offline_env(cache),
    }
    env.pop("COCOINDEX_DB", None)
    proc = subprocess.run(
        [sys.executable, "-c", REFRESH_ROOTS_SCRIPT.format(roots=roots)],
        env=env,
        capture_output=True,
        text=True,
        timeout=600,
        check=False,
    )
    assert proc.returncode == 0, f"roots refresh failed:\n{proc.stdout}\n{proc.stderr}"
    return json.loads(proc.stdout.strip().splitlines()[-1]), models_link


def test_a_pdf_under_a_nested_root_is_cited_vault_relative_with_extract_offsets(
    tmp_path: Path,
) -> None:
    """`materiales/1-geografia/x.pdf`: vault-relative citation and extract slice.

    `offsets_ref="extract"` because the binary is not the citation space (D50).
    """
    vault = tmp_path / "vault"
    target = vault / "materiales" / "1-geografia"
    target.mkdir(parents=True)
    shutil.copy(FIXTURE_PDF, target / "x.pdf")

    report, models_link = _refresh_roots(vault, ["materiales"])
    assert report["roots"] == ["materiales"]

    rows = _read_rows(vault)
    by_source = {str(row["source_path"]): row for row in rows}
    assert set(by_source) == {"materiales/1-geografia/x.pdf"}
    row = by_source["materiales/1-geografia/x.pdf"]
    assert row["doc_kind"] == "pdf"
    assert citation.offsets_ref_for("pdf") == "extract"
    extracted = parsers.extract_text(vault / "materiales" / "1-geografia" / "x.pdf")
    assert citation.verify_slice_identity(
        extracted,
        int(str(row["char_start"])),
        int(str(row["char_end"])),
        str(row["text"]),
    ), "the extract slice reproduces the row's text"

    async def search() -> dict[str, object]:
        async with running_server(server_env(vault, models_link)) as session:
            result = await session.call_tool("search", {"query": "Tepochcalli Fixture Document"})
            assert not result.is_error, result.content[0].text
            return json.loads(result.content[0].text)

    payload = asyncio.run(search())
    results = payload["results"]
    assert isinstance(results, list) and results
    assert {str(item["source_path"]) for item in results} == {"materiales/1-geografia/x.pdf"}
    assert all(item["offsets_ref"] == "extract" for item in results)


def test_a_file_root_indexes_only_that_file(tmp_path: Path) -> None:
    """A root can be a single file: only the requested file enters (D46)."""
    vault = tmp_path / "vault"
    (vault / "materiales").mkdir(parents=True)
    (vault / "materiales" / "a.md").write_text("# A\n\nprosa.\n", encoding="utf-8")
    (vault / "materiales" / "b.md").write_text("# B\n\nprosa.\n", encoding="utf-8")

    report, _models = _refresh_roots(vault, ["materiales/a.md"])

    assert report["roots"] == ["materiales/a.md"]
    assert report["scanned"] == 1
    rows = _read_rows(vault)
    assert {str(row["source_path"]) for row in rows} == {"materiales/a.md"}


def test_overlapping_roots_count_each_file_once(tmp_path: Path) -> None:
    """Overlapping roots (`materiales` + `materiales/1-geografia`) count each file once."""
    vault = tmp_path / "vault"
    (vault / "materiales" / "1-geografia").mkdir(parents=True)
    (vault / "materiales" / "a.md").write_text("# A\n\nprosa.\n", encoding="utf-8")
    (vault / "materiales" / "1-geografia" / "b.md").write_text("# B\n\nprosa.\n", encoding="utf-8")

    report, _models = _refresh_roots(vault, ["materiales", "materiales/1-geografia"])

    assert report["scanned"] == 2, "each file counts once even if the roots overlap"
    rows = _read_rows(vault)
    assert {str(row["source_path"]) for row in rows} == {
        "materiales/a.md",
        "materiales/1-geografia/b.md",
    }


def _read_rows(vault: Path) -> list[dict[str, object]]:
    """Read the complete `chunks` table from disk (read-only)."""
    import lancedb

    async def _go() -> list[dict[str, object]]:
        connection = await lancedb.connect_async(str(vault / DB_RELPATH))
        try:
            table = await connection.open_table("chunks")
            arrow = await table.to_arrow()
            return arrow.to_pylist()
        finally:
            connection.close()

    return asyncio.run(_go())
