"""T5: `add_source` handler — convert, write and re-index in one call (unit).

Sources of truth:

* tasks/plan.md §6 T5 AC — shape `{ok, written_to, indexed:{scanned, indexed,
skipped, elapsed_ms}}` (4 fields, WITHOUT `locked`), slug + `.md` with suffix,
atomic write, `file:` outside the vault ⇒ `VALIDATION_ERROR` (D16),
fetch/convert ⇒ `SOURCE_UNREACHABLE`, blocked refresh ⇒ `ENGINE_LOCKED`.
* specs/spec-mcp-server.md §Tool `add_source`; specs/spec-markitdown.md
§Fallback chain (literal guide) and §Testing (negatives).

The handler is exercised with FAKE seams (T2-T4 pattern): `vault_root`,
`convert` and `refresh` are injected by the composition root in production; here
the domain is tested with no markitdown, no flow and no subprocess. The REAL
conversion and stdio wiring live in the integration test
(`tests/integration/test_mcp_add_source.py`).
"""

from __future__ import annotations

import asyncio
import json
from collections.abc import Awaitable, Callable
from pathlib import Path

import pytest
from tepochcalli_mcp import embedder, errors, paths, server
from tepochcalli_mcp.tools import add_source as handler

REPORT = {"scanned": 3, "indexed": 1, "skipped": 2, "elapsed_ms": 800, "locked": False}
"""Δ report with Phase 1's `asdict(RefreshReport)` shape (frozen order)."""


def _notas_uri(vault: Path) -> str:
    """Sample URI INSIDE the vault; the file exists (D64: nonexistent path ⇒ VALIDATION)."""
    source = vault / "staging" / "notas.md"
    source.parent.mkdir(parents=True, exist_ok=True)
    source.write_text("# Nota\n\nfuente real dentro del vault\n", encoding="utf-8")
    return source.as_uri()


def _run(
    uri: str,
    subdir: str | None = None,
    *,
    vault: Path,
    convert: Callable[[str], Awaitable[str]] | None = None,
    report: dict[str, object] | None = None,
    allowed_roots: Callable[[], tuple[str, ...]] = lambda: ("00-resources",),
) -> tuple[dict[str, object], list[str]]:
    """Run the handler with fake seams; returns `(payload, seam calls)`."""
    calls: list[str] = []

    async def fake_convert(given_uri: str) -> str:
        calls.append(given_uri)
        return "# Nota convertida\n\ncontenido de prueba\n"

    def fake_refresh() -> dict[str, object]:
        calls.append("refresh")
        return dict(REPORT if report is None else report)

    payload = asyncio.run(
        handler.add_source(
            uri,
            subdir,
            vault_root=lambda: vault,
            convert=convert or fake_convert,
            refresh=fake_refresh,
            embedder_available=lambda: True,
            allowed_roots=allowed_roots,
        ),
    )
    return payload, calls


def test_success_returns_the_exact_contract_shape_and_writes_the_file(tmp_path: Path) -> None:
    """Happy path: exact shape of §5 and the file lands in `00-resources/_inbox/`."""
    payload, calls = _run(_notas_uri(tmp_path), vault=tmp_path)

    assert list(payload) == ["ok", "written_to", "indexed"]
    assert payload["ok"] is True
    assert payload["written_to"] == "00-resources/_inbox/notas.md"
    assert list(payload["indexed"]) == ["scanned", "indexed", "skipped", "elapsed_ms"]
    expected = {key: REPORT[key] for key in ("scanned", "indexed", "skipped", "elapsed_ms")}
    assert payload["indexed"] == expected
    written = tmp_path / "00-resources" / "_inbox" / "notas.md"
    assert written.read_text(encoding="utf-8").startswith("# Nota convertida")
    assert calls == [_notas_uri(tmp_path), "refresh"], "converts and THEN re-indexes, in that order"


def test_custom_subdir_nests_inside_resources(tmp_path: Path) -> None:
    """Nested `subdir` stays inside `00-resources/` (D9.1)."""
    payload, _calls = _run(_notas_uri(tmp_path), "lit-pediatría/ruiz", vault=tmp_path)

    assert payload["written_to"] == "00-resources/lit-pediatría/ruiz/notas.md"
    assert (tmp_path / payload["written_to"]).is_file()


def test_collision_gets_the_numeric_suffix(tmp_path: Path) -> None:
    """Second conversion of the same name ⇒ `<slug>-2.md` (plan §T5)."""
    inbox = tmp_path / "00-resources" / "_inbox"
    inbox.mkdir(parents=True)
    (inbox / "notas.md").write_text("previa", encoding="utf-8")

    payload, _calls = _run(_notas_uri(tmp_path), vault=tmp_path)

    assert payload["written_to"] == "00-resources/_inbox/notas-2.md"


def test_atomic_write_leaves_no_temporary_behind(tmp_path: Path) -> None:
    """The temporary lives in the destination directory and disappears after the rename."""
    _run(_notas_uri(tmp_path), vault=tmp_path)

    inbox = tmp_path / "00-resources" / "_inbox"
    assert sorted(p.name for p in inbox.iterdir()) == ["notas.md"]


def test_symlink_subdir_escape_is_validation_error_and_never_mkdirs_outside(
    tmp_path: Path,
) -> None:
    """A symlinked `subdir` escaping `00-resources/` ⇒ `VALIDATION_ERROR`, no mkdir outside."""
    vault = tmp_path / "vault"
    vault.mkdir()
    outside = tmp_path / "outside"
    outside.mkdir()
    (vault / "00-resources").mkdir()
    (vault / "00-resources" / "evil").symlink_to(outside, target_is_directory=True)

    payload, _calls = _run(_notas_uri(vault), "evil/new", vault=vault)

    error = payload["error"]
    assert error["code"] == "VALIDATION_ERROR"
    assert "outside" in error["message"]
    assert not (outside / "new").exists(), "mkdir must not run before the boundary check"
    assert list(outside.iterdir()) == []
    assert not list((vault / "00-resources").rglob("*.md")), "nothing is written"


def test_traversal_subdir_is_validation_error_and_writes_nothing(tmp_path: Path) -> None:
    """`subdir` with `..` ⇒ `VALIDATION_ERROR`; neither convert nor refresh run."""
    payload, calls = _run(_notas_uri(tmp_path), "../escape", vault=tmp_path)

    assert payload["error"]["code"] == "VALIDATION_ERROR"
    assert calls == [], "validation fails BEFORE converting or writing"
    assert not (tmp_path / "escape").exists()
    assert not (tmp_path / "00-resources").exists()


def test_absolute_subdir_is_validation_error(tmp_path: Path) -> None:
    """Absolute `subdir` ⇒ `VALIDATION_ERROR` (spec-mcp-server §Security)."""
    payload, _calls = _run(_notas_uri(tmp_path), "/etc", vault=tmp_path)

    assert payload["error"]["code"] == "VALIDATION_ERROR"


def test_file_outside_the_vault_is_rejected_d16(tmp_path: Path) -> None:
    """D16: `file:` OUTSIDE the vault ⇒ `VALIDATION_ERROR` with no conversion (spec §Testing)."""
    payload, calls = _run("file:///etc/hostname", vault=tmp_path)

    assert payload["error"]["code"] == "VALIDATION_ERROR"
    assert calls == [], "D16 is decided at the edge: the converter never sees the path"


def test_non_http_file_scheme_is_validation_error(tmp_path: Path) -> None:
    """Only `http(s):` and `file:`; `ftp:` or another scheme ⇒ `VALIDATION_ERROR`."""
    payload, _calls = _run("ftp://example.org/x.docx", vault=tmp_path)

    assert payload["error"]["code"] == "VALIDATION_ERROR"


def test_file_uri_that_does_not_exist_is_validation_error(tmp_path: Path) -> None:
    """T9 AC (l): nonexistent `file:` ⇒ `VALIDATION_ERROR` (mistyped path, D64).

    Before it died as `SOURCE_UNREACHABLE` blaming the document; the agent must
    be able to correct the path with `details.suggestions` on a retry.
    """
    uri = (tmp_path / "staging" / "fantasma.md").as_uri()

    payload, calls = _run(uri, vault=tmp_path)

    assert payload["error"]["code"] == "VALIDATION_ERROR"
    assert calls == [], "the edge decides before markitdown sees the path"


def test_convert_failure_maps_to_source_unreachable_with_the_literal_guide(
    tmp_path: Path,
) -> None:
    """Fetch/convert failure ⇒ `SOURCE_UNREACHABLE` with the guide; the refresh does NOT run."""

    async def broken_convert(_uri: str) -> str:
        msg = "no suitable converter"
        raise RuntimeError(msg)

    payload, calls = _run(_notas_uri(tmp_path), vault=tmp_path, convert=broken_convert)

    error = payload["error"]
    assert error["code"] == "SOURCE_UNREACHABLE"
    assert "00-resources/" in error["message"] and "index_refresh" in error["message"]
    assert error["details"] == {"cause": "RuntimeError"}
    assert "refresh" not in calls, "with no conversion there is no file to re-index"
    assert not (tmp_path / "00-resources").exists()


def test_locked_refresh_reports_engine_locked_but_keeps_the_written_file(tmp_path: Path) -> None:
    """Blocked refresh ⇒ `ENGINE_LOCKED` (the shape has no `locked`); the file DID land."""
    locked = {**REPORT, "locked": True, "scanned": 0, "indexed": 0, "skipped": 0}
    payload, calls = _run(_notas_uri(tmp_path), vault=tmp_path, report=locked)

    assert payload["error"]["code"] == "ENGINE_LOCKED"
    assert payload["error"]["details"] == {"written_to": "00-resources/_inbox/notas.md"}
    assert "refresh" in calls
    assert (tmp_path / "00-resources" / "_inbox" / "notas.md").is_file()


def test_written_to_is_json_serializable_unicode_safe(tmp_path: Path) -> None:
    """The complete payload survives `json.dumps(ensure_ascii=False)` (contract medium)."""
    payload, _calls = _run(_notas_uri(tmp_path), "ñ-日", vault=tmp_path)

    assert json.loads(json.dumps(payload, ensure_ascii=False)) == payload
    assert "ñ-日" in payload["written_to"]


def test_slug_and_subdir_are_reused_from_paths_domain(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """The handler does NOT reimplement slug/subdir: it delegates to `paths` (single source)."""
    # 2026-10-27 SSRF review: with the denylist, named `http(s)` is validated
    # via DNS — stubbed to public to keep the unit network-free.
    monkeypatch.setattr(
        paths.socket,
        "getaddrinfo",
        lambda *_: [(2, 0, 6, "", ("93.184.216.34", 0))],
    )
    uri = "https://example.org/papers/ruiz-2024.pdf"
    payload, _calls = _run(uri, vault=tmp_path)

    assert payload["written_to"] == f"00-resources/_inbox/{paths.slugify_uri(uri)}.md"


# --- re-indexing wiring: the refresh declares EXACTLY the configured set ------


def _seam_calls(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path, indexer_dir: str | None
) -> list[tuple[str, ...]]:
    """Spies on `server._refresh_once` and runs `add_source`'s refresh seam."""
    monkeypatch.setenv("TEPOCHCALLI_VAULT_ROOT", str(tmp_path))
    if indexer_dir is None:
        monkeypatch.delenv("INDEXER_DIR", raising=False)
    else:
        monkeypatch.setenv("INDEXER_DIR", indexer_dir)
    seen: list[tuple[str, ...]] = []

    def _spy(
        directories: tuple[str, ...] | None = None, *, latency_gate: bool = True
    ) -> dict[str, object]:
        # D-GATE beta.18: `add_source`'s route always passes the gate off.
        assert latency_gate is False
        seen.append(() if directories is None else directories)
        return {}

    monkeypatch.setattr(server, "_refresh_once", _spy)
    server._refresh_configured()
    return seen


def test_add_source_refresh_declares_exactly_the_configured_roots(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """`INDEXER_DIR="materiales"` ⇒ the refresh declares ONLY `("materiales",)`.

    `00-resources/` is no longer joined: if not declared, `add_source` is rejected
    at the edge before writing, so the configured set is what the
    flow target must reconcile.
    """
    assert _seam_calls(monkeypatch, tmp_path, "materiales") == [("materiales",)]


def test_add_source_refresh_uses_the_default_root_without_duplicating_it(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """With no `INDEXER_DIR`, a single root: `("00-resources",)` — no duplication."""
    assert _seam_calls(monkeypatch, tmp_path, None) == [("00-resources",)]


# --- edge: add_source requires `00-resources/` declared in INDEXER_DIR ------------


def test_add_source_rejects_when_resources_is_not_indexed(tmp_path: Path) -> None:
    """`INDEXER_DIR="documentos"` ⇒ `VALIDATION_ERROR` and NOTHING is written or converted."""
    payload, calls = _run(
        _notas_uri(tmp_path), vault=tmp_path, allowed_roots=lambda: ("documentos",)
    )

    error = payload["error"]
    assert error["code"] == "VALIDATION_ERROR"
    assert error["details"]["requested"] == "00-resources"
    assert error["details"]["allowed"] == ["documentos"]
    assert isinstance(error["details"]["hint"], str) and error["details"]["hint"]
    assert calls == [], "with no declared root it neither converts nor re-indexes"
    assert not (tmp_path / "00-resources").exists(), "nothing is written in 00-resources/"


def test_add_source_accepts_resources_declared_with_dot_slash(tmp_path: Path) -> None:
    """`INDEXER_DIR="./00-resources/"` declares the root: normalized before comparing."""
    payload, calls = _run(
        _notas_uri(tmp_path), vault=tmp_path, allowed_roots=lambda: ("./00-resources/",)
    )

    assert payload["ok"] is True
    assert payload["written_to"] == "00-resources/_inbox/notas.md"
    assert calls[-1] == "refresh", "with the declared root the Δ cycle does run"
    assert (tmp_path / "00-resources" / "_inbox" / "notas.md").is_file()


def test_refresh_receives_resources_declared_with_dot_slash(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """The refresh receives the declared set AS-IS (normalization is only the gate's)."""
    assert _seam_calls(monkeypatch, tmp_path, "./00-resources/") == [("./00-resources/",)]


# --- W-01 (5-axis review): declared roots are validated BEFORE writing ------------


def test_a_bad_indexer_root_is_validation_error_before_writing(tmp_path: Path) -> None:
    """INDEXER_DIR with a bad root ⇒ `VALIDATION_ERROR` with zero bytes written.

    Today, the bad root explodes in the tail refresh (`normalize_roots` →
    `FileNotFoundError` ⇒ `INTERNAL`) WITH the file already orphaned in the vault;
    the edge judges it just like `index_refresh` (`details.vault_dirs` +
    `suggestions`).
    """
    payload, calls = _run(
        _notas_uri(tmp_path),
        vault=tmp_path,
        allowed_roots=lambda: ("00-resources", "notaMala/"),
    )

    error = payload["error"]
    assert error["code"] == "VALIDATION_ERROR"
    assert (details := error["details"]), "the payload carries structured `details`"
    assert details["exists"] is False
    assert details["requested"] == "notaMala/", "names the mistyped root"
    assert "vault_dirs" in details and "suggestions" in details
    assert calls == [_notas_uri(tmp_path)], "converts, but the file is NOT written"
    assert not list((tmp_path / "00-resources").rglob("*.md")), "zero orphan .md files"
    assert not (tmp_path / "notaMala").exists()


def test_refresh_vram_refusal_is_e_insufficient_vram(tmp_path: Path) -> None:
    """beta.26 T04: the shared `_refresh_once` seam raises the typed VRAM refusal.

    The file was already written; the handler answers the typed code (with the
    numbers), never bare `INTERNAL` — a post-fix `index_refresh()` suffices.
    """

    async def fake_convert(_uri: str) -> str:
        return "# Nota convertida\n"

    def vram_refresh() -> dict[str, object]:
        raise embedder.EmbedderInsufficientVramError("out_of_memory", 74, 1765)

    payload = asyncio.run(
        handler.add_source(
            _notas_uri(tmp_path),
            vault_root=lambda: tmp_path,
            convert=fake_convert,
            refresh=vram_refresh,
            embedder_available=lambda: True,
            allowed_roots=lambda: ("00-resources",),
        )
    )

    error = payload["error"]
    assert list(error) == ["code", "message", "fix_hint", "details"]
    assert error["code"] == "E_INSUFFICIENT_VRAM"
    assert error["fix_hint"] == errors.FIX_INSUFFICIENT_VRAM
    assert error["details"] == {"cause": "out_of_memory", "free_mib": 74, "required_mib": 1765}
