"""F4.2 beta.17 (S7): `index_refresh.files` — SOLO binarios y problemas.

Decisión del dueño (2026-12-14, en spec-mcp-server §Enmienda beta.17): el
detalle NO enumera la pasada — el texto indexado normal y el texto sin cambios
se omiten; aparecen los documentos binarios (extraídos vía markitdown, también
cuando el memo los omite) y cualquier fichero con problema. Las 6 claves
congeladas no cambian; sin detalle relevante, `files` se omite.
"""

from __future__ import annotations

import pytest


def _detail(path: str, status: str, ms: int, reason: str | None = None) -> object:
    from tepochcalli_flow.models import FileDetail

    return FileDetail(path=path, status=status, ms=ms, reason=reason)  # type: ignore[arg-type]


def test_files_detail_beta17_merge_keeps_only_binaries_and_problems() -> None:
    """Mixto: md indexado y md sin cambios fuera; binarios y problemas dentro."""
    from tepochcalli_flow.app import _relevant_file_details

    candidates = (
        ("00-resources/nota.md", False),
        ("00-resources/otra.md", False),
        ("00-resources/informe.docx", True),
        ("00-resources/ya-indexado.pdf", True),
        ("00-resources/roto.md", False),
    )
    outcomes = (
        _detail("00-resources/nota.md", "indexed", 3),
        _detail("00-resources/informe.docx", "indexed", 120),
        _detail("00-resources/roto.md", "error", 1, "UnicodeDecodeError"),
    )
    skips = (_detail("00-resources/grande.pdf", "skipped", 0, "oversized"),)

    merged = _relevant_file_details(candidates, skips, outcomes)  # type: ignore[arg-type]

    assert [(d.path, d.status, d.ms, d.reason) for d in merged] == [
        ("00-resources/grande.pdf", "skipped", 0, "oversized"),
        ("00-resources/informe.docx", "indexed", 120, None),
        ("00-resources/roto.md", "error", 1, "UnicodeDecodeError"),
        ("00-resources/ya-indexado.pdf", "skipped", 0, "unchanged"),
    ]


def test_files_detail_beta17_merge_empty_when_only_normal_text() -> None:
    """Solo texto normal ⇒ sin detalle (`files` se omitirá al serializar)."""
    from tepochcalli_flow.app import _relevant_file_details

    merged = _relevant_file_details(
        (("00-resources/nota.md", False), ("00-resources/otra.md", False)),
        (),
        (_detail("00-resources/nota.md", "indexed", 2),),
    )

    assert merged == ()


def test_files_serialization_beta17_strips_reason_and_omits_empty(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """`_refresh_once` (único punto de serialización): sin `reason: null`; vacío ⇒ sin clave."""
    from tepochcalli_flow import app as flow_app
    from tepochcalli_flow.models import RefreshReport
    from tepochcalli_mcp import server as mcp_server

    def fake_refresh(_directories: object = None, *, latency_gate: bool = True) -> object:
        return RefreshReport(
            scanned=2,
            indexed=1,
            skipped=1,
            elapsed_ms=5,
            locked=False,
            roots=("00-resources",),
            files=(_detail("00-resources/informe.docx", "indexed", 42),),  # type: ignore[arg-type]
        )

    monkeypatch.setattr(flow_app, "refresh_blocking", fake_refresh)
    report = mcp_server._refresh_once(("00-resources",))

    assert list(report) == [
        "scanned",
        "indexed",
        "skipped",
        "elapsed_ms",
        "locked",
        "roots",
        "files",
    ]
    assert report["files"] == [{"path": "00-resources/informe.docx", "status": "indexed", "ms": 42}]

    def fake_refresh_empty(_directories: object = None, *, latency_gate: bool = True) -> object:
        return RefreshReport(
            scanned=1, indexed=1, skipped=0, elapsed_ms=1, locked=False, roots=("00-resources",)
        )

    monkeypatch.setattr(flow_app, "refresh_blocking", fake_refresh_empty)
    assert "files" not in mcp_server._refresh_once(("00-resources",))
