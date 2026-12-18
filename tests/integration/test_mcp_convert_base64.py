"""T10 integration: a base64 `.docx` produces the SAME `.md` as `convert_document`.

Sources of truth:

* tasks/todo.md T10 — integration with a real `.docx` in base64 ⇒ `.md`
equivalent to T9's (same text; same summary except `source_uri`/
`written_to`).
* docs/adr/adr-009-conversor-resumen-sin-cuerpo.md §D38 (type hint) and §D36
(same 5-key summary).

The `.docx` is generated with stdlib `zipfile` (same as
`tests/integration/test_documents.py`): no new binaries nor dependencies.
`convert_document` runs with `convert_local` (path) and `convert_base64` with
`convert_bytes` (`BytesIO` + `StreamInfo`): the equivalence proves the type
hint picks the SAME extractor as the file extension.
"""

from __future__ import annotations

import asyncio
import base64
import hashlib
import io
import zipfile
from pathlib import Path

from tepochcalli_mcp.convert import convert_bytes, convert_local
from tepochcalli_mcp.tools import convert_base64 as base64_handler
from tepochcalli_mcp.tools import convert_document as document_handler

DOCX_TEXT = "Cuerpo del informe docx con texto citable."
"""Recognizable text the generated `.docx` must contribute to the Markdown."""


async def _convert_bytes_async(
    data: bytes, *, filename: str | None, extension: str, source_uri: str
) -> str:
    """Adapter to the async seam (F2.3): the real converter, run in a thread."""
    return await asyncio.to_thread(
        convert_bytes, data, filename=filename, extension=extension, source_uri=source_uri
    )


async def _convert_local_async(
    path: Path, *, source_uri: str, extension_hint: str | None = None
) -> str:
    """Adapter to the async seam (F2.3): the real converter, run in a thread."""
    return await asyncio.to_thread(
        convert_local, path, source_uri=source_uri, extension_hint=extension_hint
    )


def _docx_bytes() -> bytes:
    """Generate a real in-memory `.docx` with the stdlib (`zipfile`)."""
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
        f"<w:p><w:r><w:t>{DOCX_TEXT}</w:t></w:r></w:p></w:body></w:document>"
    )
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w") as archive:
        archive.writestr("[Content_Types].xml", content_types)
        archive.writestr("_rels/.rels", rels)
        archive.writestr("word/document.xml", document)
    return buffer.getvalue()


def _vault(tmp_path: Path) -> Path:
    """Minimal vault with `00-resources/` and a `staging/` for the source document."""
    vault = tmp_path / "vault"
    (vault / "00-resources").mkdir(parents=True)
    (vault / "staging").mkdir()
    return vault


def test_base64_bytes_produce_the_same_markdown_as_the_document_path(tmp_path: Path) -> None:
    """Base64 bytes and on-disk file ⇒ same text and same summary (except paths)."""
    vault = _vault(tmp_path)
    original = vault / "staging" / "informe.docx"
    original.write_bytes(_docx_bytes())

    from_bytes = asyncio.run(
        base64_handler.convert_base64(
            base64.b64encode(original.read_bytes()).decode("ascii"),
            filename="informe.docx",
            vault_root=lambda: vault,
            convert=_convert_bytes_async,
        )
    )
    from_path = asyncio.run(
        document_handler.convert_document(
            "staging/informe.docx",
            "00-resources/desde-ruta.md",
            vault_root=lambda: vault,
            convert=_convert_local_async,
        )
    )

    text = (vault / "00-resources" / "informe.md").read_text(encoding="utf-8")
    assert text == (vault / "00-resources" / "desde-ruta.md").read_text(encoding="utf-8")
    assert DOCX_TEXT in text, "in-process markitdown over the in-context bytes"
    assert not text.startswith("---"), "D36: the converter does NOT add frontmatter"

    assert from_bytes["written_to"] == "00-resources/informe.md"
    assert from_bytes["source_uri"] == "informe.docx"
    assert from_path["source_uri"] == "staging/informe.docx"
    ignorable = {"written_to", "source_uri"}
    assert {k: v for k, v in from_bytes.items() if k not in ignorable} == {
        k: v for k, v in from_path.items() if k not in ignorable
    }, "same summary except the two paths (T10 integration)"


def test_without_filename_the_destination_and_source_uri_use_the_sha_prefix(
    tmp_path: Path,
) -> None:
    """With no `filename`: `format` picks the extractor and `base64:<sha256-8>` identifies.

    the input.
    """
    vault = _vault(tmp_path)
    raw = _docx_bytes()
    digest = hashlib.sha256(raw).hexdigest()[:8]

    payload = asyncio.run(
        base64_handler.convert_base64(
            base64.b64encode(raw).decode("ascii"),
            format="docx",
            vault_root=lambda: vault,
            convert=_convert_bytes_async,
        )
    )

    assert payload["source_uri"] == f"base64:{digest}"
    assert payload["written_to"] == f"00-resources/base64-{digest}.docx"
    assert DOCX_TEXT in (vault / "00-resources" / f"base64-{digest}.docx").read_text(
        encoding="utf-8"
    )
