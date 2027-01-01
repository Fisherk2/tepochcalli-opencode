"""T5: `add_source` end-to-end — file:, local http, collision, D16 and lock, over stdio (plan §6).

Sources of truth:

* tasks/plan.md §6 T5 AC + “Verify” — `file:` positives (Inside the vault)
→ file in `00-resources/_inbox/` with frontmatter + chunk indexed with the
correct `source_path`; negatives: traversal in `subdir`, absolute `subdir`,
non-convertible format ⇒ `SOURCE_UNREACHABLE`, `file:` outside
the vault ⇒ rejected.
* Phase 2 review (2026-10-27, SSRF): `http(s)` against internal-network hosts
(loopback included — the former local HTTP server is NO LONGER an accepted case)
⇒ `VALIDATION_ERROR` WITHOUT fetch (`paths` denylist).
* specs/spec-markitdown.md §Testing (same positives/negatives) and
§Channel security; specs/spec-mcp-server.md §Tool `add_source` (exact
shape, 4 fields in `indexed`, WITHOUT `locked`).
* D16 (docs/WORKFLOW.md §8): `file:` outside the vault ⇒ `VALIDATION_ERROR`.

Test decisions, documented (T3 patterns):

* **Server as a SUBPROCESS over stdio** with its own `TEPOCHCALLI_VAULT_ROOT`:
the tool is exercised AS THE HARNESS SEES IT. The model is warmed ONCE
(module fixture) because `add_source`'s INTERNAL refresh indexes the
written file — the embedder is real, not simulated.
* **`nonet` canary ALWAYS** (`tests/support/nonet/sitecustomize.py`):
any AF_INET `connect` raises `OSError`. Phase 2 review (SSRF
2026-10-27): there is no longer a loopback exception — the denylist rejects
`http://127.0.0.1` at the edge (no fetch), and the canary protects ALL
tests of this module.
* **Deterministic ENGINE_LOCKED** (no clock, G1 drip): the PARENT holds the
refresh `flock` (`flow_app._acquire_refresh_lock`) while the tool
runs — the kernel guarantees the overlap.
* **`converted_at` by PRESENCE only**: no assert depends on the clock
(G1 drip rule: zero time-dependent assertions).
"""

from __future__ import annotations

import asyncio
import json
import os
from pathlib import Path

import pytest
from mcp import ClientSession
from support.mcp_server import running_server, server_env, warm_model
from tepochcalli_flow import app as flow_app
from tepochcalli_flow import citation

INDEXED_FIELDS = ["scanned", "indexed", "skipped", "elapsed_ms"]
"""The 4 fields of the `indexed` sub-object — WITHOUT `locked` (frozen §5 contract)."""

NOTAS = (
    "# Nota de staging para T5\n\n"
    "Texto distintivo para la busqueda: cohorte pediatria t5xyz-2026 con "
    "metricas de seguimiento y resultados observados en la muestra.\n"
)


async def _call_add_source(
    session: ClientSession, uri: str, subdir: str | None = None
) -> tuple[dict[str, object], bool]:
    """`add_source` over stdio: `(parsed payload, is_error)` — contract shape or error."""
    arguments: dict[str, object] = {"uri": uri}
    if subdir is not None:
        arguments["subdir"] = subdir
    result = await session.call_tool("add_source", arguments)
    return json.loads(result.content[0].text), result.is_error


def _frontmatter_fields(text: Path) -> dict[str, str]:
    """Extract `source_uri`/`converted_at` from the written frontmatter (no YAML dep)."""
    lines = text.read_text(encoding="utf-8").splitlines()
    assert lines[0] == "---", "the converted file MUST open with frontmatter"
    fields: dict[str, str] = {}
    for line in lines[1:]:
        if line == "---":
            break
        key, _, value = line.partition(": ")
        fields[key] = value
    return fields


def _tree_snapshot(root: Path) -> dict[str, tuple[int, int | None]]:
    """`(mtime_ns, size)` per relative path — detects any write (T3 pattern)."""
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
def source_vault(tmp_path_factory: pytest.TempPathFactory) -> tuple[Path, Path]:
    """T5 vault with `00-resources/`, staging outside the resource and warmed model.

    WITHOUT indexing.
    """
    vault = tmp_path_factory.mktemp("vault-t5")
    (vault / citation.RESOURCES_DIR).mkdir()
    staging = vault / "staging"
    staging.mkdir()
    (staging / "notas.md").write_text(NOTAS, encoding="utf-8")
    (staging / "datos.bin").write_bytes(os.urandom(64))

    models_link = warm_model(vault)
    return vault, models_link


def test_add_source_file_writes_frontmatter_and_indexes_the_chunk(
    source_vault: tuple[Path, Path],
) -> None:
    """`file:` inside the vault → exact shape, traceability frontmatter and CITABLE chunk."""
    vault, models_link = source_vault
    env = server_env(vault, models_link)
    uri = (vault / "staging" / "notas.md").as_uri()

    async def journey() -> tuple[dict[str, object], dict[str, object]]:
        async with running_server(env) as session:
            added, is_error = await _call_add_source(session, uri)
            assert not is_error, added
            found = await session.call_tool("search", {"query": "cohorte pediatria t5xyz-2026"})
            assert not found.is_error, found.content[0].text
            return added, json.loads(found.content[0].text)

    added, search = asyncio.run(journey())

    assert list(added) == ["ok", "written_to", "indexed"]
    assert added["ok"] is True
    assert added["written_to"] == "00-resources/_inbox/notas.md"
    assert list(added["indexed"]) == INDEXED_FIELDS
    assert added["indexed"]["indexed"] >= 1, "the internal refresh indexes the written file"

    written = vault / added["written_to"]
    fields = _frontmatter_fields(written)
    assert fields["source_uri"] == json.dumps(uri, ensure_ascii=False)
    assert "converted_at" in fields, "presence, never the value (anti-time rule)"
    assert "t5xyz-2026" in written.read_text(encoding="utf-8")

    assert search["results"], "the just-written chunk must be searchable"
    assert search["results"][0]["source_path"] == added["written_to"]


@pytest.mark.parametrize(
    "uri",
    [
        "http://127.0.0.1:9/articulo.html",  # 127.0.0.0/8 (formerly the ACCEPTED one here)
        "http://localhost/articulo.html",  # loopback by name
        "http://169.254.169.254/latest/meta-data/",  # link-local: cloud metadata
        "http://192.168.1.1/articulo.html",  # 192.168.0.0/16
        "http://usuario@example.org/articulo.html",  # userinfo
    ],
)
def test_ssrf_denylist_rejects_internal_hosts_by_stdio(
    source_vault: tuple[Path, Path], uri: str
) -> None:
    """SSRF denylist over stdio (Phase 2 review 2026-10-27) ⇒ `VALIDATION_ERROR`, zero fetch.

    The URI is rejected at the edge BEFORE markitdown sees anything: neither
    connect nor DNS — under the `nonet` canary (which would block any
    connect) the rejection never reaches the network, and `00-resources/` stays byte
    for byte. Replaces the former `http://127.0.0.1` positive (test_add_source_http_
    from_local_server): with the denylist, EVERY loopback IP is rejected by
    design, and the real-conversion happy path is covered by `file:`
    (the same in-process markitdown converter) and by the handler units.
    """
    vault, models_link = source_vault
    env = server_env(vault, models_link)
    before = _tree_snapshot(vault / citation.RESOURCES_DIR)

    async def call() -> tuple[dict[str, object], bool]:
        async with running_server(env) as session:
            return await _call_add_source(session, uri)

    payload, is_error = asyncio.run(call())

    assert is_error
    assert payload["error"]["code"] == "VALIDATION_ERROR"
    assert (
        "internal-network" in payload["error"]["message"]
        or "userinfo" in payload["error"]["message"]
    ), payload
    assert _tree_snapshot(vault / citation.RESOURCES_DIR) == before, (
        "a rejected internal URI cannot write a single byte"
    )


def test_add_source_twice_gets_the_numeric_suffix(source_vault: tuple[Path, Path]) -> None:
    """Second call with the same name ⇒ `<slug>-2.md` (plan §T5), in the SAME session.

    Uses its OWN slug (`colision`) so as not to depend on ordering against the
    other tests of the module vault (F.I.R.S.T.: independent).
    """
    vault, models_link = source_vault
    (vault / "staging" / "colision.md").write_text(
        "# Colision\n\nFichero propio del test de sufijo numerico.\n", encoding="utf-8"
    )
    env = server_env(vault, models_link)
    uri = (vault / "staging" / "colision.md").as_uri()

    async def twice() -> tuple[object, object]:
        async with running_server(env) as session:
            first, first_error = await _call_add_source(session, uri)
            assert not first_error, first
            second, second_error = await _call_add_source(session, uri)
            assert not second_error, second
            return first["written_to"], second["written_to"]

    first_to, second_to = asyncio.run(twice())

    assert first_to == "00-resources/_inbox/colision.md"
    assert second_to == "00-resources/_inbox/colision-2.md"


def test_file_outside_the_vault_is_rejected_d16(source_vault: tuple[Path, Path]) -> None:
    """D16: `file:` outside the vault ⇒ `VALIDATION_ERROR`; `00-resources/` stays byte for byte."""
    vault, models_link = source_vault
    env = server_env(vault, models_link)
    before = _tree_snapshot(vault / citation.RESOURCES_DIR)

    async def call() -> tuple[dict[str, object], bool]:
        async with running_server(env) as session:
            return await _call_add_source(session, "file:///etc/hostname")

    payload, is_error = asyncio.run(call())

    assert is_error
    assert payload["error"]["code"] == "VALIDATION_ERROR"
    assert _tree_snapshot(vault / citation.RESOURCES_DIR) == before, (
        "the D16 rejection cannot write a single byte"
    )


def test_traversal_and_absolute_subdir_are_rejected(source_vault: tuple[Path, Path]) -> None:
    """`subdir` with `..` or absolute ⇒ `VALIDATION_ERROR`; zero writes inside or outside."""
    vault, models_link = source_vault
    env = server_env(vault, models_link)
    (vault / "staging" / "subdir.md").write_text(
        "# Subdir\n\nFichero propio del test de subdir invalido.\n", encoding="utf-8"
    )
    uri = (vault / "staging" / "subdir.md").as_uri()
    before = _tree_snapshot(vault / citation.RESOURCES_DIR)

    async def calls() -> list[dict[str, object]]:
        async with running_server(env) as session:
            traversal, error_a = await _call_add_source(session, uri, "../escape")
            absolute, error_b = await _call_add_source(session, uri, "/etc")
            assert error_a and error_b
            return [traversal, absolute]

    for payload in asyncio.run(calls()):
        assert payload["error"]["code"] == "VALIDATION_ERROR"
    assert not (vault / "escape").exists()
    assert _tree_snapshot(vault / citation.RESOURCES_DIR) == before, (
        "a rejected subdir cannot write a single byte"
    )


def test_unconvertible_format_maps_to_source_unreachable(source_vault: tuple[Path, Path]) -> None:
    """Binary with no converter ⇒ `SOURCE_UNREACHABLE` with the literal guide; zero writes."""
    vault, models_link = source_vault
    env = server_env(vault, models_link)
    uri = (vault / "staging" / "datos.bin").as_uri()
    before = _tree_snapshot(vault / citation.RESOURCES_DIR)

    async def call() -> tuple[dict[str, object], bool]:
        async with running_server(env) as session:
            return await _call_add_source(session, uri)

    payload, is_error = asyncio.run(call())

    assert is_error
    error = payload["error"]
    assert error["code"] == "SOURCE_UNREACHABLE"
    assert "00-resources/" in error["message"] and "index_refresh" in error["message"]
    assert error["details"]["cause"], "the cause type travels in details (no traceback)"
    assert _tree_snapshot(vault / citation.RESOURCES_DIR) == before, (
        "a failed conversion cannot write a single byte"
    )


def test_missing_resources_root_in_indexer_dir_is_rejected_before_converting(
    tmp_path: Path,
) -> None:
    """`INDEXER_DIR=documentos` with no `00-resources` ⇒ `VALIDATION_ERROR` BEFORE.

    converting/writing.

    Declared-root gate exercised on the WIRE (real server over stdio, no seams): the MCP adds no
    roots to the index, so with no `00-resources` in `INDEXER_DIR` the tool answers
    `details.{requested,allowed,hint}` and NOTHING appears in `00-resources/` — a byte-for-byte
    snapshot of the whole vault proves neither converter nor writing ran. No model: the gate
    precedes `E_NO_EMBEDDER`, so the child runs with the `nonet` canary and no model cache
    (`index_refresh` edge pattern).
    """
    (tmp_path / "documentos").mkdir()
    staging = tmp_path / "staging"
    staging.mkdir()
    (staging / "notas.md").write_text(NOTAS, encoding="utf-8")
    env = {**server_env(tmp_path), "INDEXER_DIR": "documentos"}
    uri = (staging / "notas.md").as_uri()

    def _snapshot_sin_log() -> dict[str, tuple[int, int | None]]:
        # F4.1: the server creates `.tepochcalli/logs/` at startup (a
        # regenerable runtime artefact); that startup write is not the tool.
        return {
            rel: value
            for rel, value in _tree_snapshot(tmp_path).items()
            if rel != ".tepochcalli" and not rel.startswith(".tepochcalli/logs")
        }

    before = _snapshot_sin_log()

    async def call() -> tuple[dict[str, object], bool]:
        async with running_server(env) as session:
            return await _call_add_source(session, uri)

    payload, is_error = asyncio.run(call())

    assert is_error
    error = payload["error"]
    assert error["code"] == "VALIDATION_ERROR"
    assert error["details"]["requested"] == "00-resources"
    assert error["details"]["allowed"] == ["documentos"]
    assert not (tmp_path / citation.RESOURCES_DIR).exists(), "nothing written in 00-resources/"
    assert _snapshot_sin_log() == before, "the gate runs before converting or writing"


def test_locked_refresh_reports_engine_locked_and_keeps_the_file(
    source_vault: tuple[Path, Path],
) -> None:
    """DETERMINISTIC: the parent holds the flock ⇒ `ENGINE_LOCKED`; the file DID land written."""
    vault, models_link = source_vault
    uri = (vault / "staging" / "notas.md").as_uri()
    lock_fd = flow_app._acquire_refresh_lock(vault)
    assert lock_fd is not None, "nobody held the lock: the acquire must succeed"
    env = server_env(vault, models_link)
    try:

        async def call() -> tuple[dict[str, object], bool]:
            async with running_server(env) as session:
                return await _call_add_source(session, uri, "bloqueado")

        payload, is_error = asyncio.run(call())
    finally:
        flow_app._release_refresh_lock(lock_fd)

    assert is_error
    assert payload["error"]["code"] == "ENGINE_LOCKED"
    assert payload["error"]["details"] == {"written_to": "00-resources/bloqueado/notas.md"}
    assert (vault / "00-resources" / "bloqueado" / "notas.md").is_file()


def test_payload_db_and_models_are_never_created_by_the_tool() -> None:
    """No `add_source` of this module materializes `db/` nor `models/` in the payload."""
    payload = Path(__file__).parents[2] / "obsidian-workspace" / ".tepochcalli"
    assert not (payload / "db").exists()
    assert not (payload / "models").exists()
