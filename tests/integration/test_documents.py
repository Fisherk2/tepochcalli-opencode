"""T3 e2e: documentos nativos con markitdown — indexado y skips tipados.

Fuentes de verdad:

* specs/spec-rag-engine.md §Ruta de documentos — `docx/pptx/xlsx/xls/pdf` se
  extraen con `markitdown` **en su forma original** (D49: sin convertir a `.md`
  antes); los offsets citan el texto extraído (`offsets_ref="extract"`).
* docs/adr/adr-011-*.md §4.3 (D54): todo documento binario pierde la jerarquía
  de headings ⇒ `heading` nulo aunque markitdown emita `#` para un `.docx`.
* tasks/todo.md → T3 AC (e): un extractor que falla no aborta el pase; el
  documento queda en `skipped` y NUNCA produce una fila vacía.

Los `.docx`/`.xlsx` se generan EN EL TEST: el `.xlsx` con `openpyxl` (extra de
markitdown) y el `.docx` con `zipfile` de la stdlib (el extra solo lee docx, no
escribe): no se añaden dependencias ni binarios al repo. El indexado corre en
subproceso (patrón T8/T9).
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
"""PDF sintético con una página SIN capa de texto."""

CORRUPT_BYTES = bytes(range(256)) * 4
"""Binario que ningún convertidor de markitdown puede decodificar."""

REFRESH_SCRIPT = """
import dataclasses, json, logging, sys
logging.basicConfig(stream=sys.stderr, level=logging.INFO)
from tepochcalli_flow.app import refresh_blocking
print(json.dumps(dataclasses.asdict(refresh_blocking())), flush=True)
"""


def _write_docx(path: Path, text: str = DOCX_TEXT) -> None:
    """Genera un `.docx` real con la stdlib (`zipfile`); el extra de markitdown solo lee."""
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
    """Genera un `.xlsx` real con una tabla mínima (openpyxl)."""
    workbook = Workbook()
    sheet = workbook.active
    assert sheet is not None
    sheet.append(list(XLSX_CELLS[:2]))
    sheet.append(list(XLSX_CELLS[2:]))
    workbook.save(path)


@pytest.fixture(scope="module")
def indexed_documents(tmp_path_factory: pytest.TempPathFactory) -> Path:
    """Vault con `.md` + `.docx` + `.xlsx` indexado en subproceso (una sola corrida)."""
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
    """Binarios tal cual: `doc_kind` propio, heading del escáner (F3.1), slice del extracto."""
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
            ), f"identidad F1 rota en {source_path}"

    # F3.1: el Heading1 del docx sintético llega como ATX al extracto y el
    # escáner lo deriva; el `.xlsx` de markitdown abre con `## Sheet` (ATX
    # real) y cocoindex 1.4.0 hace empezar el chunk en esa línea ⇒ se cita.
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
    """Corrupto y sin capa de texto: `skipped`, sin filas, el `.md` sano sí indexa."""
    vault = tmp_path / "vault"
    resources = vault / citation.RESOURCES_DIR
    resources.mkdir(parents=True)
    (resources / "sana.md").write_text("# Sana\n\nprosa.\n", encoding="utf-8")
    (resources / "escaneado.pdf").write_bytes(BLANK_PDF)
    (resources / "corrupto.pdf").write_bytes(CORRUPT_BYTES)

    proc = _refresh(vault)

    assert proc.returncode == 0, f"el pase abortó por un documento:\n{proc.stderr}"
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
    """F4.2 beta.17: `files` = binarios + problemas; el texto normal nunca aparece.

    Pasada 1: `.md` nuevo (fuera), `.docx` nuevo (`indexed`), PDF corrupto y PDF
    sin capa de texto (`error`). Pasada 2: el `.docx` omitido por memo aparece
    `skipped`/`unchanged`; los errores se reintentan y vuelven a aparecer.
    """
    vault = tmp_path / "vault"
    resources = vault / citation.RESOURCES_DIR
    resources.mkdir(parents=True)
    (resources / "sana.md").write_text("# Sana\n\nprosa.\n", encoding="utf-8")
    _write_docx(resources / "informe.docx")
    (resources / "escaneado.pdf").write_bytes(BLANK_PDF)
    (resources / "corrupto.pdf").write_bytes(CORRUPT_BYTES)

    first = _refresh(vault)
    assert first.returncode == 0, f"la pasada 1 abortó:\n{first.stderr}"
    report1 = json.loads(first.stdout.strip().splitlines()[-1])
    assert (report1["scanned"], report1["indexed"], report1["skipped"]) == (4, 2, 2)
    assert report1["scanned"] == report1["indexed"] + report1["skipped"]
    by_path1 = {entry["path"]: entry for entry in report1["files"]}
    assert set(by_path1) == {
        "00-resources/corrupto.pdf",
        "00-resources/escaneado.pdf",
        "00-resources/informe.docx",
    }, "el .md sano indexado NO se lista; binarios y errores sí"
    assert by_path1["00-resources/informe.docx"]["status"] == "indexed"
    assert by_path1["00-resources/informe.docx"]["ms"] >= 0
    assert by_path1["00-resources/informe.docx"].get("reason") is None
    for broken in ("00-resources/corrupto.pdf", "00-resources/escaneado.pdf"):
        assert by_path1[broken]["status"] == "error", broken
        assert by_path1[broken]["reason"] == "extraction_failed", broken

    second = _refresh(vault)
    assert second.returncode == 0, f"la pasada 2 abortó:\n{second.stderr}"
    report2 = json.loads(second.stdout.strip().splitlines()[-1])
    assert (report2["scanned"], report2["indexed"], report2["skipped"]) == (4, 0, 4)
    by_path2 = {entry["path"]: entry for entry in report2["files"]}
    assert by_path2["00-resources/informe.docx"]["status"] == "skipped"
    assert by_path2["00-resources/informe.docx"]["reason"] == "unchanged"
    assert "00-resources/sana.md" not in by_path2, "el texto sin cambios NO se lista"
    assert by_path2["00-resources/corrupto.pdf"]["status"] == "error"


def test_content_memo_rename_same_bytes_skips_reparse_and_reseals_path(
    tmp_path: Path,
) -> None:
    """F5.3 beta.17: renombrar = hit del núcleo memoizado por contenido.

    Pasada 1 indexa el `.docx` (con traza de extracción). Renombrado a otro
    nombre con los MISMOS bytes, la pasada 2 no re-extrae (sin traza de
    extracción del documento: el núcleo —extracción+embed— hitó por hash),
    pero las filas quedan bajo la ruta NUEVA y ninguna bajo la vieja.
    Cambiar el contenido con la misma ruta sí re-extrae y reindexa.
    """
    vault = tmp_path / "vault"
    resources = vault / citation.RESOURCES_DIR
    resources.mkdir(parents=True)
    _write_docx(resources / "informe.docx")

    first = _refresh(vault)
    assert first.returncode == 0, f"la pasada 1 abortó:\n{first.stderr}"
    assert "informe.docx" in first.stderr, "la 1ª pasada sí extrae el documento"
    rows1 = _read_rows(vault)
    assert {str(r["source_path"]) for r in rows1} == {"00-resources/informe.docx"}

    (resources / "informe.docx").rename(resources / "renombrado.docx")
    second = _refresh(vault)
    assert second.returncode == 0, f"la pasada 2 abortó:\n{second.stderr}"
    assert "renombrado.docx" not in second.stderr, (
        "hit por contenido: la 2ª pasada NO re-extrae el binario renombrado"
    )
    rows2 = _read_rows(vault)
    assert {str(r["source_path"]) for r in rows2} == {"00-resources/renombrado.docx"}, (
        "las filas se re-sellan con la ruta nueva; ninguna cita la vieja"
    )

    _write_docx(resources / "renombrado.docx")  # reescrito (zip nuevo): contenido nuevo
    third = _refresh(vault)
    assert third.returncode == 0, f"la pasada 3 abortó:\n{third.stderr}"
    _write_docx(resources / "renombrado.docx", text="Texto distinto tras el cambio de contenido.")
    fourth = _refresh(vault)
    assert fourth.returncode == 0, f"la pasada 4 abortó:\n{fourth.stderr}"
    assert "renombrado.docx" in fourth.stderr, "contenido nuevo ⇒ re-extrae y reindexa"
    rows4 = _read_rows(vault)
    assert {str(r["source_path"]) for r in rows4} == {"00-resources/renombrado.docx"}
    assert any("Texto distinto tras el cambio" in str(r["text"]) for r in rows4), (
        "las filas llevan el texto del contenido nuevo"
    )


def test_sha256_file_beta17_streams_and_matches_hashlib(tmp_path: Path) -> None:
    """El hash de contenido es sha256 completo del fichero (streaming por trozos)."""
    from tepochcalli_flow.app import _sha256_file

    data = (b"patron-1234" * 40_000) + b"cola"  # > 256 KiB: varios trozos
    target = tmp_path / "grande.bin"
    target.write_bytes(data)

    import hashlib

    assert _sha256_file(target) == hashlib.sha256(data).hexdigest()


def test_files_detail_includes_silent_skips_from_the_shadow_walk(
    tmp_path: Path,
) -> None:
    """Minor: los skips silenciosos (symlink roto) aparecen en `files` con su token."""
    vault = tmp_path / "vault"
    resources = vault / citation.RESOURCES_DIR
    resources.mkdir(parents=True)
    (resources / "sana.md").write_text("# Sana\n\nprosa.\n", encoding="utf-8")
    try:
        (resources / "roto.md").symlink_to(resources / "no_existe.md")
    except (OSError, NotImplementedError) as exc:  # pragma: no cover - FS sin symlinks
        pytest.skip(f"el filesystem no soporta symlinks: {exc}")

    proc = _refresh(vault)

    assert proc.returncode == 0, f"el pase abortó:\n{proc.stderr}"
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
    """I2: mismos bytes `.docx`→`.md` NO hitan el payload docx (clave con sufijo).

    Si reutilizara, las filas quedarían con `doc_kind="docx"` bajo la ruta
    `.md`; correcto es re-extraer como texto (falla UTF-8 del zip) y no
    dejar fila alguna con el payload equivocado.
    """
    vault = tmp_path / "vault"
    resources = vault / citation.RESOURCES_DIR
    resources.mkdir(parents=True)
    _write_docx(resources / "informe.docx")

    first = _refresh(vault)
    assert first.returncode == 0, f"la pasada 1 abortó:\n{first.stderr}"
    assert _read_rows(vault), "la 1ª pasada indexa el docx"

    (resources / "informe.docx").rename(resources / "informe.md")
    second = _refresh(vault)
    assert second.returncode == 0, f"la pasada 2 abortó:\n{second.stderr}"
    report = json.loads(second.stdout.strip().splitlines()[-1])
    assert _read_rows(vault) == [], "sin filas del payload docx reciclado bajo .md"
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
    """PDF sintético denso (>1M glifos, 120 págs.) con ensamblador mínimo stdlib.

    Regresión beta.20: con el default de `markitdown==0.1.10`
    (`max_total_chars=2M` contando dos pasadas) la extracción por la ruta real
    `parsers.extract_text` fallaba con `PDF total character limit exceeded`;
    con `PdfLimits(max_total_chars=20_000_000)` del payload extrae >1M chars.
    Generador derivado de la reproducción de campo (sin dependencias nuevas).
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
    """Ruta real `parsers.extract_text`: >1M chars sin `ExtractionError` (beta.20)."""
    pdf = tmp_path / "libro-denso.pdf"
    _write_dense_pdf(pdf)

    text = parsers.extract_text(pdf)

    assert len(text) > 1_000_000


def _refresh(vault: Path) -> subprocess.CompletedProcess[str]:
    """Ejecuta `refresh_blocking()` en subproceso con el vault y el cache de modelo dados."""
    cache = resolve_model_cache()
    models_link = vault / ".tepochcalli" / "models"
    if not models_link.exists():  # una 2ª pasada sobre el mismo vault no re-enlaza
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
    """Lee la tabla `chunks` completa desde disco (solo lectura)."""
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
