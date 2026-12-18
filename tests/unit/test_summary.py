"""T7 (D36/M3): the 5-key summary, read from the written file, and its 1 400-char ceiling.

Sources of truth:

* tasks/todo.md T7 AC (c), (d) — `build_summary` returns `written_to`,
`source_uri`, `bytes`, `chars`, `preview` in fixed order (+ `truncated` only
when trimming), reading the WRITTEN file; `serialize_budget` caps at 1 400.
* tasks/plan.md §5.5 (wire contract) and M3 (`preview` ≤500, answer
≤1 400 chars ≈200 ES/EN tokens).
* ADR-009 D36 — no `ok` key; the summary IS the confirmation.
"""

from __future__ import annotations

import json
from pathlib import Path

import pytest
from tepochcalli_mcp import summary

SHORT = "# Informe\n\ncontenido breve\n"
"""Short document: it fits whole in the 500-char preview."""


def _written(vault: Path, text: str = SHORT) -> Path:
    """Write the `.md` as `writer.write_atomic` would and returns its absolute path."""
    target = vault / "00-resources" / "informe.md"
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(text, encoding="utf-8")
    return target


def test_summary_has_the_five_keys_in_the_frozen_order(tmp_path: Path) -> None:
    """Key order = contract (Hyrum): no test may pass with a sixth key."""
    vault = tmp_path / "vault"
    target = _written(vault)

    payload = summary.build_summary(target, source_uri="fuentes/informe.docx", vault_root=vault)

    assert list(payload) == ["written_to", "source_uri", "bytes", "chars", "preview"]
    assert "ok" not in payload, "D36: success is the absence of error"
    assert payload["written_to"] == "00-resources/informe.md"
    assert payload["source_uri"] == "fuentes/informe.docx"
    assert payload["bytes"] == target.stat().st_size
    assert payload["chars"] == len(SHORT)
    assert payload["preview"] == SHORT


def test_short_preview_is_not_marked_truncated(tmp_path: Path) -> None:
    """`truncated` only appears when the preview was trimmed."""
    target = _written(tmp_path)

    payload = summary.build_summary(target, source_uri="x.docx")

    assert "truncated" not in payload
    assert str(target) == payload["written_to"], "with no vault_root: the path exactly as given"


def test_preview_is_capped_at_500_chars_and_flags_truncated(tmp_path: Path) -> None:
    """`preview` ≤500 chars from DISK; the rest stays in the file, not on the wire."""
    target = _written(tmp_path, "a" * 900)

    payload = summary.build_summary(target, source_uri="x.docx")

    assert payload["truncated"] is True
    assert isinstance(payload["preview"], str) and len(payload["preview"]) == 500
    assert payload["preview"] == "a" * 500


def test_summary_reads_the_written_file_not_a_buffer(tmp_path: Path) -> None:
    """The numbers follow DISK: the file is rewritten and the summary changes."""
    target = _written(tmp_path, "uno\n")
    first = summary.build_summary(target, source_uri="x.docx")

    _written(tmp_path, "dos\n" * 10)
    second = summary.build_summary(target, source_uri="x.docx")

    assert first["chars"] == 4
    assert second["chars"] == 40, "stat/len of the file, not of the in-memory markdown"
    assert second["chars"] == len(target.read_text(encoding="utf-8"))


# --- bounded reading (P2 6.13: the summary does not load the whole file) --------------


LARGE_CHUNK = "línea con acentos y emoji 🚀\n"
"""Multibyte block: `chars` ≠ `bytes` and the preview cut lands in the middle."""


def _full_read_expectation(target: Path) -> tuple[int, int, str]:
    """Contract values computed as the previous code did: `stat()` + full reading."""
    text = target.read_text(encoding="utf-8")
    return target.stat().st_size, len(text), text[: summary.PREVIEW_CHARS]


def test_large_document_matches_a_full_read_without_reading_it_whole(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """≥5 MB multibyte: same `bytes`/`chars`/`preview` as `read_text`, without reading it whole."""
    target = tmp_path / "grande.md"
    target.write_text(LARGE_CHUNK * 200_000, encoding="utf-8")
    assert target.stat().st_size > 5_000_000, "the case must be truly large"
    expected = _full_read_expectation(target)

    def _forbidden(_self: Path, *_args: object, **_kwargs: object) -> str:
        raise AssertionError("build_summary no debe leer el fichero entero")

    monkeypatch.setattr(Path, "read_text", _forbidden)

    payload = summary.build_summary(target, source_uri="x.docx")

    assert (payload["bytes"], payload["chars"], payload["preview"]) == expected
    assert payload["truncated"] is True


@pytest.mark.parametrize(
    "raw",
    [
        "",
        "sin newline final",
        "a" * 500,
        "a" * 501,
        "a" * 499 + "ñññ",
        "línea\r\ncon crlf\r\n",
    ],
)
def test_scan_matches_a_full_read_at_the_edges(tmp_path: Path, raw: str) -> None:
    """Empty, no final newline, exact cut, 501, multibyte at the cut and CRLF."""
    target = tmp_path / "edge.md"
    target.write_bytes(raw.encode("utf-8"))
    expected = _full_read_expectation(target)

    payload = summary.build_summary(target, source_uri="x.docx")

    assert (payload["bytes"], payload["chars"], payload["preview"]) == expected
    assert ("truncated" in payload) is (expected[1] > summary.PREVIEW_CHARS)


def test_small_summary_serializes_untouched(tmp_path: Path) -> None:
    """Under the ceiling: canonical JSON as-is (same `dumps` as `json_result`)."""
    payload = summary.build_summary(_written(tmp_path), source_uri="x.docx")

    text = summary.serialize_budget(payload)

    assert json.loads(text) == payload
    assert text == json.dumps(payload, ensure_ascii=False)


def test_big_preview_still_fits_under_the_ceiling(tmp_path: Path) -> None:
    """A 500-char preview + citation keys fit in 1 400 (M3): no trimming."""
    target = _written(tmp_path, "x" * 100_000)
    payload = summary.build_summary(
        target, source_uri="00-resources/fuentes/informe-anual-2026.docx", vault_root=tmp_path
    )

    text = summary.serialize_budget(payload)

    assert len(text) <= summary.SUMMARY_CHAR_CEILING == 1400
    assert json.loads(text) == payload


def test_oversized_summary_trims_only_the_preview(tmp_path: Path) -> None:
    """If the summary exceeds 1 400 (abnormally long paths), ONLY `preview` is trimmed.

    The rest of the keys is the contract: `written_to`, `source_uri`, `bytes` and
    `chars` are never touched. `truncated` marks the trim.
    """
    payload: dict[str, object] = {
        "written_to": "00-resources/" + "carpeta/" * 100 + "informe.md",
        "source_uri": "00-resources/fuentes/informe.docx",
        "bytes": 100_000,
        "chars": 100_000,
        "preview": "renglón\n" * 62,
        "truncated": True,
    }
    assert len(json.dumps(payload, ensure_ascii=False)) > 1400, "the case must exceed the ceiling"

    text = summary.serialize_budget(payload)

    trimmed = json.loads(text)
    assert len(text) <= 1400
    assert trimmed["truncated"] is True
    assert trimmed["preview"] != payload["preview"], "the preview was trimmed"
    assert str(trimmed["preview"]) == str(payload["preview"])[: len(str(trimmed["preview"]))]
    for key in ("written_to", "source_uri", "bytes", "chars"):
        assert trimmed[key] == payload[key]
