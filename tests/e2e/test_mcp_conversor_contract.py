"""T12 e2e: shape, budget and negatives of the converter ASSERTED ON THE WIRE.

Sources of truth:

* tasks/todo.md → T12 AC (a) — shape and key ORDER of the 3 new answers,
in `content[0].text` (not in the handler).
* tasks/todo.md → T12 AC (b) — answer ≤1 400 serialized characters,
`preview` ≤500; the documented CJK case.
* tasks/todo.md → T12 AC (d) — negatives: outside the vault, `..`, nonexistent
root (file and directory), wrong type, N roots with one bad,
unsupported format, base64 with no hint, document with no text layer and
`output_path` occupied with different bytes; ALL with canonical JSON and NONE
`INTERNAL` over a mistyped path (OM-15).
* specs/spec-mcp-server.md §Converter tools, §index_refresh, §Error
handling; specs/spec-markitdown.md §Contract; tasks/plan.md §5.9.

Test decisions:

* **Real process over stdio** (T8 pattern): the contract is graded where the
harness sees it. The converter needs no embedder; the `index_refresh`
negatives prove the EDGE's precedence (validation before
`E_NO_EMBEDDER`), so the fixture does not warm the model.
* **CJK budget:** `serialize_budget` caps 1 400 serialized CHARACTERS,
and `budget.estimate_tokens` weighs CJK at 1 token/character (the ES/EN
`chars/4` would underestimate). With the character ceiling, the CJK worst case stays at
1 400 + 25 ≈ 1 425 tokens ≤ 1 600: the summary's real bound is the character one,
and the estimator confirms the token one is not crossed.
* **No latency assertions** (anti-flake rule): latency lives in T13.

The fixtures' `.docx`/`.pdf` are generated/copied in the test: no new binaries
nor dependencies (T3/T9 pattern).
"""

from __future__ import annotations

import asyncio
import base64
from pathlib import Path

import pytest
from support.mcp_server import running_server, server_env, wire_payload
from tepochcalli_mcp import budget, formats, summary

CORTO = "# Corto\n\nDocumento corto con prosa citable.\n"
LARGO = "# Largo\n\n" + ("palabra de relleno para superar el preview. " * 40) + "\n"
CJK = "# 東京\n\n" + ("检索与观测的度量衡，文本以字符计数。🚀 " * 60) + "\n"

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
"""Synthetic one-page PDF WITHOUT a text layer (same fixture as T3)."""

SUMMARY_FIELDS = ["written_to", "source_uri", "bytes", "chars", "preview"]
"""Frozen order of the success summary (spec §Converter tools / D36)."""


def _vault(tmp_path: Path) -> Path:
    """Minimal vault with `00-resources/`, `staging/` (sources) and `salida/` (destinations)."""
    vault = tmp_path / "vault"
    (vault / "00-resources").mkdir(parents=True)
    (vault / "staging").mkdir()
    (vault / "salida").mkdir()
    (vault / "staging" / "corto.md").write_text(CORTO, encoding="utf-8")
    (vault / "staging" / "largo.md").write_text(LARGO, encoding="utf-8")
    (vault / "staging" / "cjk.md").write_text(CJK, encoding="utf-8")
    (vault / "staging" / "raro.bin").write_text("contenido sin conversor", encoding="utf-8")
    (vault / "staging" / "escaneado.pdf").write_bytes(BLANK_PDF)
    (vault / "salida" / "ocupado.md").write_text("contenido distinto\n", encoding="utf-8")
    return vault


# --- (a) exact shape of the 3 new answers, on the wire ------------------------------


def test_the_three_new_tools_answer_the_frozen_shape_over_the_wire(tmp_path: Path) -> None:
    """5 keys in fixed order (+`truncated` ONLY when trimming) and `list_formats` with 3 keys."""
    vault = _vault(tmp_path)
    env = server_env(vault)  # the converter does not touch the embedder

    async def journey() -> dict[str, object]:
        payloads: dict[str, object] = {}
        async with running_server(env) as session:
            result = await session.call_tool(
                "convert_document",
                {"path": "staging/corto.md", "output_path": "salida/corto.md"},
            )
            corto = wire_payload(result)
            assert not result.is_error, corto
            assert list(corto) == SUMMARY_FIELDS

            result = await session.call_tool(
                "convert_document",
                {"path": "staging/largo.md", "output_path": "salida/largo.md"},
            )
            largo = wire_payload(result)
            assert not result.is_error, largo
            assert list(largo) == [*SUMMARY_FIELDS, "truncated"]
            assert largo["truncated"] is True
            assert len(str(largo["preview"])) == summary.PREVIEW_CHARS

            data = base64.b64encode(CORTO.encode("utf-8")).decode("ascii")
            result = await session.call_tool(
                "convert_base64",
                {"data": data, "filename": "corto.md", "output_path": "salida/b64.md"},
            )
            b64 = wire_payload(result)
            assert not result.is_error, b64
            assert list(b64) == SUMMARY_FIELDS, "same 5-key summary as convert_document"

            result = await session.call_tool("list_formats", {})
            listed = wire_payload(result)
            assert not result.is_error, listed
            assert list(listed) == ["formats", "count", "notes"]
            assert listed["count"] == len(listed["formats"]) == len(formats.SUPPORTED_FORMATS)
            assert isinstance(listed["notes"], str) and "OCR" in listed["notes"]

            payloads.update(corto=corto, largo=largo, b64=b64, listed=listed)
        return payloads

    payloads = asyncio.run(journey())

    corto = payloads["corto"]  # type: ignore[assignment]
    assert corto["written_to"] == "salida/corto.md"
    assert corto["source_uri"] == "staging/corto.md"
    assert corto["bytes"] == len(CORTO.encode("utf-8"))
    assert corto["chars"] == len(CORTO)
    assert corto["preview"] == CORTO
    assert "truncated" not in corto

    b64 = payloads["b64"]  # type: ignore[assignment]
    assert b64["source_uri"] == "corto.md"
    assert b64["preview"] == CORTO, "the in-context bytes produce the same markdown"


# --- (b) character and token budget, ES/EN and CJK ----------------------------------


def test_summaries_stay_within_the_character_budget_for_latin_and_cjk(tmp_path: Path) -> None:
    """≤1 400 serialized chars and `preview` ≤500; CJK at 1 token/char does not cross 1 600.

    The summary is measured over `content[0].text` (what travels). The ceiling is
    CHARACTERS (1400); with the estimator's CJK weight (1 token/character) the worst
    case stays at 1400 + 25 = 1425 tokens ≤ 1600, so the bound is real in all
    four scripts even though ES/EN `chars/4 + 25` does not describe CJK.
    """
    vault = _vault(tmp_path)
    env = server_env(vault)

    async def journey() -> dict[str, str]:
        raw: dict[str, str] = {}
        async with running_server(env) as session:
            for name in ("largo", "cjk"):
                result = await session.call_tool(
                    "convert_document",
                    {"path": f"staging/{name}.md", "output_path": f"salida/{name}-b.md"},
                )
                assert not result.is_error, result.content[0].text
                payload = wire_payload(result)
                text = result.content[0].text
                assert len(text) <= summary.SUMMARY_CHAR_CEILING, name
                assert len(str(payload["preview"])) <= summary.PREVIEW_CHARS, name
                assert budget.estimate_tokens(text) <= budget.PAYLOAD_TOKEN_CEILING, name
                raw[name] = text
        return raw

    raw = asyncio.run(journey())
    assert len(raw["cjk"]) <= summary.SUMMARY_CHAR_CEILING


# --- (d) negatives: canonical JSON, correct code and NEVER `INTERNAL` ---------------------


CONVERT_CASES: dict[str, tuple[str, dict[str, object], str]] = {
    "path_inexistente": ("convert_document", {"path": "staging/no-existe.md"}, "VALIDATION_ERROR"),
    "path_directorio": ("convert_document", {"path": "staging"}, "VALIDATION_ERROR"),
    "path_traversal": ("convert_document", {"path": "../fuera.md"}, "VALIDATION_ERROR"),
    "path_absoluto_externo": ("convert_document", {"path": "/etc/hostname"}, "VALIDATION_ERROR"),
    "formato_no_soportado": (
        "convert_document",
        {"path": "staging/raro.bin", "format": ".exe"},
        "VALIDATION_ERROR",
    ),
    "salida_fuera_del_vault": (
        "convert_document",
        {"path": "staging/corto.md", "output_path": "../escape.md"},
        "VALIDATION_ERROR",
    ),
    "destino_contenido_distinto": (
        "convert_document",
        {"path": "staging/corto.md", "output_path": "salida/ocupado.md"},
        "VALIDATION_ERROR",
    ),
    "documento_sin_capa_de_texto": (
        "convert_document",
        {"path": "staging/escaneado.pdf"},
        "SOURCE_UNREACHABLE",
    ),
    "b64_sin_pista": (
        "convert_base64",
        {"data": base64.b64encode(CORTO.encode("utf-8")).decode("ascii")},
        "VALIDATION_ERROR",
    ),
    "b64_corrupto": (
        "convert_base64",
        {"data": "@@@no-base64@@@", "format": "md"},
        "VALIDATION_ERROR",
    ),
    "b64_formato_no_soportado": (
        "convert_base64",
        {"data": base64.b64encode(b"x").decode("ascii"), "format": "exe"},
        "VALIDATION_ERROR",
    ),
    "b64_salida_fuera_del_vault": (
        "convert_base64",
        {
            "data": base64.b64encode(CORTO.encode("utf-8")).decode("ascii"),
            "format": "md",
            "output_path": "../escape.md",
        },
        "VALIDATION_ERROR",
    ),
}
"""Name → (tool, args, expected code). All are correctable arguments (D39)."""

INDEXER_DIR_CASES: dict[str, tuple[str, str | None]] = {
    "raiz_inexistente_fichero": ("staging/no-existe.md", "staging/no-existe.md"),
    "raiz_inexistente_directorio": ("no-existe", "no-existe"),
    "raiz_traversal": ("../fuera", None),
    "N_raices_una_mala": ("staging,no-existe", "no-existe"),
}
"""Name → (`INDEXER_DIR`, expected `details.requested`; `None` = no details).

The index roots are declared by the USER in `INDEXER_DIR`: the tool has no
parameter, so each negative raises its own child server.
"""


def test_invalid_arguments_return_canonical_json_and_never_internal(tmp_path: Path) -> None:
    """Each negative comes out `is_error` with canonical JSON, its code and NEVER `INTERNAL`.

    OM-15: a mistyped path is an argument the agent corrects, not an
    internal engine failure. Validation runs at the edge BEFORE touching
    disk/markitdown, so the absence of `.tepochcalli/db/` proves the
    negatives indexed nothing (atomic fail-fast, D65).
    """
    vault = _vault(tmp_path)
    env = server_env(vault)

    async def calls() -> dict[str, tuple[bool, dict[str, object]]]:
        out: dict[str, tuple[bool, dict[str, object]]] = {}
        async with running_server(env) as session:
            for name, (tool, arguments, _code) in CONVERT_CASES.items():
                result = await session.call_tool(tool, arguments)
                out[name] = (bool(result.is_error), wire_payload(result))
        return out

    results = asyncio.run(calls())

    for name, (_tool, _arguments, expected) in CONVERT_CASES.items():
        is_error, payload = results[name]
        assert is_error, f"{name}: must be an error"
        assert list(payload) == ["error"], f"{name}: canonical JSON"
        error = payload["error"]
        assert isinstance(error, dict), name
        assert error["code"] == expected, f"{name}: {error}"
        assert error["code"] != "INTERNAL", f"{name}: a mistyped path is never INTERNAL (OM-15)"
        assert list(error) == ["code", "message", "details"], name

    # Actionable details of §5.9's buckets (not just the code).
    directorio = results["path_directorio"][1]["error"]["details"]
    assert directorio == {
        "requested": "staging",
        "exists": True,
        "expected": "file",
        "found": "directory",
    }

    formato = results["formato_no_soportado"][1]["error"]["details"]
    assert formato["formats"] == list(formats.SUPPORTED_FORMATS)

    assert "OCR" in results["documento_sin_capa_de_texto"][1]["error"]["message"]
    assert not (vault / ".tepochcalli" / "db").exists(), (
        "atomic fail-fast: one bad root leaves no half-done indexing behind"
    )


@pytest.mark.parametrize(
    ("indexer_dir", "requested"),
    INDEXER_DIR_CASES.values(),
    ids=INDEXER_DIR_CASES,
)
def test_invalid_indexer_dir_roots_are_validation_error_and_never_internal(
    tmp_path: Path, indexer_dir: str, requested: str | None
) -> None:
    """Roots mistyped in `INDEXER_DIR` ⇒ `VALIDATION_ERROR`, never `INTERNAL`.

    The tool accepts no roots: the set is declared by the user in the child
    server's environment. A nonexistent root (file or directory), with `..` or
    one bad among several ⇒ atomic failure before the engine and zero rows.
    """
    vault = _vault(tmp_path)
    env = {**server_env(vault), "INDEXER_DIR": indexer_dir}

    async def go() -> tuple[bool, dict[str, object]]:
        async with running_server(env) as session:
            result = await session.call_tool("index_refresh", {})
            return bool(result.is_error), wire_payload(result)

    is_error, payload = asyncio.run(go())

    assert is_error, f"INDEXER_DIR={indexer_dir!r}: must be an error"
    assert list(payload) == ["error"], "canonical JSON"
    error = payload["error"]
    assert error["code"] == "VALIDATION_ERROR", error
    assert error["code"] != "INTERNAL", "a mistyped root is never INTERNAL (OM-15)"
    assert list(error) == ["code", "message", "details"], error
    if requested is None:
        assert error["details"] is None, "a vault escape invents no details"
    else:
        assert error["details"]["requested"] == requested
        assert error["details"]["exists"] is False
        assert isinstance(error["details"]["suggestions"], list)
    assert not (vault / ".tepochcalli" / "db").exists(), (
        "atomic fail-fast: one bad root leaves no half-done indexing behind"
    )
