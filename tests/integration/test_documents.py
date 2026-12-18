"""T3 e2e: native documents with markitdown — indexing and typed skips.

Sources of truth:

* specs/spec-rag-engine.md §Document route — `docx/pptx/xlsx/xls/pdf` are
extracted with `markitdown` **in their original form** (D49: without converting to `.md`
first); offsets cite the extracted text (`offsets_ref="extract"`).
* docs/adr/adr-011-*.md §4.3 (D54): every binary document loses the heading
hierarchy ⇒ null `heading` even if markitdown emits `#` for a `.docx`.
* tasks/todo.md → T3 AC (e): a failing extractor does not abort the pass; the
document lands in `skipped` and NEVER produces an empty row.

The `.docx`/`.xlsx` are generated IN THE TEST: the `.xlsx` with `openpyxl` (markitdown
extra) and the `.docx` with stdlib `zipfile` (the extra only reads docx, does not
write): no dependencies or binaries are added to the repo. Indexing runs in
a subprocess (T8/T9 pattern).
"""

from __future__ import annotations

import asyncio
import json
import os
import subprocess
import sys
import zipfile
from pathlib import Path

import pytest
from model_cache import link_model_cache, offline_env, resolve_model_cache
from openpyxl import Workbook
from support.mcp_server import index_vault
from tepochcalli_flow import app as flow_app
from tepochcalli_flow import citation, parsers
from tepochcalli_flow.layout import DB_RELPATH, TABLE_NAME

DOCX_TEXT = "Cuerpo del informe docx con texto citable."
XLSX_CELLS = ("Nombre", "Valor", "cita", "42")

BLANK_PDF = (
    b"%PDF-1.4\n"
    b"1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n"
    b"2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n"
    b"3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]>>endobj\n"
    b"xref\n"
    b"0 4\n"
    b"0000000000 65535 f\x20\n"
    b"0000000009 00000 n\x20\n"
    b"0000000052 00000 n\x20\n"
    b"0000000101 00000 n\x20\n"
    b"trailer<</Size 4/Root 1 0 R>>\n"
    b"startxref\n"
    b"160\n"
    b"%%EOF\n"
)
"""Synthetic PDF with one page WITHOUT a text layer."""

CORRUPT_BYTES = bytes(range(256)) * 4
"""Binary no markitdown converter can decode."""

REFRESH_SCRIPT = """
import dataclasses, json, logging, sys
logging.basicConfig(stream=sys.stderr, level=logging.INFO)
from tepochcalli_flow.app import refresh_blocking
print(json.dumps(dataclasses.asdict(refresh_blocking())), flush=True)
"""


def _write_docx(path: Path, text: str = DOCX_TEXT) -> None:
    """Generate a real `.docx` with the stdlib (`zipfile`); markitdown's extra only reads."""
    content_types = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
        '<Default Extension="rels" ContentType="application/'
        'vnd.openxmlformats-package.relationships+xml"/>'
        '<Default Extension="xml" ContentType="application/xml"/>'
        '<Override PartName="/word/document.xml" ContentType="application/'
        'vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>'
        "</Types>"
    )
    rels = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
        '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/'
        '2006/relationships/officeDocument" Target="word/document.xml"/>'
        "</Relationships>"
    )
    document = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">'
        '<w:body><w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr>'
        "<w:r><w:t>Titulo Docx</w:t></w:r></w:p>"
        f"<w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:body></w:document>"
    )
    with zipfile.ZipFile(path, "w") as archive:
        archive.writestr("[Content_Types].xml", content_types)
        archive.writestr("_rels/.rels", rels)
        archive.writestr("word/document.xml", document)


def _write_xlsx(path: Path) -> None:
    """Generate a real `.xlsx` with a minimal table (openpyxl)."""
    workbook = Workbook()
    sheet = workbook.active
    assert sheet is not None
    sheet.append(list(XLSX_CELLS[:2]))
    sheet.append(list(XLSX_CELLS[2:]))
    workbook.save(path)


@pytest.fixture(scope="module")
def indexed_documents(tmp_path_factory: pytest.TempPathFactory) -> Path:
    """Vault with `.md` + `.docx` + `.xlsx` indexed in a subprocess (single run)."""
    vault = tmp_path_factory.mktemp("vault-t3-docs")
    resources = vault / citation.RESOURCES_DIR
    resources.mkdir()
    (resources / "nota.md").write_text("# Nota\n\nProsa markdown citable.\n", encoding="utf-8")
    _write_docx(resources / "informe.docx", text=(DOCX_TEXT + " ") * 80)
    _write_xlsx(resources / "hoja.xlsx")
    index_vault(vault)
    return vault


def test_docx_and_xlsx_are_indexed_from_the_original_with_extract_offsets(
    indexed_documents: Path,
) -> None:
    """Binaries as-is: own `doc_kind`, scanner heading (F3.1), extract slice."""
    rows = _read_rows(indexed_documents)
    by_source = {str(row["source_path"]): row for row in rows}

    assert set(by_source) == {
        "00-resources/nota.md",
        "00-resources/informe.docx",
        "00-resources/hoja.xlsx",
    }

    for source_path, expected_kind in (
        ("00-resources/informe.docx", "docx"),
        ("00-resources/hoja.xlsx", "xlsx"),
    ):
        rows_of = [row for row in rows if row["source_path"] == source_path]
        assert rows_of
        extracted = parsers.extract_text(indexed_documents / source_path)
        for row in rows_of:
            assert row["doc_kind"] == expected_kind
            assert citation.offsets_ref_for(expected_kind) == "extract"
            assert citation.verify_slice_identity(
                extracted,
                int(str(row["char_start"])),
                int(str(row["char_end"])),
                str(row["text"]),
            ), f"F1 identity broken in {source_path}"

    # F3.1: the synthetic docx's Heading1 arrives as ATX in the extract and the
    # scanner derives it; markitdown's `.xlsx` opens with `## Sheet` (real ATX
    # and cocoindex 1.4.0 makes the chunk start at that line ⇒ it is cited.
    assert any(
        row["heading"] == "Titulo Docx"
        for row in rows
        if row["source_path"] == "00-resources/informe.docx"
    )
    assert all(
        row["heading"] == "Sheet" for row in rows if row["source_path"] == "00-resources/hoja.xlsx"
    )

    docx_text = parsers.extract_text(indexed_documents / "00-resources/informe.docx")
    assert DOCX_TEXT in docx_text
    xlsx_text = parsers.extract_text(indexed_documents / "00-resources/hoja.xlsx")
    assert all(cell in xlsx_text for cell in XLSX_CELLS)


def test_extraction_failures_are_skipped_without_rows_and_do_not_abort_the_pass(
    tmp_path: Path,
) -> None:
    """Corrupt and text-layerless: `skipped`, no rows, the healthy `.md` does index."""
    vault = tmp_path / "vault"
    resources = vault / citation.RESOURCES_DIR
    resources.mkdir(parents=True)
    (resources / "sana.md").write_text("# Sana\n\nprosa.\n", encoding="utf-8")
    (resources / "escaneado.pdf").write_bytes(BLANK_PDF)
    (resources / "corrupto.pdf").write_bytes(CORRUPT_BYTES)

    proc = _refresh(vault)

    assert proc.returncode == 0, f"the pass aborted over a document:\n{proc.stderr}"
    report = json.loads(proc.stdout.strip().splitlines()[-1])
    assert (report["scanned"], report["indexed"], report["skipped"]) == (3, 1, 2)
    assert report["scanned"] == report["indexed"] + report["skipped"]

    rows = _read_rows(vault)
    assert {str(row["source_path"]) for row in rows} == {"00-resources/sana.md"}
    assert "extraction_failed" in proc.stderr
    assert "escaneado.pdf" in proc.stderr and "sin capa de texto" in proc.stderr
    assert "corrupto.pdf" in proc.stderr and "corrupto" in proc.stderr


def test_files_detail_lists_only_binaries_and_problems_across_two_passes(
    tmp_path: Path,
) -> None:
    """F4.2 beta.17: `files` = binaries + problems; normal text never appears.

    Pass 1: new `.md` (out), new `.docx` (`indexed`), corrupt PDF and PDF
    with no text layer (`error`). Pass 2: the memo-skipped `.docx` appears
    `skipped`/`unchanged`; errors are retried and reappear.
    """
    vault = tmp_path / "vault"
    resources = vault / citation.RESOURCES_DIR
    resources.mkdir(parents=True)
    (resources / "sana.md").write_text("# Sana\n\nprosa.\n", encoding="utf-8")
    _write_docx(resources / "informe.docx")
    (resources / "escaneado.pdf").write_bytes(BLANK_PDF)
    (resources / "corrupto.pdf").write_bytes(CORRUPT_BYTES)

    first = _refresh(vault)
    assert first.returncode == 0, f"pass 1 aborted:\n{first.stderr}"
    report1 = json.loads(first.stdout.strip().splitlines()[-1])
    assert (report1["scanned"], report1["indexed"], report1["skipped"]) == (4, 2, 2)
    assert report1["scanned"] == report1["indexed"] + report1["skipped"]
    by_path1 = {entry["path"]: entry for entry in report1["files"]}
    assert set(by_path1) == {
        "00-resources/corrupto.pdf",
        "00-resources/escaneado.pdf",
        "00-resources/informe.docx",
    }, "the healthy indexed .md is NOT listed; binaries and errors are"
    assert by_path1["00-resources/informe.docx"]["status"] == "indexed"
    assert by_path1["00-resources/informe.docx"]["ms"] >= 0
    assert by_path1["00-resources/informe.docx"].get("reason") is None
    for broken in ("00-resources/corrupto.pdf", "00-resources/escaneado.pdf"):
        assert by_path1[broken]["status"] == "error", broken
        assert by_path1[broken]["reason"] == "extraction_failed", broken

    second = _refresh(vault)
    assert second.returncode == 0, f"pass 2 aborted:\n{second.stderr}"
    report2 = json.loads(second.stdout.strip().splitlines()[-1])
    assert (report2["scanned"], report2["indexed"], report2["skipped"]) == (4, 0, 4)
    by_path2 = {entry["path"]: entry for entry in report2["files"]}
    assert by_path2["00-resources/informe.docx"]["status"] == "skipped"
    assert by_path2["00-resources/informe.docx"]["reason"] == "unchanged"
    assert "00-resources/sana.md" not in by_path2, "unchanged text is NOT listed"
    assert by_path2["00-resources/corrupto.pdf"]["status"] == "error"


def test_content_memo_rename_same_bytes_skips_reparse_and_reseals_path(
    tmp_path: Path,
) -> None:
    """F5.3 beta.17: renaming = hit of the content-memoized core.

    Pass 1 indexes the `.docx` (with extraction trace). Renamed to another
    name with the SAME bytes, pass 2 does not re-extract (no extraction trace
    of the document: the core —extraction+embed— hit by hash),
    but rows land under the NEW path and none under the old one.
    Changing the content at the same path does re-extract and re-index.
    """
    vault = tmp_path / "vault"
    resources = vault / citation.RESOURCES_DIR
    resources.mkdir(parents=True)
    _write_docx(resources / "informe.docx")

    first = _refresh(vault)
    assert first.returncode == 0, f"pass 1 aborted:\n{first.stderr}"
    assert "informe.docx" in first.stderr, "pass 1 does extract the document"
    rows1 = _read_rows(vault)
    assert {str(r["source_path"]) for r in rows1} == {"00-resources/informe.docx"}

    (resources / "informe.docx").rename(resources / "renombrado.docx")
    second = _refresh(vault)
    assert second.returncode == 0, f"pass 2 aborted:\n{second.stderr}"
    assert "renombrado.docx" not in second.stderr, (
        "content hit: pass 2 does NOT re-extract the renamed binary"
    )
    rows2 = _read_rows(vault)
    assert {str(r["source_path"]) for r in rows2} == {"00-resources/renombrado.docx"}, (
        "rows are re-sealed with the new path; none cites the old one"
    )

    _write_docx(resources / "renombrado.docx")  # rewritten (new zip): new content
    third = _refresh(vault)
    assert third.returncode == 0, f"pass 3 aborted:\n{third.stderr}"
    _write_docx(resources / "renombrado.docx", text="Texto distinto tras el cambio de contenido.")
    fourth = _refresh(vault)
    assert fourth.returncode == 0, f"pass 4 aborted:\n{fourth.stderr}"
    assert "renombrado.docx" in fourth.stderr, "new content ⇒ re-extracts and re-indexes"
    rows4 = _read_rows(vault)
    assert {str(r["source_path"]) for r in rows4} == {"00-resources/renombrado.docx"}
    assert any("Texto distinto tras el cambio" in str(r["text"]) for r in rows4), (
        "rows carry the new content's text"
    )


def test_sha256_file_beta17_streams_and_matches_hashlib(tmp_path: Path) -> None:
    """The content hash is the file's full sha256 (chunked streaming)."""
    from tepochcalli_flow.app import _sha256_file

    data = (b"patron-1234" * 40_000) + b"cola"  # > 256 KiB: several chunks
    target = tmp_path / "grande.bin"
    target.write_bytes(data)

    import hashlib

    assert _sha256_file(target) == hashlib.sha256(data).hexdigest()


def test_files_detail_includes_silent_skips_from_the_shadow_walk(
    tmp_path: Path,
) -> None:
    """Minor: silent skips (broken symlink) appear in `files` with their token."""
    vault = tmp_path / "vault"
    resources = vault / citation.RESOURCES_DIR
    resources.mkdir(parents=True)
    (resources / "sana.md").write_text("# Sana\n\nprosa.\n", encoding="utf-8")
    try:
        (resources / "roto.md").symlink_to(resources / "no_existe.md")
    except (OSError, NotImplementedError) as exc:  # pragma: no cover - FS with no symlinks
        pytest.skip(f"el filesystem no soporta symlinks: {exc}")

    proc = _refresh(vault)

    assert proc.returncode == 0, f"the pass aborted:\n{proc.stderr}"
    report = json.loads(proc.stdout.strip().splitlines()[-1])
    assert (report["scanned"], report["indexed"], report["skipped"]) == (2, 1, 1)
    (entry,) = report["files"]
    entry_ms = entry.pop("ms")
    assert isinstance(entry_ms, int) and entry_ms >= 0
    assert entry == {
        "path": "00-resources/roto.md",
        "status": "skipped",
        "reason": "broken_symlink",
        "cause": None,
        "size_bytes": None,
        "limit_bytes": None,
        "limit_kind": None,
        "limit_chars": None,
    }


def test_content_memo_suffix_change_does_not_reuse_the_wrong_payload(
    tmp_path: Path,
) -> None:
    """I2: same `.docx`→`.md` bytes do NOT hit the docx payload (suffix in the key).

    If they hit, rows would keep `doc_kind="docx"` under the `.md`
    path; correct is to re-extract as text (zip UTF-8 failure) and leave
    no row with the wrong payload.
    """
    vault = tmp_path / "vault"
    resources = vault / citation.RESOURCES_DIR
    resources.mkdir(parents=True)
    _write_docx(resources / "informe.docx")

    first = _refresh(vault)
    assert first.returncode == 0, f"pass 1 aborted:\n{first.stderr}"
    assert _read_rows(vault), "pass 1 indexes the docx"

    (resources / "informe.docx").rename(resources / "informe.md")
    second = _refresh(vault)
    assert second.returncode == 0, f"pass 2 aborted:\n{second.stderr}"
    report = json.loads(second.stdout.strip().splitlines()[-1])
    assert _read_rows(vault) == [], "no rows from the recycled docx payload under .md"
    (entry,) = report["files"]
    entry_ms = entry.pop("ms")
    assert isinstance(entry_ms, int) and entry_ms > 0
    assert entry == {
        "path": "00-resources/informe.md",
        "status": "error",
        "reason": "extraction_failed",
        "cause": None,
        "size_bytes": None,
        "limit_bytes": None,
        "limit_kind": None,
        "limit_chars": None,
    }


def _write_dense_pdf(path: Path, pages: int = 120) -> None:
    """Dense synthetic PDF (>1M glyphs, 120 pages) with a minimal stdlib assembler.

    beta.20 regression: with the `markitdown==0.1.10` default
    (`max_total_chars=2M` counting two passes) extraction via the real route
    `parsers.extract_text` failed with `PDF total character limit exceeded`;
    with the payload's `PdfLimits(max_total_chars=20_000_000)` it extracts >1M chars.
    Generator derived from the field reproduction (no new dependencies).
    """
    line = (
        "El zorro marron rapido salta sobre el perro perezoso en el laboratorio "
        "sintetico de reproduccion con texto denso repetido para superar el limite. "
    )

    def escape(text: str) -> str:
        return text.replace("\\", r"\\").replace("(", r"\(").replace(")", r"\)")

    kids = " ".join(f"{5 + 2 * i} 0 R" for i in range(pages))
    objects: list[bytes] = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        f"<< /Type /Pages /Kids [{kids}] /Count {pages} >>".encode(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>",
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>",
    ]
    for page in range(1, pages + 1):
        ops: list[str] = []
        y = 760
        for i in range(68):
            text = (f"Pag {page} linea {i}: " + line * 2)[:150]
            ops.append(f"BT /F1 8 Tf 36 {y} Td ({escape(text)}) Tj ET")
            y -= 10
        encoded = ("\n".join(ops) + "\n").encode("latin-1")
        objects.append(
            f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] "
            f"/Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> "
            f"/Contents {6 + 2 * (page - 1)} 0 R >>".encode()
        )
        objects.append(
            b"<< /Length "
            + str(len(encoded)).encode()
            + b" >>\nstream\n"
            + encoded
            + b"\nendstream"
        )
    out = bytearray(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n")
    offsets: list[int] = []
    for number, body in enumerate(objects, start=1):
        offsets.append(len(out))
        out += f"{number} 0 obj\n".encode() + body + b"\nendobj\n"
    xref = len(out)
    out += f"xref\n0 {len(objects) + 1}\n".encode() + b"0000000000 65535 f \n"
    for off in offsets:
        out += f"{off:010d} 00000 n \n".encode()
    out += (
        f"trailer\n<< /Size {len(objects) + 1} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"
    ).encode()
    path.write_bytes(bytes(out))


def test_dense_pdf_over_one_million_glyphs_extracts_via_real_route(tmp_path: Path) -> None:
    """Real route `parsers.extract_text`: >1M chars with no `ExtractionError` (beta.20)."""
    pdf = tmp_path / "libro-denso.pdf"
    _write_dense_pdf(pdf)

    text = parsers.extract_text(pdf)

    assert len(text) > 1_000_000


def _refresh(vault: Path) -> subprocess.CompletedProcess[str]:
    """Run `refresh_blocking()` in a subprocess with the given vault and model cache."""
    cache = resolve_model_cache()
    models_link = vault / ".tepochcalli" / "models"
    if not models_link.exists():  # a 2nd pass over the same vault does not re-link
        models_link = link_model_cache(vault, cache)
    env = {
        **os.environ,
        flow_app.VAULT_ROOT_ENV: str(vault),
        "HF_HOME": str(models_link),
        "SENTENCE_TRANSFORMERS_HOME": str(models_link),
        **offline_env(cache),
    }
    env.pop("COCOINDEX_DB", None)
    return subprocess.run(
        [sys.executable, "-c", REFRESH_SCRIPT],
        env=env,
        capture_output=True,
        text=True,
        timeout=600,
        check=False,
    )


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
