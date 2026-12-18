"""T3: `index_refresh` end-to-end — Δ cycle over stdio, lock and zero network (plan §6).

Sources of truth:

* tasks/plan.md §6 T3 AC — `asdict(RefreshReport)` as-is with the exact order;
`locked:true` ⇒ three zeros with no update; idempotency (`indexed: 0`); zero-network /
zero-LLM canary; `just quality` with Phase 1 intact.
* specs/spec-mcp-server.md §Tool `index_refresh`.
* `tests/integration/test_delta.py` (Phase 1) — the complete sequence
creates→modifies→deletes→idempotency with its exact counts
((2,2,0) → (3,1,2) → (3,1,2) → (2,0,2) → (2,0,2), `test_delta.py:414/:429`
for modify/delete). Here the journey is REDUCED to 3 passes over the wire
(P1-2, owner's order 2026-11-16): `initial` (2,2,0), `add` (3,1,2) and
`idempotent` (indexed 0) — `modify`/`delete` are not repeated at tool level:
their counts are already covered by the flow level and no spec AC
(`spec-mcp-server` §Tool `index_refresh` / §Testing) demands seeing them over the
wire.

Test decisions, documented:

* **Server as a SUBPROCESS over stdio** with its own `TEPOCHCALLI_VAULT_ROOT`
(same pattern as `test_mcp_server._running_server`): cocoindex's global
environment admits no two vaults in the same process (T9 probe), and so the
tool is exercised AS THE HARNESS SEES IT.
* **Zero-network canary = `tests/support/nonet/sitecustomize.py`** injected
via `PYTHONPATH` into the child: any AF_INET/AF_INET6 `connect` RAISES
`OSError` ⇒ the refresh would answer `INTERNAL` and every success test would fail
(self-demanding). An LLM API call IS an outbound connection, so
ONE guard covers “zero network and zero LLM” (Phase 1's M3(b) pattern). The model
is warmed BEFORE (subprocess with network allowed: cold it downloads once;
afterwards `HF_HUB_OFFLINE=1` + canary).
* **Two lock tests, what each does** (split of T3's AC):
1. `test_retained_lock…` DETERMINISTIC (one child) — **the AC anchor**: the
parent holds the flock while the child server attempts the refresh;
asserts `locked:true`, three zeros and a byte-for-byte snapshot of `db/` with NO
writes (mechanics identical to Phase 1's lock test, exercising
the tool). The double-write prohibition and `locked:true` live HERE
and cannot flake.
2. `test_two_concurrent_refreshes_both_yield_locked…` — TWO simultaneous stdio sessions
(`asyncio.gather`) against the lock HELD BY THE PARENT:
both must answer `locked:true` with zeros and without writing. The
overlap is guaranteed by the kernel `flock`, not the clock.
**History (rework after the lead gate):** the original version demanded
“exactly ONE locked” between two RACING children — that presupposes their
updates overlap in time, something neither the contract nor the scheduler
guarantees; in the independent gate it failed with `(2,0,2)/(2,0,2)` (no
overlap: both unlocked). No assertion of this suite depends on the
clock anymore: the clock race was removed, the CONCURRENT view is kept
with the parent's lock as deterministic guarantee.
* The `journey` (3 steps in ONE session) keeps the server alive between calls
— model loading is amortized and the child, not the parent, sees mtimes/Δ.
* **LINKED model cache, not re-warmed** (P0-2): the 3 tests with their own
`tmp_path` (`INDEXER_DIR` ×2 and empty directory) use
`link_model_cache(tmp_path, resolve_model_cache())` — the same link to the
warm cache `test_delta`/`test_change_detection` already use— instead of
launching another `warm_model` (a subprocess importing `sentence_transformers` and
loading ~470 MB already present in cache: 40-85 s measured per call). The child
sees EXACTLY the same env `warm_model` would give (symlink
`.tepochcalli/models` + stable snapshot + `HF_HUB_OFFLINE=1` via
`server_env`); the cold-download window is opened by the
`refresh_vault` fixture (`warm_model` in the journey, the module's first test).
"""

from __future__ import annotations

import asyncio
import json
from pathlib import Path

import pytest
from mcp import ClientSession
from model_cache import link_model_cache, resolve_model_cache
from support.mcp_server import running_server, server_env, warm_model
from tepochcalli_flow import app as flow_app
from tepochcalli_flow import citation
from tepochcalli_mcp import errors

REPORT_FIELDS = ["scanned", "indexed", "skipped", "elapsed_ms", "locked", "roots"]
"""Exact order of `asdict(RefreshReport)` — §Tool `index_refresh` contract."""

ALPHA = (
    "# Alpha — notas iniciales\n\n"
    "Primer fichero del vault T3: dos párrafos de prosa para que el segmentador "
    "produzca chunks con cita completa y el ciclo delta tenga algo que indexar.\n\n"
    "## Sección beta\n\n"
    "Segundo párrafo de alpha con métricas, cohorte y seguimiento de referencia.\n"
)
BETA = (
    "# Beta — segunda nota\n\n"
    "Fichero estable del vault T3: no se toca en ningún paso, así que siempre "
    "aparece como skipped una vez indexado.\n"
)
GAMMA = (
    "# Gamma — nota añadida\n\n"
    "Creado en el paso `add`: un archivo que entra al índice dentro del mismo "
    "journey (modify/delete viven en el nivel flow, test_delta.py).\n"
)


async def _call_refresh(session: ClientSession) -> dict[str, object]:
    """`index_refresh` over stdio: parsed payload with the contract's exact order."""
    result = await session.call_tool("index_refresh", {})
    assert not result.is_error, f"index_refresh failed (network? guard?): {result.content[0].text}"
    report = json.loads(result.content[0].text)
    assert list(report) == REPORT_FIELDS, list(report)
    return report


async def _call_refresh_raw(session: ClientSession) -> tuple[bool, dict[str, object]]:
    """`index_refresh()` over stdio with no arguments: `(is_error, payload)` with no.

    success demanded.
    """
    result = await session.call_tool("index_refresh", {})
    return bool(result.is_error), json.loads(result.content[0].text)


def _counts(report: dict[str, object]) -> tuple[int, int, int]:
    """Return `(scanned, indexed, skipped)` — Phase 1's exact triplet."""
    return (report["scanned"], report["indexed"], report["skipped"])  # type: ignore[return-value]


def _assert_contract(report: dict[str, object]) -> None:
    """Exact order, types and the identity `scanned == indexed + skipped` (Phase 1)."""
    assert list(report) == REPORT_FIELDS, list(report)
    scanned, indexed, skipped = _counts(report)
    assert isinstance(scanned, int) and isinstance(indexed, int) and isinstance(skipped, int)
    assert scanned == indexed + skipped, report
    assert isinstance(report["locked"], bool)
    assert isinstance(report["elapsed_ms"], int) and report["elapsed_ms"] >= 0


def _tree_snapshot(root: Path) -> dict[str, tuple[int, int | None]]:
    """`(mtime_ns, size)` per relative path — detects any write."""
    if not root.exists():
        return {}
    return {
        str(path.relative_to(root)): (
            path.stat().st_mtime_ns,
            path.stat().st_size if path.is_file() else None,
        )
        for path in sorted(root.rglob("*"))
    }


@pytest.fixture(scope="module")
def refresh_vault(tmp_path_factory: pytest.TempPathFactory) -> tuple[Path, Path]:
    """T3 vault of 2 md files with the model warmed, WITHOUT indexing.

    The journey's first refresh is done by the TOOL, as in production.
    """
    vault = tmp_path_factory.mktemp("vault-t3")
    resources = vault / citation.RESOURCES_DIR
    resources.mkdir(parents=True)
    (resources / "alpha.md").write_text(ALPHA, encoding="utf-8")
    (resources / "beta.md").write_text(BETA, encoding="utf-8")

    models_link = warm_model(vault)
    return vault, models_link


# --- journey: creates → adds → idempotency (3 steps, 1 session; P1-2) ---------------


def test_journey_creates_adds_and_stays_idempotent(
    refresh_vault: tuple[Path, Path],
) -> None:
    """`initial → add → idempotent` through the tool, with its exact counts.

    `modify`/`delete` are NOT repeated over the wire (P1-2): their exact counts
    ((3,1,2) and (2,0,2)) are covered by the flow level in `test_delta.py:414/:429`
    over the SAME `RefreshReport`, and no `spec-mcp-server` AC
    (§Tool `index_refresh` / §Testing) demands seeing them on the wire. This journey
    keeps the per-pass contract, `add`'s exact count and
    idempotency (2nd pass with no changes ⇒ `indexed 0`).
    """
    vault, models_link = refresh_vault
    resources = vault / citation.RESOURCES_DIR
    env = server_env(vault, models_link)

    async def journey() -> list[dict[str, object]]:
        reports: list[dict[str, object]] = []
        async with running_server(env) as session:
            reports.append(await _call_refresh(session))  # initial: indexes the 2 files
            (resources / "gamma.md").write_text(GAMMA, encoding="utf-8")
            reports.append(await _call_refresh(session))  # add
            reports.append(await _call_refresh(session))  # idempotent
        return reports

    initial, added, idempotent = asyncio.run(journey())

    for report in (initial, added, idempotent):
        _assert_contract(report)
        assert report["locked"] is False

    assert _counts(initial) == (2, 2, 0), "the tool's first refresh indexes the 2 md"
    assert _counts(added) == (3, 1, 2), "add: ONLY gamma is (re)written"
    assert idempotent["indexed"] == 0, "2nd pass with no changes: indexed 0 (idempotency)"
    assert idempotent["scanned"] == idempotent["skipped"]


# --- lock 1/2: DETERMINISTIC hold in the parent ---------------------------------


def test_retained_lock_returns_zeros_and_writes_nothing(
    refresh_vault: tuple[Path, Path],
) -> None:
    """DETERMINISTIC: the parent holds the flock ⇒ the tool answers `locked:true`.

    Covers the AC “locked ⇒ no update and three zeros” WITHOUT depending on races:
    a byte-for-byte snapshot of `.tepochcalli/db/` before/after proves the
    blocked refresh wrote nothing (same mechanics as Phase 1's lock test,
    now exercising `index_refresh` over stdio).
    """
    vault, models_link = refresh_vault
    lock_fd = flow_app._acquire_refresh_lock(vault)
    assert lock_fd is not None, "nobody held the lock: the acquire must succeed"
    try:
        db_snapshot = _tree_snapshot(vault / ".tepochcalli" / "db")
        env = server_env(vault, models_link)

        async def locked_call() -> dict[str, object]:
            async with running_server(env) as session:
                return await _call_refresh(session)

        report = asyncio.run(locked_call())
    finally:
        flow_app._release_refresh_lock(lock_fd)

    _assert_contract(report)
    assert report["locked"] is True
    assert _counts(report) == (0, 0, 0), "blocked refresh: zero in the three counts"
    assert _tree_snapshot(vault / ".tepochcalli" / "db") == db_snapshot, (
        "the blocked refresh must NOT write a single byte in db/"
    )


# --- lock 2/2: concurrency WITHOUT a clock (deterministic) -------------------------------------


def test_two_concurrent_refreshes_both_yield_locked_and_write_nothing(
    refresh_vault: tuple[Path, Path],
) -> None:
    """Deterministic CONCURRENT view: TWO sessions at once against the held lock.

    The parent holds the `flock` (`flow_app._acquire_refresh_lock`) BEFORE
    launching the two sessions and only releases it after receiving both answers:
    whether the children overlap in time or not stops mattering — the
    kernel guarantees NONE can acquire, so always, on any
    machine, both answers are `locked:true` with three zeros and `db/` stays
    byte for byte intact. Zero overlap-conditioned assertions.

    **Why not “exactly one locked”** (rework after the gate): that form
    was a clock race — it demands the two children's updates
    overlap; with a fully memoized vault the second entered when the
    first had already released the lock (`(2,0,2)/(2,0,2)`, 1 failed in the
    independent run). A flake in the correctness suite is worse than a
    test that does not exist.

    **Split of T3's AC:** the double-write prohibition and
    `locked:true ⇒ three zeros` are carried by `test_retained_lock_returns_zeros_and_
    writes_nothing` (the deterministic anchor, with no concurrency); THIS test adds
    the view of TWO simultaneous stdio sessions over the same vault/lock —
    isolation between sessions, full contract in both answers and zero
    writes while someone holds. The journey carries counts and
    idempotency.
    """
    vault, models_link = refresh_vault
    lock_fd = flow_app._acquire_refresh_lock(vault)
    assert lock_fd is not None, "nobody held the lock: the acquire must succeed"
    try:
        db_snapshot = _tree_snapshot(vault / ".tepochcalli" / "db")
        env = server_env(vault, models_link)

        async def both() -> list[dict[str, object]]:
            async with running_server(env) as first, running_server(env) as second:
                return list(await asyncio.gather(_call_refresh(first), _call_refresh(second)))

        first_report, second_report = asyncio.run(both())
    finally:
        flow_app._release_refresh_lock(lock_fd)

    for report in (first_report, second_report):
        _assert_contract(report)
        assert report["locked"] is True, "the parent's flock is kernel: nobody can acquire"
        assert _counts(report) == (0, 0, 0), "blocked refresh: zero in the three counts"
    assert _tree_snapshot(vault / ".tepochcalli" / "db") == db_snapshot, (
        "neither session wrote in db/ while the parent held"
    )


# --- payload hygiene -------------------------------------------------------------------------


def test_refresh_never_creates_payload_db_and_models() -> None:
    """No refresh of this module materializes `db/` nor `models/` in the payload."""
    payload = Path(__file__).parents[2] / "obsidian-workspace" / ".tepochcalli"
    assert not (payload / "db").exists()
    assert not (payload / "models").exists()


# --- T6: the refresh's litellm route ------------------------------------------------------


def test_refresh_without_api_key_for_litellm_reports_e_api_auth(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """`litellm` config WITHOUT the key ⇒ canonical `E_API_AUTH` — no network, no key value.

    The flow fails in ITS factory with the typed missing-key error BEFORE
    any API call (local check of `env_name_api_key`);
    `server._refresh_once` translates it to the server's domain exception and
    `index_refresh` answers the `E_*` dialect. The child runs with this module's
    `nonet` canary: any real dial would turn it into `INTERNAL`
    and the test would fail on its own (self-demanding).
    """
    config_dir = tmp_path / ".tepochcalli"
    config_dir.mkdir(parents=True)
    (tmp_path / citation.RESOURCES_DIR).mkdir()  # the default requires the root (T8)
    (config_dir / "tepochcalli.toml").write_text(
        '[embedding]\nprovider = "litellm"\nmodel = "openai/text-embedding-3-small"\n',
        encoding="utf-8",
    )
    monkeypatch.delenv("TEPOCHCALLI_EMBED_API_KEY", raising=False)
    env = server_env(tmp_path)

    async def go() -> dict[str, object]:
        async with running_server(env) as session:
            result = await session.call_tool("index_refresh", {})
            assert result.is_error, "with no key it must answer a canonical error, not a report"
            return json.loads(result.content[0].text)

    payload = asyncio.run(go())

    error = payload["error"]
    assert list(error) == ["code", "message", "fix_hint"]
    assert error["code"] == "E_API_AUTH"
    assert "TEPOCHCALLI_EMBED_API_KEY" in error["message"], "names the variable, not a value"
    assert error["fix_hint"] == errors.FIX_API_AUTH
    assert "sk-" not in json.dumps(payload)


# --- roots: ONLY those declared by the user in `INDEXER_DIR` (D42/D44/D65/D67) ----------


def test_indexer_dir_indexes_two_roots_recursively_and_reports_them(tmp_path: Path) -> None:
    """Two roots in `INDEXER_DIR` ⇒ both are indexed; `roots` and `rag_status` declare them."""
    (tmp_path / citation.RESOURCES_DIR).mkdir()
    (tmp_path / citation.RESOURCES_DIR / "nota.md").write_text(
        "# Nota por omisión\n\nNo entra: `INDEXER_DIR` declara otras raíces.\n", encoding="utf-8"
    )
    (tmp_path / "materiales" / "1-geografia").mkdir(parents=True)
    (tmp_path / "materiales" / "1-geografia" / "clima.md").write_text(
        "# Clima\n\nLa aridez del altiplano condiciona el calendario agrícola.\n", encoding="utf-8"
    )
    (tmp_path / "documentos" / "pdf").mkdir(parents=True)
    (tmp_path / "documentos" / "pdf" / "articulo.md").write_text(
        "# Artículo\n\nTexto bajo documentos/pdf: la recursión debe alcanzarlo.\n", encoding="utf-8"
    )
    models_link = link_model_cache(tmp_path, resolve_model_cache())
    env = {**server_env(tmp_path, models_link), "INDEXER_DIR": "materiales,documentos"}

    async def go() -> tuple[dict[str, object], dict]:
        async with running_server(env) as session:
            report = await _call_refresh(session)
            result = await session.call_tool("rag_status", {})
            assert not result.is_error, result.content[0].text
            return report, json.loads(result.content[0].text)

    report, status = asyncio.run(go())

    _assert_contract(report)
    assert report["roots"] == ["materiales", "documentos"]
    assert _counts(report) == (2, 2, 0), "only the two declared roots (00-resources stays out)"
    assert status["index"]["last_refresh_roots"] == ["materiales", "documentos"]
    assert status["index"]["available_roots"] == ["00-resources", "documentos", "materiales"]


def test_indexer_dir_env_supplies_the_default_roots(tmp_path: Path) -> None:
    """`INDEXER_DIR` of `opencode.json` ⇒ argument-less `index_refresh()` indexes those roots.

    The declaration lives in the process environment (string→string, multi-value
    comma-separated), not in the toml nor in a call argument.
    """
    (tmp_path / "materiales").mkdir()
    (tmp_path / "documentos").mkdir()
    (tmp_path / "materiales" / "clima.md").write_text(
        "# Clima\n\nLa aridez del altiplano condiciona el calendario agrícola.\n", encoding="utf-8"
    )
    (tmp_path / "documentos" / "articulo.md").write_text(
        "# Artículo\n\nTexto bajo documentos: debe entrar por `INDEXER_DIR`.\n", encoding="utf-8"
    )
    models_link = link_model_cache(tmp_path, resolve_model_cache())
    env = {**server_env(tmp_path, models_link), "INDEXER_DIR": "materiales,documentos"}

    async def go() -> dict[str, object]:
        async with running_server(env) as session:
            return await _call_refresh(session)

    report = asyncio.run(go())

    _assert_contract(report)
    assert report["roots"] == ["materiales", "documentos"]
    assert _counts(report) == (2, 2, 0), "both environment roots, recursively"


def test_missing_root_in_indexer_dir_is_validation_error_and_indexes_nothing(
    tmp_path: Path,
) -> None:
    """Nonexistent root in `INDEXER_DIR` ⇒ `VALIDATION_ERROR` (never `INTERNAL`), zero rows.

    No model: the edge runs before `E_NO_EMBEDDER` and before the engine,
    so the model pool is untouched (the `nonet` canary confirms it) and no
    `db/` is created — zero new rows.
    """
    (tmp_path / "materiales").mkdir()
    (tmp_path / "documentos").mkdir()
    (tmp_path / "materiales" / "x.md").write_text("# X\n\nMaterial existente.\n", encoding="utf-8")
    env = {**server_env(tmp_path), "INDEXER_DIR": "materiales,Documentos"}

    async def go() -> tuple[bool, dict[str, object]]:
        async with running_server(env) as session:
            return await _call_refresh_raw(session)

    is_error, payload = asyncio.run(go())

    assert is_error is True
    error = payload["error"]
    assert error["code"] == "VALIDATION_ERROR"
    assert error["details"] == {
        "requested": "Documentos",
        "exists": False,
        "suggestions": ["documentos"],
        "vault_dirs": ["documentos", "materiales"],
    }
    assert not (tmp_path / ".tepochcalli" / "db").exists(), (
        "atomic fail-fast: one bad root leaves no half-done indexing behind"
    )


def test_empty_directory_is_not_an_error(tmp_path: Path) -> None:
    """Empty directory ⇒ `ok` with `scanned: 0` — the agent does not read it as a failure."""
    (tmp_path / citation.RESOURCES_DIR).mkdir()
    models_link = link_model_cache(tmp_path, resolve_model_cache())
    env = server_env(tmp_path, models_link)

    async def go() -> dict[str, object]:
        async with running_server(env) as session:
            return await _call_refresh(session)

    report = asyncio.run(go())

    _assert_contract(report)
    assert _counts(report) == (0, 0, 0)
    assert report["roots"] == [citation.RESOURCES_DIR]
