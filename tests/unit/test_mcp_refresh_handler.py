"""T3+T8: `index_refresh` handler — report as-is, configured roots and precedences.

Sources of truth:

* tasks/plan.md §6 T3 — `asdict(RefreshReport)` WITHOUT recomputing; `locked:true`
⇒ three zeros and no update; `E_NO_EMBEDDER` precedes `INDEX_EMPTY`;
idempotency; non-blocking handler.
* tasks/todo.md T8 AC (a)-(j) — the configured roots (`INDEXER_DIR`) are
validated at the edge BEFORE the seam (`paths.validate_roots`, pure) ⇒
`VALIDATION_ERROR`, never `INTERNAL` (OM-15); atomic fail-fast (D65);
`VALIDATION_ERROR` precedes `E_NO_EMBEDDER`; the answer keeps the 5
keys and adds `roots`.
* specs/spec-mcp-server.md §Tool `index_refresh`.

Layer decisions, documented:

* The handler does NOT import `tepochcalli_flow.models` nor `app` (they import
`cocoindex`: the architecture test forbids it in `tepochcalli_mcp.tools.*`).
The composition root (`server.py`, exempt) delivers the already-serialized DTO with
`dataclasses.asdict` — the handler returns it AS-IS, untouched counts.
* `refresh` is synchronous and blocking ⇒ the handler runs it with
`asyncio.to_thread` (AC: does not saturate the event loop) and receives the roots already
normalized (vault-relative tuple), not the raw argument.
* **`E_NO_EMBEDDER` seam:** `embedder_available` is an injected seam. The
PRECEDENCE is proven with the fake, without touching `flow/`. The roots edge
runs BEFORE (AC g): a mistyped argument is answered as
`VALIDATION_ERROR` even with the embedder off.
* Tests use a REAL `tmp_path` vault (with `00-resources/` and two
folders) because `validate_roots` demands existence and type: validating with a
fake of `paths` would test the fake, not the edge.
"""

from __future__ import annotations

import asyncio
import json
import threading
from collections.abc import Callable, Sequence
from pathlib import Path

import pytest
from mcp.server.mcpserver.utilities.func_metadata import func_metadata
from tepochcalli_mcp import errors, server
from tepochcalli_mcp.tools import index_refresh as refresh_tool
from tepochcalli_mcp.tools import json_result

WELL_FORMED_REPORT: dict[str, object] = {
    "scanned": 2,
    "indexed": 1,
    "skipped": 1,
    "elapsed_ms": 42,
    "locked": False,
    "roots": ["00-resources"],
}

LOCKED_REPORT: dict[str, object] = {
    "scanned": 0,
    "indexed": 0,
    "skipped": 0,
    "elapsed_ms": 0,
    "locked": True,
    "roots": ["00-resources"],
}


@pytest.fixture
def vault(tmp_path: Path) -> Path:
    """Minimal real vault: the default `00-resources/` exists (the edge demands it)."""
    (tmp_path / "00-resources").mkdir()
    return tmp_path


def _call(
    *,
    vault_root: Path,
    refresh: Callable[[tuple[str, ...]], dict[str, object]],
    embedder_available: Callable[[], bool],
    index_exists: Callable[[], bool],
    default_roots: Callable[[], tuple[str, ...]] = lambda: ("00-resources",),
) -> dict[str, object]:
    """Invoke the handler with no arguments (the seam fixes the set)."""
    return asyncio.run(
        refresh_tool.index_refresh(
            vault_root=lambda: vault_root,
            default_roots=default_roots,
            refresh=refresh,
            embedder_available=embedder_available,
            index_exists=index_exists,
        )
    )


def _const[T](value: T) -> Callable[[], T]:
    """Constant seam for reads the test does not care about."""
    return lambda: value


# --- report as-is (asdict in the composition root) -------------------------------


def test_report_is_returned_tal_cual_with_the_exact_key_order(vault: Path) -> None:
    """The DTO passes intact: order `{scanned,indexed,skipped,elapsed_ms,locked,roots}`."""
    payload = _call(
        vault_root=vault,
        refresh=lambda _roots: WELL_FORMED_REPORT,
        embedder_available=_const(True),
        index_exists=_const(True),
    )

    assert payload is WELL_FORMED_REPORT, "neither recompute nor copy: return as-is"
    assert list(payload) == ["scanned", "indexed", "skipped", "elapsed_ms", "locked", "roots"]


def test_report_counts_are_never_recomputed_even_if_inconsistent(vault: Path) -> None:
    """The handler does NO arithmetic over the report counts.

    The identity `scanned == indexed + skipped` is a Phase 1 guarantee (by
    construction), not the server's: a report with “impossible” counts leaves UNCORRECTED — if
    the handler subtracted, this would fail.
    """
    inconsistent = {
        "scanned": 10,
        "indexed": 3,
        "skipped": 3,
        "elapsed_ms": 0,
        "locked": False,
        "roots": ["00-resources"],
    }

    payload = _call(
        vault_root=vault,
        refresh=lambda _roots: inconsistent,
        embedder_available=_const(True),
        index_exists=_const(True),
    )

    assert payload == inconsistent


def test_locked_report_short_circuits_without_consulting_the_index(vault: Path) -> None:
    """`locked: true` ⇒ three zeros as-is and the index state is NOT consulted.

    Lock acquisition lives INSIDE `refresh_blocking` (Phase 1):
    the `refresh` seam IS invoked —it decides not to run an update—, but the
    handler must not look at the index of a refresh that did not run.
    """
    consulted: list[str] = []

    def _index_exists() -> bool:
        consulted.append("index_exists")
        return False

    payload = _call(
        vault_root=vault,
        refresh=lambda _roots: LOCKED_REPORT,
        embedder_available=_const(True),
        index_exists=_index_exists,
    )

    assert payload == LOCKED_REPORT
    assert payload["locked"] is True
    assert (payload["scanned"], payload["indexed"], payload["skipped"]) == (0, 0, 0)
    assert consulted == [], "the index state is not consulted with the lock held"


# --- index roots: ONLY those declared by the user (INDEXER_DIR) --------------


def test_default_roots_are_00_resources(vault: Path) -> None:
    """AC (a): default seam ⇒ `("00-resources",)` — the product default."""
    seen: list[tuple[str, ...]] = []

    def _refresh(roots: tuple[str, ...]) -> dict[str, object]:
        seen.append(roots)
        return WELL_FORMED_REPORT

    payload = _call(
        vault_root=vault,
        refresh=_refresh,
        embedder_available=_const(True),
        index_exists=_const(True),
    )

    assert seen == [("00-resources",)]
    assert payload["roots"] == ["00-resources"]


def test_default_roots_come_from_the_seam_not_from_the_literal(
    vault: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """The edge validates the seam's roots (`config.indexer_roots`), not a literal.

    `INDEXER_DIR` is declared in `opencode.json`; the handler does not repeat the literal
    `("00-resources",)` — it receives it via seam, just like `last_refresh_roots`.
    """
    (vault / "materiales").mkdir()
    validated: list[Sequence[str] | None] = []
    real_validate_roots = refresh_tool.paths.validate_roots

    def _spy(directories: Sequence[str] | None, vault_root: Path) -> tuple[str, ...]:
        validated.append(directories)
        return real_validate_roots(directories, vault_root)

    monkeypatch.setattr(refresh_tool.paths, "validate_roots", _spy)
    seen: list[tuple[str, ...]] = []

    def _refresh(roots: tuple[str, ...]) -> dict[str, object]:
        seen.append(roots)
        return {**WELL_FORMED_REPORT, "roots": list(roots)}

    payload = _call(
        vault_root=vault,
        refresh=_refresh,
        embedder_available=_const(True),
        index_exists=_const(True),
        default_roots=_const(("materiales",)),
    )

    assert validated == [("materiales",)], "the edge validates the seam's root as-is"
    assert seen == [("materiales",)]
    assert payload["roots"] == ["materiales"]


def test_no_arguments_index_the_configured_two_roots(vault: Path) -> None:
    """With no arguments on the wire, EXACTLY the configured set is indexed."""
    (vault / "materiales").mkdir()
    (vault / "documentos").mkdir()
    seen: list[tuple[str, ...]] = []

    def _refresh(roots: tuple[str, ...]) -> dict[str, object]:
        seen.append(roots)
        return {**WELL_FORMED_REPORT, "roots": list(roots)}

    payload = _call(
        vault_root=vault,
        refresh=_refresh,
        embedder_available=_const(True),
        index_exists=_const(True),
        default_roots=_const(("materiales", "documentos")),
    )

    assert seen == [("materiales", "documentos")]
    assert payload["roots"] == ["materiales", "documentos"]


def test_removed_directories_argument_is_ignored_by_the_sdk(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """The removed argument has NO effect: the SDK discards unknown keys.

    `FuncMetadata.validate_arguments` does `model_validate` over an empty signature
    and `model_dump_one_level`; `{"directories": [...]}` is discarded and the tool is
    called with no arguments ⇒ it indexes the set declared in `INDEXER_DIR`, not what was
    requested. If a future SDK version rejected it, this test would expose it
    (validation would fail). No error-returning guard is added: the safe failure
    —indexing the declared set— is already the correct behaviour.
    """
    (tmp_path / "00-resources").mkdir()
    (tmp_path / "documentos").mkdir()
    monkeypatch.setenv("TEPOCHCALLI_VAULT_ROOT", str(tmp_path))
    monkeypatch.setenv("INDEXER_DIR", "00-resources")
    seen: list[tuple[str, ...]] = []

    def _refresh(roots: tuple[str, ...]) -> dict[str, object]:
        seen.append(roots)
        return {**WELL_FORMED_REPORT, "roots": list(roots)}

    monkeypatch.setattr(server, "_refresh_once", _refresh)
    monkeypatch.setattr(server, "_embedder_available", lambda: True)
    monkeypatch.setattr(server, "_index_exists", lambda: True)

    meta = func_metadata(server.index_refresh)
    kwargs = meta.validate_arguments({"directories": ["documentos"]})
    assert kwargs == {}, "the SDK discards the unknown key (empty signature)"
    result = asyncio.run(meta.call_fn(server.index_refresh, True, kwargs))
    payload = json.loads(result.content[0].text)

    assert seen == [("00-resources",)], "it indexes the configured set, not the requested one"
    assert payload["roots"] == ["00-resources"]


def test_configured_roots_are_normalized_and_forwarded_to_the_seam(vault: Path) -> None:
    """AC (d): the validated roots (vault-relative) reach the engine as-is."""
    (vault / "materiales").mkdir()
    (vault / "documentos").mkdir()
    seen: list[tuple[str, ...]] = []

    def _refresh(roots: tuple[str, ...]) -> dict[str, object]:
        seen.append(roots)
        return {**WELL_FORMED_REPORT, "roots": list(roots)}

    payload = _call(
        vault_root=vault,
        refresh=_refresh,
        embedder_available=_const(True),
        index_exists=_const(True),
        default_roots=_const(("materiales", "documentos")),
    )

    assert seen == [("materiales", "documentos")]
    assert payload["roots"] == ["materiales", "documentos"]


def test_missing_root_is_validation_error_before_the_seam(vault: Path) -> None:
    """AC (b)/(h): nonexistent root in the seam ⇒ `VALIDATION_ERROR` — never `INTERNAL`.

    The pre-check runs at the edge BEFORE the seam: the engine's `walk_dir` would
    raise `ValueError` and the `internal_guard` would turn it `INTERNAL` (OM-15).
    """
    (vault / "documentos").mkdir()
    calls: list[tuple[str, ...]] = []

    payload = _call(
        vault_root=vault,
        refresh=lambda roots: calls.append(roots) or WELL_FORMED_REPORT,
        embedder_available=_const(True),
        index_exists=_const(True),
        default_roots=_const(("Documentos",)),
    )

    assert payload["error"]["code"] == "VALIDATION_ERROR"
    assert payload["error"]["details"] == {
        "requested": "Documentos",
        "exists": False,
        "suggestions": ["documentos"],
        "vault_dirs": ["00-resources", "documentos"],
    }
    assert calls == [], "a bad root must not reach the engine"


def test_one_bad_root_among_three_indexes_nothing(vault: Path) -> None:
    """AC (h)/D65: atomic fail-fast — one bad root ⇒ the others are not indexed either."""
    (vault / "materiales").mkdir()
    (vault / "documentos").mkdir()
    calls: list[tuple[str, ...]] = []

    payload = _call(
        vault_root=vault,
        refresh=lambda roots: calls.append(roots) or WELL_FORMED_REPORT,
        embedder_available=_const(True),
        index_exists=_const(True),
        default_roots=_const(("materiales", "documentos", "no-existe")),
    )

    assert payload["error"]["code"] == "VALIDATION_ERROR"
    assert payload["error"]["details"]["requested"] == "no-existe"  # type: ignore[index]
    assert calls == [], "atomic failure: no root is indexed if one fails"


def test_validation_error_precedes_e_no_embedder(vault: Path) -> None:
    """AC (g): the configuration is judged BEFORE looking at the provider."""
    payload = _call(
        vault_root=vault,
        refresh=lambda _roots: WELL_FORMED_REPORT,
        embedder_available=_const(False),
        index_exists=_const(False),
        default_roots=_const(("no-existe",)),
    )

    assert payload["error"]["code"] == "VALIDATION_ERROR", (
        "a mistyped root is correctable: `E_NO_EMBEDDER` does not cover it"
    )


def test_escaped_root_is_validation_error_not_internal(vault: Path) -> None:
    """`..` outside the vault ⇒ `VALIDATION_ERROR` at the edge (B′ boundary)."""
    payload = _call(
        vault_root=vault,
        refresh=lambda _roots: WELL_FORMED_REPORT,
        embedder_available=_const(True),
        index_exists=_const(True),
        default_roots=_const(("../fuera",)),
    )

    assert payload["error"]["code"] == "VALIDATION_ERROR"


# --- precedence: E_NO_EMBEDDER > INDEX_EMPTY ----------------------------------------


def test_no_embedder_precedes_index_empty_and_skips_the_refresh(vault: Path) -> None:
    """With no embedder → `E_NO_EMBEDDER` BEFORE refreshing and without looking at the index."""
    calls: list[str] = []

    def _refresh(_roots: tuple[str, ...]) -> dict[str, object]:
        calls.append("refresh")
        return WELL_FORMED_REPORT

    payload = _call(
        vault_root=vault,
        refresh=_refresh,
        embedder_available=_const(False),
        index_exists=_const(False),
    )

    assert payload == errors.no_embedder()
    assert payload["error"]["code"] == "E_NO_EMBEDDER"
    assert calls == [], "with no embedder the Δ cycle does not run (precedence)"


def test_index_empty_when_the_refresh_leaves_no_index(vault: Path) -> None:
    """With an embedder and no table after the refresh → legacy `INDEX_EMPTY`."""
    payload = _call(
        vault_root=vault,
        refresh=lambda _roots: WELL_FORMED_REPORT,
        embedder_available=_const(True),
        index_exists=_const(False),
    )

    assert payload == errors.index_empty()


# --- do not block the event loop ---------------------------------------------------------


def test_refresh_runs_in_a_worker_thread_not_on_the_event_loop(vault: Path) -> None:
    """`asyncio.to_thread`: the blocking cycle NEVER runs on the loop thread."""
    loop_thread = threading.get_ident()
    refresh_thread: list[int] = []

    def _refresh(_roots: tuple[str, ...]) -> dict[str, object]:
        refresh_thread.append(threading.get_ident())
        return WELL_FORMED_REPORT

    payload = _call(
        vault_root=vault,
        refresh=_refresh,
        embedder_available=_const(True),
        index_exists=_const(True),
    )

    assert payload == WELL_FORMED_REPORT
    assert refresh_thread and refresh_thread[0] != loop_thread, (
        f"refresh ran on the event-loop thread ({loop_thread}): it would saturate the server"
    )


# --- the shared guard (G1) also covers this handler --------------------------------


def test_unexpected_refresh_failure_is_canonical_internal(vault: Path) -> None:
    """An unexpected Δ-cycle failure → canonical `INTERNAL` with `is_error = true`."""

    def _refresh(_roots: tuple[str, ...]) -> dict[str, object]:
        raise RuntimeError("update revienta con detalle privado")

    payload = _call(
        vault_root=vault,
        refresh=_refresh,
        embedder_available=_const(True),
        index_exists=_const(True),
    )

    result = json_result(payload)
    assert result.is_error is True
    error = json.loads(result.content[0].text)["error"]
    assert list(error) == ["code", "message", "details"]
    assert error["code"] == "INTERNAL"
    assert "detalle privado" not in error["message"]


def test_failed_embedder_seam_is_canonical_internal_not_a_crash(vault: Path) -> None:
    """The precedence seam also lives under the guard (config startup)."""

    def _available() -> bool:
        raise OSError("tepochcalli.toml ilegible")

    payload = _call(
        vault_root=vault,
        refresh=lambda _roots: WELL_FORMED_REPORT,
        embedder_available=_available,
        index_exists=_const(True),
    )

    assert payload["error"]["code"] == "INTERNAL"
    assert "ilegible" not in str(payload["error"]["message"])
