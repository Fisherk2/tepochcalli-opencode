"""T8: Δ incremental semantics, single-process lock and refresh metrics.

Sources of truth:

* specs/spec-mcp-server.md §Tool `index_refresh` — frozen contract
`{scanned, indexed, skipped, elapsed_ms, locked}` that Phase 2 serializes as
-is; `locked:true` equals having run no update at all.
* specs/spec-rag-engine.md §Incremental semantics — the 2nd pass with no changes does not
rewrite anything (criterion 2, Δ<30s); F5 “never aborts” extended to the TOCTOU
classify→read (CP-B finding #5): a file that disappears or fails
(non-UTF-8) stays COUNTED, not lost in a log.
* tasks/todo.md → T8 AC — the five scenarios (add/modify/delete/idempotency/
lock), lock proven with no WRITES, monotonic clock, typed return without
`Any`, per-file isolation and the two counts that could not lie:
non-UTF-8 file and unreadable directory.

Test decisions, documented on purpose:

* **The whole journey runs in ONE subprocess** (T9 pattern): `refresh_blocking`
uses cocoindex's global environment; successive passes IN THE SAME process
and with the same vault do work (T8 probe), but a call from the
pytest process would reuse the environment already started for ANOTHER vault and
write to the wrong one. The driver runs the complete sequence
(add → modify → delete → idempotency → failures → stale-lock) and emits one JSON
per step with its `RefreshReport`, its rows WITHOUT embedding and the LanceDB
snapshot; tests assert from the parent.
* **The model cache OUTSIDE the repo** (T6/T9 pattern): symlink
`.tepochcalli/models` → the cache `model_cache` resolves (`HF_HOME`
external > T1 spike if it exists > `~/.cache/huggingface`); the payload's
`obsidian-workspace/.tepochcalli/{db,models}` is never created. The spike path
is NOT a requirement: cold (clean runner) the child downloads once
to the external cache, afterwards it runs with `HF_HUB_OFFLINE=1` (T11).
* **Idempotency read from the data plane**: `indexed=0` in the 2nd pass comes from the
`index_file` component (`num_adds + num_reprocesses`), never from the pass total
— the `build_flow` traversal reports `reprocess=1` by design (E2), so
reading the total would lie.
* **The lock is proven by holding it from the parent**: here the
DETERMINISTIC view (stale-lock, `stale` step); the concurrent one — subprocess
blocked ⇒ `locked:true` with three zeros and a byte-for-byte snapshot of
`.tepochcalli/db/` with not the slightest write — lives in
`tests/integration/test_mcp_refresh.py` (`test_retained_lock…` +
`test_two_concurrent_refreshes…`, same kernel `flock`). This module's own
concurrent test was retired at P1-1 (2026-11-16): it repeated
that same assertion with an extra subprocess per run, and its only exclusive
piece (lock-file location) is already pinned by
`tests/unit/test_refresh_lock.py:20`.
"""

from __future__ import annotations

import asyncio
import dataclasses
import inspect
import json
import os
import subprocess
import sys
from dataclasses import dataclass, fields
from pathlib import Path
from typing import Any, get_type_hints

import pytest
from cocoindex.connectors import lancedb

try:
    from model_cache import link_model_cache, offline_env, resolve_model_cache
except ModuleNotFoundError:  # script mode (`--driver`): pytest did not add tests/ to the path
    sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
    from model_cache import link_model_cache, offline_env, resolve_model_cache
from tepochcalli_flow import app as flow_app
from tepochcalli_flow import citation
from tepochcalli_flow import models as flow_models

# Journey contents: short files, ALWAYS of ONE chunk, so that the
# row count per source_path is 1 and comparisons are exact.
ALPHA_V1 = (
    "# Alpha\n\n"
    "La nota alpha cubre citas con offsets de carácter exactos e identidad F1.\n\n"
    "## Sección alpha\n\n"
    "Segundo párrafo de alpha para el chunk bajo el heading padre.\n"
)
ALPHA_V2 = (
    "# Alpha\n\n"
    "CONTENIDO REESCRITO: la segunda versión de alpha demuestra que solo SUS "
    "chunks se rehacen.\n\n"
    "## Sección alpha\n\n"
    "Más texto nuevo de alpha tras la modificación.\n"
)
BETA = "# Beta\n\nLa nota beta describe el walk filtrado y los skips tipados F5.\n"
GAMMA = "# Gamma\n\nLa nota gamma nace en el paso add: solo sus chunks deben aparecer.\n"
SANO = "# Sano\n\nArchivo UTF-8 sano que sí se indexa junto al latin-1 en el mismo refresh.\n"
EFIMERO_V1 = "# Efímero\n\nPrimera versión: se indexa y luego desaparece a mitad de pasada.\n"
EFIMERO_V2 = "# Efímero\n\nSegunda versión (mtime nuevo ⇒ re-ejecución) y después se borra.\n"
LATIN1_BYTES = b"caf\xe9 latin-1: bytes invalidos UTF-8\n"
"""Real Latin-1: 0xe9 is not valid UTF-8 ⇒ `errors='strict'` raises in index_file."""
INTERNA = "# Interna\n\nVive tras un directorio ilegible; jamás debe indexarse.\n"

JOURNEY_TAGS = (
    "initial",
    "add",
    "modify",
    "delete",
    "idempotent",
    "nonutf8",
    "unreadable",
    "efimero-add",
    "vanish",
    "reconcile",
    "stale",
)

EXPECTED_COUNTS = {
    # tag: (scanned, indexed, skipped) — the exact count of each pass (T8).
    # Tally: initial alpha+beta; gamma since add; latin1+healthy since nonutf8;
    # prohibida/ (unreadable dir) + roto.md (broken symlink) since unreadable;
    # efimero since efimero-add and out after reconcile.
    "initial": (2, 2, 0),
    "add": (3, 1, 2),
    "modify": (3, 1, 2),
    "delete": (2, 0, 2),
    "idempotent": (2, 0, 2),
    "nonutf8": (4, 1, 3),
    "unreadable": (6, 0, 6),
    "efimero-add": (7, 1, 6),
    "vanish": (7, 0, 7),
    "reconcile": (6, 0, 6),
    "stale": (6, 0, 6),
}

# F4.2 beta.17: additive `files` at the end (binaries/problems detail).
REPORT_FIELDS = ["scanned", "indexed", "skipped", "elapsed_ms", "locked", "roots", "files"]

RESOURCE_DIR_NAME = citation.RESOURCES_DIR


def _journey_driver() -> None:
    """Journey driver (script mode): 11 real refreshes, one JSON per step.

    The vault arrives via `flow_app.VAULT_ROOT_ENV` (set by `_spawn`); the
    model cache already comes linked and `HF_HUB_OFFLINE` resolved by the
    parent. Parent-side stdout parsing: ONE JSON object per step line
    (same convention as `bench_delta.py --driver`).
    """
    vault = Path(os.environ[flow_app.VAULT_ROOT_ENV])
    resources_dir = vault / citation.RESOURCES_DIR
    db_uri = vault / ".tepochcalli" / "db" / "tepochcalli.lance"
    lock_path = vault / flow_app.LOCK_RELPATH

    def read_rows() -> list[dict[str, Any]]:
        async def go() -> list[dict[str, Any]]:
            conn = await lancedb.connect_async(str(db_uri))
            table = await conn.open_table("chunks")
            return (await table.to_arrow()).to_pylist()

        rows = asyncio.run(go())
        for row in rows:
            row.pop("embedding", None)
        return rows

    def lance_snapshot() -> dict[str, list[int]]:
        base = vault / ".tepochcalli" / "db" / "tepochcalli.lance"
        return {
            str(path.relative_to(base)): [path.stat().st_mtime_ns, path.stat().st_size]
            for path in sorted(base.rglob("*"))
            if path.is_file()
        }

    def lock_content() -> str:
        return lock_path.read_text(encoding="utf-8") if lock_path.exists() else ""

    def step(tag: str) -> None:
        lock_before = lock_content()
        report = flow_app.refresh_blocking()
        print(
            json.dumps(
                {
                    "tag": tag,
                    "report": dataclasses.asdict(report),
                    "rows": read_rows(),
                    "lance": lance_snapshot(),
                    "lock_content_before": lock_before,
                    "lock_content": lock_content(),
                }
            ),
            flush=True,
        )

    step("initial")

    (resources_dir / "gamma.md").write_text(GAMMA, encoding="utf-8")
    step("add")

    (resources_dir / "alpha.md").write_text(ALPHA_V2, encoding="utf-8")
    step("modify")

    (resources_dir / "beta.md").unlink()
    step("delete")

    step("idempotent")

    (resources_dir / "latin1.md").write_bytes(LATIN1_BYTES)
    (resources_dir / "sano.md").write_text(SANO, encoding="utf-8")
    step("nonutf8")

    # Unreadable directory (localfs does `except PermissionError: continue`) and
    # broken symlink (the connector does not even deliver it): both visible only to
    # our shadow traversal.
    prohibida = resources_dir / "carpeta_prohibida"
    prohibida.mkdir()
    (prohibida / "interna.md").write_text(INTERNA, encoding="utf-8")
    os.chmod(prohibida, 0o000)
    (resources_dir / "roto.md").symlink_to(resources_dir / "no_existe.md")
    step("unreadable")

    (resources_dir / "efimero.md").write_text(EFIMERO_V1, encoding="utf-8")
    step("efimero-add")

    # TOCTOU classify→read: classification decides (efimero V2 with a new mtime
    # ⇒ forced re-run) and THEN the file disappears before
    # index_file reads it. The delta must not abort.
    (resources_dir / "efimero.md").write_text(EFIMERO_V2, encoding="utf-8")
    original_items = flow_app._indexable_items

    async def vanish_after_classify(vault_root: Path, roots: object, **kwargs: object) -> object:
        items = await original_items(vault_root, roots, **kwargs)
        (resources_dir / "efimero.md").unlink()
        return items

    flow_app._indexable_items = vanish_after_classify
    step("vanish")
    flow_app._indexable_items = original_items

    step("reconcile")

    # Lock held by an ALREADY-DEAD process (simulated crash): the file's
    # content is not the lock, so this pass must run anyway.
    lock_path.write_text("999999\n", encoding="utf-8")
    step("stale")

    os.chmod(resources_dir / "carpeta_prohibida", 0o755)


@dataclass(frozen=True)
class StepRecord:
    """Evidence of one journey step: report, rows and LanceDB snapshot."""

    tag: str
    """Step name (key of `EXPECTED_COUNTS`)."""

    report: dict[str, Any]
    """`dataclasses.asdict(RefreshReport)` of the subprocess."""

    rows: list[dict[str, Any]]
    """`chunks` rows WITHOUT embedding after the pass (table order)."""

    lance: dict[str, list[int]]
    """Snapshot `{relpath: [mtime_ns, size]}` of `.tepochcalli/db/tepochcalli.lance`."""

    lock_content_before: str
    """Lock-file content BEFORE the pass (the stale is proven here)."""

    lock_content: str
    """Lock-file content just AFTER the pass (diagnostics)."""


@dataclass(frozen=True)
class Journey:
    """Result of the full refresh journey run in a subprocess."""

    vault: Path
    """Temporary vault root."""

    steps: dict[str, StepRecord]
    """One `StepRecord` per `JOURNEY_TAGS` tag."""

    stderr: str
    """Driver stderr: per-file isolation logs (`component build failed`)."""


def _spawn(vault: Path, cache: Path) -> subprocess.CompletedProcess[str]:
    """Run THIS module's driver in a subprocess (`--driver`, bench_delta pattern).

    `HF_HUB_OFFLINE` is only forced if `cache` already has the model (offline_env):
    cold the child downloads ONCE to the resolved cache, never to anyone's `/tmp`.
    """
    models_link = vault / ".tepochcalli" / "models"
    env = {
        **os.environ,
        flow_app.VAULT_ROOT_ENV: str(vault),
        "HF_HOME": str(models_link),
        "SENTENCE_TRANSFORMERS_HOME": str(models_link),
        **offline_env(cache),
    }
    env.pop("COCOINDEX_DB", None)
    return subprocess.run(
        [sys.executable, str(Path(__file__).resolve()), "--driver"],
        env=env,
        capture_output=True,
        text=True,
        timeout=600,
        check=False,
    )


@pytest.fixture(scope="module")
def journey(tmp_path_factory: pytest.TempPathFactory) -> Journey:
    """Temporary vault walked by 11 real refreshes (T8)."""
    # Permissions probe (same pattern as test_parsers): the journey simulates a
    # directory with chmod 0o000; if the filesystem does not enforce (NTFS/fuseblk),
    # the exact step accounting is not reproducible → whole-module skip.
    probe = tmp_path_factory.mktemp("permisos-probe")
    probe.chmod(0o000)
    if os.access(probe, os.R_OK):
        probe.chmod(0o755)
        pytest.skip("el filesystem no enforce permisos de lectura (NTFS/fuseblk)")
    probe.chmod(0o755)

    vault = tmp_path_factory.mktemp("vault-t8")
    resources = vault / RESOURCE_DIR_NAME
    resources.mkdir()
    (resources / "alpha.md").write_text(ALPHA_V1, encoding="utf-8")
    (resources / "beta.md").write_text(BETA, encoding="utf-8")

    cache = resolve_model_cache()
    link_model_cache(vault, cache)

    proc = _spawn(vault, cache)
    assert proc.returncode == 0, (
        f"the journey driver failed (rc={proc.returncode}):\n{proc.stdout}\n{proc.stderr}"
    )

    steps: dict[str, StepRecord] = {}
    for line in proc.stdout.splitlines():
        stripped = line.strip()
        if not stripped.startswith("{"):
            continue
        record = json.loads(stripped)
        steps[record["tag"]] = StepRecord(
            tag=record["tag"],
            report=record["report"],
            rows=record["rows"],
            lance=record["lance"],
            lock_content_before=record["lock_content_before"],
            lock_content=record["lock_content"],
        )
    assert tuple(steps) == JOURNEY_TAGS, f"driver did not emit expected steps: {tuple(steps)}"
    return Journey(vault=vault, steps=steps, stderr=proc.stderr)


def _sorted_rows(rows: list[dict[str, Any]]) -> list[dict[str, Any]]:
    """Rows sorted by id: compare table states without depending on order."""
    return sorted(rows, key=lambda row: row["id"])


def _sources(rows: list[dict[str, Any]]) -> set[str]:
    """Set of `source_path`s present in a row list."""
    return {str(row["source_path"]) for row in rows}


def _rows_of(steps: StepRecord, source_path: str) -> list[dict[str, Any]]:
    """Rows of a concrete `source_path`, sorted by id."""
    return _sorted_rows([row for row in steps.rows if row["source_path"] == source_path])


# --- 1-3: add / modify / delete -------------------------------------------------


def test_initial_refresh_indexes_every_indexable_file(journey: Journey) -> None:
    """R1: the two initial indexable files are indexed and nothing else."""
    report = journey.steps["initial"].report
    assert (report["scanned"], report["indexed"], report["skipped"]) == (2, 2, 0)
    assert report["locked"] is False
    assert report["elapsed_ms"] > 0
    assert _sources(journey.steps["initial"].rows) == {
        "00-resources/alpha.md",
        "00-resources/beta.md",
    }


def test_adding_a_file_indexes_only_the_new_file(journey: Journey) -> None:
    """R2: add → `indexed=1`; only gamma contributes new rows."""
    report = journey.steps["add"].report
    assert (report["scanned"], report["indexed"], report["skipped"]) == (3, 1, 2)
    initial, added = journey.steps["initial"], journey.steps["add"]
    for source_path in ("00-resources/alpha.md", "00-resources/beta.md"):
        assert _rows_of(initial, source_path) == _rows_of(added, source_path), (
            f"{source_path} must not be rewritten in the add step"
        )
    assert _rows_of(added, "00-resources/gamma.md"), "gamma.md indexed no rows"


def test_modifying_a_file_rewrites_only_its_chunks(journey: Journey) -> None:
    """R3: modify → `indexed=1` and ONLY alpha's rows change (byte for byte)."""
    report = journey.steps["modify"].report
    assert (report["scanned"], report["indexed"], report["skipped"]) == (3, 1, 2)
    added, modified = journey.steps["add"], journey.steps["modify"]
    for source_path in ("00-resources/beta.md", "00-resources/gamma.md"):
        assert _rows_of(added, source_path) == _rows_of(modified, source_path), (
            f"{source_path} must not be rewritten when alpha is modified"
        )
    alpha_before = _rows_of(added, "00-resources/alpha.md")
    alpha_after = _rows_of(modified, "00-resources/alpha.md")
    assert alpha_before and alpha_after
    assert [row["text"] for row in alpha_before] != [row["text"] for row in alpha_after]


def test_deleting_a_file_purges_its_rows_and_keeps_the_rest(journey: Journey) -> None:
    """R4: delete → beta's rows PURGED; alpha and gamma intact."""
    report = journey.steps["delete"].report
    assert (report["scanned"], report["indexed"], report["skipped"]) == (2, 0, 2)
    modified, deleted = journey.steps["modify"], journey.steps["delete"]
    assert "00-resources/beta.md" not in _sources(deleted.rows), (
        "beta.md's rows must end up purged (F2)"
    )
    for source_path in ("00-resources/alpha.md", "00-resources/gamma.md"):
        assert _rows_of(modified, source_path) == _rows_of(deleted, source_path)


# --- 4-5: idempotency from the data plane + metrics contract ---------------


def test_second_pass_without_changes_reports_indexed_zero(
    journey: Journey,
) -> None:
    """R5: idempotency read from the data plane: `index_file` adds+reprocesses = 0.

    If the report were computed from the pass total, the `build_flow`
    traversal (`reprocess=1` by design, E2) would raise it to ≥1 and this test
    would fail: the correct count comes from the per-file component.
    """
    report = journey.steps["idempotent"].report
    assert (report["scanned"], report["indexed"], report["skipped"]) == (2, 0, 2)
    assert report["indexed"] == 0, "the 2nd pass with no changes rewrites nothing"
    deleted, idempotent = journey.steps["delete"], journey.steps["idempotent"]
    assert _sorted_rows(deleted.rows) == _sorted_rows(idempotent.rows), (
        "rows must be byte-for-byte identical (indexed_at included)"
    )
    assert deleted.lance == idempotent.lance, (
        "LanceDB must not be touched in a pass with no changes (mtime+size)"
    )


def test_refresh_report_is_a_frozen_typed_contract_without_any() -> None:
    """The report is typed, frozen and with no `Any` in the public signature (T8 AC)."""
    report_cls = flow_models.RefreshReport
    assert [field.name for field in fields(report_cls)] == REPORT_FIELDS
    assert report_cls.__dataclass_params__.frozen is True

    hints = get_type_hints(report_cls)
    assert hints == {
        "scanned": int,
        "indexed": int,
        "skipped": int,
        "elapsed_ms": int,
        "locked": bool,
        "roots": tuple[str, ...],
        # F4.2 beta.17: additive typed detail (no `Any` here either).
        "files": tuple[flow_models.FileDetail, ...],
    }
    assert not any(hint is Any for hint in hints.values())

    signature = get_type_hints(flow_app.refresh_blocking)
    assert signature.get("return") is report_cls
    assert not any(hint is Any for hint in signature.values())
    assert list(fields(flow_app.RefreshReport)) == list(fields(report_cls)), (
        "app.py must re-export the SAME typed contract"
    )


def test_elapsed_ms_is_computed_with_a_monotonic_clock() -> None:
    """`elapsed_ms` comes from `time.monotonic()` — immune to clock adjustments.

    Limitation (like its test_pipeline_integration sister): it inspects
    source TEXT, not semantics — an equivalent way of reading the monotonic
    clock (e.g. `time.monotonic_ns()`) would break the assert while being
    correct. If that happens the test is updated, the contract is not relaxed.
    """
    source = inspect.getsource(flow_app.refresh_blocking)
    assert "time.monotonic" in source
    assert "time.time(" not in source
    assert "datetime.now" not in source


def test_every_step_holds_the_scanned_identity_and_exact_counts(
    journey: Journey,
) -> None:
    """Honesty sweep: `scanned == indexed + skipped` and exact count in all 11 steps."""
    assert tuple(journey.steps) == JOURNEY_TAGS
    for tag, expected in EXPECTED_COUNTS.items():
        report = journey.steps[tag].report
        assert (report["scanned"], report["indexed"], report["skipped"]) == expected, (
            f"unexpected count in {tag}: {report}"
        )
        assert report["scanned"] == report["indexed"] + report["skipped"], (
            f"the count lies in {tag}: {report}"
        )
        assert report["elapsed_ms"] > 0
        assert report["locked"] is False
        assert report["roots"] == [RESOURCE_DIR_NAME], (
            f"with no argument the report declares the default root in {tag}: {report}"
        )


# --- 5: non-UTF-8 and the unreadable directory are NOT invisible -----------------


def test_non_utf8_file_is_counted_isolated_and_never_indexed(
    journey: Journey,
) -> None:
    """R6: latin-1 lands in `skipped` (not in a forgotten log), the healthy one does index."""
    report = journey.steps["nonutf8"].report
    assert (report["scanned"], report["indexed"], report["skipped"]) == (4, 1, 3)
    rows = journey.steps["nonutf8"].rows
    assert "00-resources/latin1.md" not in _sources(rows), "latin1 must not be indexed"
    assert _rows_of(journey.steps["nonutf8"], "00-resources/sano.md"), (
        "the healthy file of the SAME refresh must index"
    )
    assert "component build failed" in journey.stderr, (
        "the per-file failure must be visible (lifespan exception handler)"
    )
    assert "latin1.md" in journey.stderr, "the failure log must locate the file (non-UTF-8)"


def test_unreadable_directory_and_broken_symlink_are_counted(
    journey: Journey,
) -> None:
    """R7: the unreadable directory (and the broken symlink) enter the count.

    Their contents are never indexed — the directory IS REPRESENTED with an
    entry.
    """
    report = journey.steps["unreadable"].report
    assert (report["scanned"], report["indexed"], report["skipped"]) == (6, 0, 6)
    rows = journey.steps["unreadable"].rows
    assert "00-resources/carpeta_prohibida/interna.md" not in _sources(rows)
    assert not any("roto" in source for source in _sources(rows))
    assert journey.steps["nonutf8"].rows == rows, "a refresh with no writes must not touch rows"


# --- 4 (CP-B #5): TOCTOU classify→read ------------------------------------------


def test_file_vanishing_after_classification_does_not_abort_the_delta(
    journey: Journey,
) -> None:
    """R9: efimero disappears between `classify_file` and `index_file.read`.

    The delta COMPLETES (engine isolation + exception handler), the file
    lands in `skipped` and its old rows stay until reconciliation.
    """
    report = journey.steps["vanish"].report
    assert (report["scanned"], report["indexed"], report["skipped"]) == (7, 0, 7)
    efimero_add, vanish = journey.steps["efimero-add"], journey.steps["vanish"]
    assert _rows_of(efimero_add, "00-resources/efimero.md"), "prev step indexed efimero (v1)"
    assert _rows_of(vanish, "00-resources/efimero.md") == _rows_of(
        efimero_add, "00-resources/efimero.md"
    ), "the read failure must leave no partial writes (two phases)"
    for source_path in ("00-resources/alpha.md", "00-resources/sano.md"):
        assert _rows_of(efimero_add, source_path) == _rows_of(vanish, source_path)
    assert "efimero.md" in journey.stderr, "the vanishing must be visible in the failure log"


def test_vanished_file_is_purged_on_the_next_refresh(journey: Journey) -> None:
    """R10: the next pass reconciles.

    Efimero leaves the walk and its rows are purged without rewriting any other.
    """
    report = journey.steps["reconcile"].report
    assert (report["scanned"], report["indexed"], report["skipped"]) == (6, 0, 6)
    vanish, reconcile = journey.steps["vanish"], journey.steps["reconcile"]
    assert "00-resources/efimero.md" not in _sources(reconcile.rows), (
        "efimero.md's rows must be purged at reconciliation"
    )
    for source_path in ("00-resources/alpha.md", "00-resources/gamma.md"):
        assert _rows_of(vanish, source_path) == _rows_of(reconcile, source_path)


# --- 2 (lock) + stale -----------------------------------------------------------


def test_stale_lock_file_from_a_crash_does_not_block_the_refresh(
    journey: Journey,
) -> None:
    """R11: a lock file with a DEAD process's pid holds nothing.

    The lock is the flock, not the file's existence; the pass runs anyway.
    """
    reconcile, stale = journey.steps["reconcile"], journey.steps["stale"]
    assert stale.lock_content_before == "999999\n", (
        "the step must start from a stale lock file (simulated crash)"
    )
    report = stale.report
    assert (report["scanned"], report["indexed"], report["skipped"]) == (6, 0, 6)
    assert report["locked"] is False, "a crash's residual content must not block (stale recovery)"
    assert report["elapsed_ms"] > 0
    assert stale.lock_content != "999999\n", (
        "a successful refresh reuses (does not delete) the lock file with its new pid"
    )
    assert _sorted_rows(reconcile.rows) == _sorted_rows(stale.rows)
    assert reconcile.lance == stale.lance


# --- payload hygiene --------------------------------------------------------


def test_payload_db_and_models_are_never_created() -> None:
    """No refresh of this module materializes `db/` nor `models/` in the payload."""
    payload = Path(__file__).parents[2] / "obsidian-workspace" / ".tepochcalli"
    assert not (payload / "db").exists()
    assert not (payload / "models").exists()


# --- driver entrypoint (bench_delta pattern) ---------------------------------


def main(argv: list[str] | None = None) -> int:
    """Script-mode dispatch: ONLY `--driver` (the refresh journey)."""
    import argparse

    parser = argparse.ArgumentParser(prog=Path(__file__).name)
    parser.add_argument(
        "--driver",
        action="store_true",
        help="moda driver: corre el journey de 11 refreshes y emite un JSON por paso",
    )
    args = parser.parse_args(argv)
    if args.driver:
        _journey_driver()
        return 0
    parser.error("solo el modo --driver tiene soporte desde script")


if __name__ == "__main__":
    sys.exit(main())
