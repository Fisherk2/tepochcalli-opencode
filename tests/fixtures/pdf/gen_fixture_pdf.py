"""Generates a minimal PDF by hand (no dependencies) — T7 fixture.

Classic PDF structure: header, objects (catalog, pages, page, 2 base-14 Type1
fonts, content stream with Tj operators), xref with real offsets and
trailer. 20pt title and 14pt sections in Helvetica-Bold so Docling's layout
model classifies them as Title/SectionHeader → ATX heading.

The filler prose is just enough for the extracted markdown to exceed the
chunk budget (1536 bytes, D11) and produce SEVERAL chunks — so the
test can assert a non-null `heading` in section chunks.

It also generates the ADVERSARIAL PDF **with a table** of the budget (T7):
`python gen_fixture_pdf.py tablas_t7.pdf --tabla` — title + heading +
caption “Tabla 1.” + 6×3 grid with ruled lines (`re`/`f`) and Helvetica
cells: the caption on top and the side rules are what Docling
(TableFormer) needs to emit a markdown table. `build_table_pdf()`
serializes with the SAME assembler as `build_pdf()` (real xref, latin-1).
"""

from __future__ import annotations

TITLE = "Tepochcalli Fixture Document"
SECTIONS: dict[str, tuple[str, ...]] = {
    "Metodo de prueba": (
        "Este documento PDF de una pagina sirve como fixture real de la ruta "
        "PDF del flow: Docling lo convierte a markdown conservando la "
        "jerarquia de headings, y los offsets de cita se miden sobre ese "
        "markdown extraido, nunca sobre el binario del PDF. La prosa es "
        "deliberadamente simple y continua para producir mas de un chunk de "
        "texto bajo el presupuesto de bytes del splitter canonico.",
        "Segundo apartado: la identidad F1 exige que el slice del markdown "
        "extraido reproduzca exactamente cada chunk citado, por lo que este "
        "bloque de prosa permite verificar solapes y cortes entre chunks de "
        "un documento con estructura de secciones bien definida.",
    ),
    "Resultados": (
        "Los chunks producidos citan la seccion que los contiene: el heading "
        "se deriva escaneando las lineas ATX previas al offset de inicio de "
        "cada chunk, con el mismo cursor incremental que para Markdown y txt.",
        "Tercer apartado: el parseo corre en CPU sin opciones GPU, dentro del "
        "alcance v1 que solo promete el texto embebido del PDF; el OCR "
        "completo queda fuera de scope y los PDFs grandes se excluyen del "
        "presupuesto del delta.",
    ),
    "Implicaciones": (
        "Cuarto apartado: el markdown extraido es el texto de referencia de "
        "los offsets de cita, por lo que la identidad F1 se cumple sobre la "
        "salida de Docling y no sobre los bytes del archivo PDF. Esta "
        "referencia unica es lo que permite re-parsear el documento en una "
        "backfill y obtener exactamente los mismos chunks citados.",
        "Quinto apartado: la memoizacion del parseo por contenido evita "
        "repetir el coste del layout model sobre un PDF inmutable, de modo "
        "que solo los documentos nuevos o modificados pagan el parseo completo.",
    ),
}


def _escape(text: str) -> str:
    return text.replace("\\", r"\\").replace("(", r"\(").replace(")", r"\)")


def _text_op(font: str, size: int, x: int, y: int, text: str) -> str:
    return f"BT /{font} {size} Tf {x} {y} Td ({_escape(text)}) Tj ET\n"


def _wrap(text: str, width: int = 78) -> list[str]:
    """Split into lines at word boundaries: cutting mid-word dirties Docling's merge."""
    lines: list[str] = []
    current = ""
    for word in text.split():
        if current and len(current) + 1 + len(word) > width:
            lines.append(current)
            current = word
        else:
            current = f"{current} {word}".lstrip()
    if current:
        lines.append(current)
    return lines


def _build_content() -> str:
    stream = _text_op("F1", 20, 54, 720, TITLE)
    stream += _text_op(
        "F2", 11, 54, 694, "Documento de prueba para la ruta PDF con Docling en CPU."
    )
    y = 660
    for heading, paragraphs in SECTIONS.items():
        stream += _text_op("F1", 14, 54, y, heading)
        y -= 24
        for paragraph in paragraphs:
            for line in _wrap(paragraph):
                stream += _text_op("F2", 11, 54, y, line)
                y -= 16
            y -= 10
        y -= 14
    return stream


TABLE_TITLE = "Tepochcalli Tabla Fixture"
"""Title of the adversarial PDF with a table (T7 budget fixture)."""

TABLE_HEADING = "Presupuestos de latencia"
"""Section heading of the PDF with a table."""

TABLE_CAPTION = "Tabla 1. Presupuestos por etapa de la busqueda en milisegundos."
"""Caption IMMEDIATELY ABOVE the grid — TableFormer's caption-matching anchor."""

TABLE_ROWS: tuple[tuple[str, str, str, str], ...] = (
    ("Etapa", "Presupuesto", "Medido", "Nota"),
    ("Embed p50", "120 ms", "directo", "MiniLM"),
    ("Embed p95", "120 ms", "directo", "frio+cpu"),
    ("Embed max", "120 ms", "directo", "1 frase"),
    ("ANN+FTS p50", "200 ms", "hibrido", "RRF K=60"),
    ("ANN+FTS p95", "200 ms", "hibrido", "prefiltro"),
    ("ANN+FTS max", "200 ms", "hibrido", "100k filas"),
    ("JSON p50", "30 ms", "serial", "ensamblado"),
    ("JSON p95", "30 ms", "serial", "truncado"),
    ("JSON max", "30 ms", "serial", "ensure_ascii"),
    ("IPC p50", "150 ms", "stdio", "por llamada"),
    ("IPC p95", "150 ms", "stdio", "margen"),
    ("Total", "500 ms", "criterio 3", "p95 < 500"),
)
"""13 rows × 4 columns — the grid Docling must detect as a markdown table.

Cells ≤18 characters (11pt Helvetica ≈ 6 px/char in 126 px columns) so the
table fits on the page and the emitted markdown exceeds the chunk
budget (≥2 chunks near 1536 bytes — the PDF fixture also exercises the D11
cap, not just the dense `.md` fixture).
"""

TABLE_TOP = 610.0
"""Top Y of the grid (anchor point of the lines and of the first row)."""

TABLE_ROW_H = 22.0
"""Row height in points."""

TABLE_COLS = (54.0, 180.0, 306.0, 432.0, 558.0)
"""Borders of the 4 columns: x0 (left edge), x1, x2, x3, x4 (right edge)."""


def _build_table_content() -> str:
    """Build the page content with title, heading, caption and a RULED grid.

    The grid lines (`re` + `f`, black) are what Docling's layout model
    and TableFormer use to detect the table in *ruling lines* mode;
    the caption on top covers *caption match* mode. Cells with short prose in
    Helvetica (F1 bold in the header, F2 in the body).
    """
    stream = _text_op("F1", 20, 54, 720, TABLE_TITLE)
    stream += _text_op(
        "F2", 11, 54, 694, "PDF adverso del presupuesto: una tabla rejillada de trece filas."
    )
    stream += _text_op("F1", 14, 54, 648, TABLE_HEADING)
    stream += _text_op("F2", 11, 54, 626, TABLE_CAPTION)

    bottom = TABLE_TOP - TABLE_ROW_H * len(TABLE_ROWS)
    stream += "0 0 0 rg\n"
    for row in range(len(TABLE_ROWS) + 1):  # 7 horizontal lines (top border + rows)
        y = TABLE_TOP - TABLE_ROW_H * row
        stream += f"54 {y - 1:.0f} 504 1 re f\n"
    for x in TABLE_COLS:  # 4 vertical lines (column borders)
        stream += f"{x:.0f} {bottom:.0f} 1 {TABLE_TOP - bottom:.0f} re f\n"
    for index, cells in enumerate(TABLE_ROWS):
        baseline = TABLE_TOP - TABLE_ROW_H * index - 15
        for column, text in enumerate(cells):
            font = "F1" if index == 0 else "F2"
            stream += _text_op(font, 11, TABLE_COLS[column] + 6, baseline, text)
    return stream


def _serialize(objects: list[bytes]) -> bytes:
    """Assembles numbered objects 1..N with a real xref table, trailer and EOF."""
    out = bytearray(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n")
    offsets = []
    for number, body in enumerate(objects, start=1):
        offsets.append(len(out))
        out += f"{number} 0 obj\n".encode() + body + b"\nendobj\n"
    xref_offset = len(out)
    out += f"xref\n0 {len(objects) + 1}\n".encode()
    out += b"0000000000 65535 f \n"
    for offset in offsets:
        out += f"{offset:010d} 00000 n \n".encode()
    out += (
        f"trailer\n<< /Size {len(objects) + 1} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n"
    ).encode()
    return bytes(out)


def _assemble_pdf(content: str) -> bytes:
    """Serialize the content stream to a 1-page PDF with a real xref (latin-1)."""
    encoded = content.encode("latin-1")
    return _serialize(
        [
            b"<< /Type /Catalog /Pages 2 0 R >>",
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] "
            b"/Resources << /Font << /F1 4 0 R /F2 5 0 R >> >> /Contents 6 0 R >>",
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold "
            b"/Encoding /WinAnsiEncoding >>",
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>",
            b"<< /Length "
            + str(len(encoded)).encode()
            + b" >>\nstream\n"
            + encoded
            + b"\nendstream",
        ]
    )


def _build_page_content(page: int, total: int) -> str:
    """Numbered page repeating the sections with a page marker in the text."""
    stream = _text_op("F1", 20, 54, 720, TITLE)
    stream += _text_op("F2", 11, 54, 694, f"Documento de {total} paginas: pagina {page}.")
    y = 660
    for heading, paragraphs in SECTIONS.items():
        stream += _text_op("F1", 14, 54, y, heading)
        y -= 24
        for paragraph in paragraphs:
            for line in _wrap(paragraph):
                stream += _text_op("F2", 11, 54, y, line)
                y -= 16
            y -= 10
        y -= 14
    stream += _text_op("F2", 11, 54, 60, f"Fin de la pagina {page} de {total}.")
    return stream


def _assemble_multipage(contents: list[str]) -> bytes:
    """Assembles N pages: catalog, page tree, 2 fonts and one page/content pair per sheet."""
    kids = " ".join(f"{5 + 2 * i} 0 R" for i in range(len(contents)))
    objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        f"<< /Type /Pages /Kids [{kids}] /Count {len(contents)} >>".encode(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>",
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>",
    ]
    for index, content in enumerate(contents):
        encoded = content.encode("latin-1")
        objects.append(
            f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] "
            f"/Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> "
            f"/Contents {6 + 2 * index} 0 R >>".encode()
        )
        objects.append(
            b"<< /Length "
            + str(len(encoded)).encode()
            + b" >>\nstream\n"
            + encoded
            + b"\nendstream"
        )
    return _serialize(objects)


def build_pdf() -> bytes:
    """Generate the fixture PDF (prose, 1 page) in bytes, ready to write."""
    return _assemble_pdf(_build_content())


def build_table_pdf() -> bytes:
    """Generate the ADVERSARIAL PDF with a gridded table (T7's `tablas_t7.pdf` fixture)."""
    return _assemble_pdf(_build_table_content())


def build_multipage_pdf(pages: int) -> bytes:
    """Generate a valid `pages`-page PDF with extractable text (documents bench).

    On demand, never a CI fixture: `bench_documents.py` uses it for the TD-2
    30-page case. `build_pdf()` (1 page) stays byte-for-byte intact.
    """
    if pages < 1:
        raise ValueError(f"pages debe ser >= 1, no {pages}")
    return _assemble_multipage([_build_page_content(i, pages) for i in range(1, pages + 1)])


if __name__ == "__main__":
    import sys

    destino = sys.argv[1] if len(sys.argv) > 1 else "fixture.pdf"
    pages = 1
    if "--pages" in sys.argv:
        pages = int(sys.argv[sys.argv.index("--pages") + 1])
    if "--tabla" in sys.argv:
        pdf = build_table_pdf()
    else:
        pdf = build_pdf() if pages == 1 else build_multipage_pdf(pages)
    with open(destino, "wb") as handle:
        handle.write(pdf)
    print(f"{destino}: {len(pdf)} bytes")
