"""T9 integration: REAL `.docx` conversion and nuclear test (OM-1) over stdio.

Sources of truth:

* tasks/todo.md T9 AC (a), (g), (i) — `convert_local` with no frontmatter nor
`converted_at`; the answer is the 5-key summary; document ≥100 000
chars with a unique marker ⇒ the marker is in the written `.md` and NEVER in
`content[0].text`.
* ADR-009 §4.1 Confirmation — the nuclear test is graded on the wire: the full
chain (harness → stdio → handler → markitdown → disk → summary).

The `.docx` is generated with stdlib `zipfile` (markitdown's extra only
reads, does not write): no new binaries nor dependencies (T3 pattern).
"""

from __future__ import annotations

import asyncio
import json
import zipfile
from pathlib import Path

from support.mcp_server import running_server, server_env, wire_payload
from tepochcalli_mcp import summary
from tepochcalli_mcp.convert import convert_local
from tepochcalli_mcp.tools import convert_document as handler

DOCX_TEXT = "Cuerpo del informe docx con texto citable."
"""Recognizable text the generated `.docx` must contribute to the Markdown."""


async def _convert_local_async(
    path: Path, *, source_uri: str, extension_hint: str | None = None
) -> str:
    """Adapter to the async seam (F2.3): the real converter, run in a thread."""
    return await asyncio.to_thread(
        convert_local, path, source_uri=source_uri, extension_hint=extension_hint
    )


SENTINEL = "TEPOCHCALLI_BODY_SENTINEL"
"""Unique marker of the large body: its presence on the wire would be the `fix01` defect."""


def _write_docx(path: Path) -> None:
    """Generate a real `.docx` with the stdlib (`zipfile`); markitdown reads it in-process."""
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
    with zipfile.ZipFile(path, "w") as archive:
        archive.writestr("[Content_Types].xml", content_types)
        archive.writestr("_rels/.rels", rels)
        archive.writestr("word/document.xml", document)


def _vault(tmp_path: Path) -> Path:
    """Minimal vault with `00-resources/` and a `staging/` for the sources."""
    vault = tmp_path / "vault"
    (vault / "00-resources").mkdir(parents=True)
    (vault / "staging").mkdir()
    return vault


def test_a_real_docx_is_converted_without_frontmatter_and_returns_the_summary(
    tmp_path: Path,
) -> None:
    """`convert_local` (in-process markitdown) → `.md` with no `converted_at` → 5 keys."""
    vault = _vault(tmp_path)
    _write_docx(vault / "staging" / "informe.docx")

    payload = asyncio.run(
        handler.convert_document(
            "staging/informe.docx",
            vault_root=lambda: vault,
            convert=_convert_local_async,
        )
    )

    assert list(payload) == ["written_to", "source_uri", "bytes", "chars", "preview"]
    written = vault / "00-resources" / "informe.md"
    text = written.read_text(encoding="utf-8")
    assert DOCX_TEXT in text, "in-process markitdown over the source document"
    assert not text.startswith("---"), "D36: the converter does NOT add frontmatter"
    assert "converted_at" not in text
    assert payload == summary.build_summary(
        written, source_uri="staging/informe.docx", vault_root=vault
    )


def test_the_body_never_crosses_the_wire_for_a_100k_document(tmp_path: Path) -> None:
    """OM-1: document ≥100 000 chars ⇒ the marker lives on disk and NOT in `content[0].text`."""
    vault = _vault(tmp_path)
    body = "# Grande\n\n" + ("a" * 50_000) + SENTINEL + ("b" * 50_000) + "\n"
    (vault / "staging" / "grande.md").write_text(body, encoding="utf-8")
    assert len(body) >= 100_000

    async def call() -> tuple[object, dict[str, object]]:
        async with running_server(server_env(vault)) as session:
            result = await session.call_tool(
                "convert_document",
                {"path": "staging/grande.md", "output_path": "00-resources/grande.md"},
            )
            return result, wire_payload(result)

    result, payload = asyncio.run(call())

    wire_text = result.content[0].text
    assert SENTINEL not in wire_text, "the body crossed the wire: fix01 defect reproduced"
    assert len(wire_text) <= summary.SUMMARY_CHAR_CEILING, "summary budget (M3)"
    assert len(str(payload["preview"])) <= summary.PREVIEW_CHARS
    assert payload["truncated"] is True
    written = vault / "00-resources" / "grande.md"
    assert SENTINEL in written.read_text(encoding="utf-8"), "the full body is on disk"
    assert json.loads(wire_text)["chars"] >= 100_000
