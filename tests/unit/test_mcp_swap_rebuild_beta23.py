"""Beta.23: MCP cure of the model swap — regression guards.

Stated test level (iii): real engine in subprocesses — index A is born
with the engine tests' fake embedder (beta19 pattern, dims 8) and the
B rebuild runs through the real FRESH subprocess (`python -m tepochcalli_flow
refresh`, production CLI) with a fake `litellm` via `PYTHONPATH` (dims 8
as well). No real model download: what is tested is the
seam-MCP → mismatch-detection → fresh-subprocess → new-model-rows wiring,
which is the prerequisite for retiring `reindex` from the wizard.

TD-98 correction (beta.26 T07): both fakes keep the SAME dimension across
the swap — only the model NAME changes (the mismatch trigger). The
original harness crossed 8→16, and a dimension change makes LanceDB
recreate the table on the first B insert, which silently purged the old
rows and MASKED any retention bug: the beta.24 partial-purge test below
passed for the wrong reason and would have passed even without the
ADR-034 wipe. With equal dimensions the table is NOT recreated, so old
rows survive unless the wipe actually deletes them — retention is
observable and the guard is fail-first.
"""

from __future__ import annotations

import asyncio
import contextlib
import json
import logging
import os
import signal
import subprocess
import sys
import types
from collections.abc import Iterator
from pathlib import Path

import pytest
from tepochcalli_flow import app as flow_app
from tepochcalli_flow.config import load_config
from tepochcalli_flow.layout import DB_RELPATH, TABLE_NAME
from tepochcalli_mcp import errors, refresh_child, refresh_state, server
from tepochcalli_mcp.tools import index_refresh as index_refresh_handler

SHA40 = "a" * 40


@pytest.fixture(autouse=True)
def _reset_refresh_state() -> Iterator[None]:
    """Isolate the parent-side refresh-cause state between tests."""
    refresh_state.clear_refresh_cause()
    yield
    refresh_state.clear_refresh_cause()


_INDEX_A_SCRIPT = """
import dataclasses, json
import numpy as np
from cocoindex.resources.schema import VectorSchema
from tepochcalli_flow import app as flow_app

class FakeEmbedder:
    async def embed(self, text):
        return np.zeros(8, dtype=np.float32)
    async def __coco_vector_schema__(self):
        return VectorSchema(dtype=np.dtype("float32"), size=8)
    def __coco_memo_key__(self):
        return ("fake-swap-a", 8)

flow_app._build_embedder = lambda config, **kwargs: FakeEmbedder()
report = flow_app.refresh_blocking(latency_gate=False)
print(json.dumps(dataclasses.asdict(report)), flush=True)
"""

_FAKE_LITELLM = """
import types

async def aembedding(*, model, input, **kwargs):
    dims = 8  # TD-98: same dimension as model A on purpose (see module docstring)
    inputs = input if isinstance(input, (list, tuple)) else [input]
    data = [
        {"index": i, "embedding": [0.0] * dims} for i, _ in enumerate(inputs)
    ]
    return types.SimpleNamespace(data=data)
"""


def _vault(tmp_path: Path, toml: str) -> Path:
    vault = tmp_path / "vault"
    (vault / "00-resources").mkdir(parents=True)
    (vault / "00-resources" / "doc.md").write_text(
        "# Swap\n\nCuerpo citable para el rebuild tras cambiar de modelo.\n",
        encoding="utf-8",
    )
    (vault / ".tepochcalli").mkdir(exist_ok=True)
    (vault / ".tepochcalli" / "tepochcalli.toml").write_text(toml, encoding="utf-8")
    return vault


def _wire(vault: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setenv("TEPOCHCALLI_VAULT_ROOT", str(vault))
    monkeypatch.delenv("TEPOCHCALLI_ROOT", raising=False)
    monkeypatch.delenv("INDEXER_DIR", raising=False)
    monkeypatch.delenv("MODEL_DIR", raising=False)
    monkeypatch.setattr(server, "_backend_instance", None)
    monkeypatch.setattr(server, "_config_cache", None)
    monkeypatch.setattr(server, "_last_refresh_roots_state", ())
    refresh_state.clear_refresh_cause()  # beta.27 (S1): session cause starts clean


def _call_index_refresh(vault: Path) -> dict[str, object]:
    return asyncio.run(
        index_refresh_handler.index_refresh(
            vault_root=lambda: vault,
            default_roots=lambda: ("00-resources",),
            refresh=server._refresh_once,
            embedder_available=lambda: True,
            index_exists=lambda: (vault / DB_RELPATH).exists(),
        )
    )


def test_mismatch_failed_rebuild_is_typed_never_internal(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """(i) Mismatch + a fresh subprocess that fails ⇒ `E_MODEL_MISMATCH`, never INTERNAL."""
    vault = _vault(
        tmp_path,
        '[embedding]\nprovider = "litellm"\nmodel = "fake/modelo-b"\n'
        'env_name_api_key = "FAKE_KEY_ENV"\n',
    )
    _wire(vault, monkeypatch)
    monkeypatch.setenv("FAKE_KEY_ENV", "sk-fake-test")
    monkeypatch.setattr(server, "_index_mismatch", lambda: ({"fake/modelo-a"}, "fake/modelo-b"))

    def _boom(_vault_root: Path, **_kwargs: object) -> dict[str, object]:
        raise RuntimeError("detalle del hijo que no debe viajar al payload")

    monkeypatch.setattr(server, "_run_fresh_refresh_subprocess", _boom)
    called: list[object] = []
    monkeypatch.setattr(flow_app, "refresh_blocking", lambda *a, **k: called.append(a) or None)

    payload = _call_index_refresh(vault)

    error = payload["error"]  # type: ignore[index]
    assert error["code"] == "E_MODEL_MISMATCH"
    assert error["fix_hint"] == errors.FIX_MODEL_MISMATCH
    assert error["details"] == {"legacy_code": "INDEX_STALE_MODEL"}
    assert "fake/modelo-a" in error["message"] and "fake/modelo-b" in error["message"]
    assert "no debe viajar" not in json.dumps(payload, ensure_ascii=False)
    assert called == [], "the in-process Δ never runs under a mismatch (hot lifespan)"


def test_mismatch_successful_rebuild_synthesizes_report_and_updates_sidecar(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """(i bis) OK fresh rebuild ⇒ 6-key report + sidecar to the new model."""
    vault = _vault(
        tmp_path,
        '[embedding]\nprovider = "litellm"\nmodel = "fake/modelo-b"\n'
        'env_name_api_key = "FAKE_KEY_ENV"\n',
    )
    _wire(vault, monkeypatch)
    # beta.24 postcheck: a second `_index_mismatch()` call must clear.
    _seq = iter([({"fake/modelo-a"}, "fake/modelo-b"), None])
    monkeypatch.setattr(server, "_index_mismatch", lambda: next(_seq))
    monkeypatch.setattr(
        server,
        "_run_fresh_refresh_subprocess",
        lambda _root, **_kwargs: {
            "scanned": 2,
            "indexed": 2,
            "skipped": 0,
            "elapsed_ms": 9,
            "locked": False,
        },
    )
    db_dir = vault / ".tepochcalli" / "db"
    db_dir.mkdir(parents=True)
    (vault / DB_RELPATH).mkdir(parents=True)  # the real subprocess would create it
    sidecar = db_dir / "index-meta.json"
    sidecar.write_text('{"model":"fake/modelo-a","dims":8,"revision":null}\n', encoding="utf-8")

    payload = _call_index_refresh(vault)

    assert payload == {
        "scanned": 2,
        "indexed": 2,
        "skipped": 0,
        "elapsed_ms": 9,
        "locked": False,
        "roots": ["00-resources"],
    }
    meta = json.loads(sidecar.read_text(encoding="utf-8"))
    assert meta == {"model": "fake/modelo-b", "dims": None, "revision": None}
    assert server._last_refresh_roots_seam() == ("00-resources",)


def _fake_torch_without_cuda(monkeypatch: pytest.MonkeyPatch) -> None:
    fake = types.SimpleNamespace(
        cuda=types.SimpleNamespace(
            is_available=lambda: False,
            get_arch_list=lambda: [],
            get_device_capability=lambda _i: (6, 1),
            current_device=lambda: 0,
        ),
        version=types.SimpleNamespace(hip=None),
    )
    monkeypatch.setitem(sys.modules, "torch", fake)


def test_cuda_device_without_cuda_build_is_typed_and_writes_nothing(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """(ii) device=cuda + cpu-only torch ⇒ typed (`E_INSUFFICIENT_VRAM`), zero writes.

    Since 2026-12-29 (S1) a device failure is never `E_MODEL_INVALID`: the
    no-mismatch guard answers `E_INSUFFICIENT_VRAM`/`device_unavailable`.
    """
    vault = _vault(
        tmp_path,
        '[embedding]\nprovider = "local"\nmodel = "fake/modelo-a"\n'
        f'revision = "{SHA40}"\ndevice = "cuda"\n',
    )
    _wire(vault, monkeypatch)
    _fake_torch_without_cuda(monkeypatch)
    called: list[object] = []
    monkeypatch.setattr(flow_app, "refresh_blocking", lambda *a, **k: called.append(a) or None)

    def _snapshot() -> set[str]:
        return {
            p.relative_to(vault).as_posix()
            for p in vault.rglob("*")
            if "__pycache__" not in p.parts
        }

    before = _snapshot()
    payload = _call_index_refresh(vault)

    error = payload["error"]  # type: ignore[index]
    assert error["code"] == "E_INSUFFICIENT_VRAM", "actionable typed, never INTERNAL"
    assert error["code"] != "E_MODEL_INVALID"
    assert error["details"] == {
        "cause": "device_unavailable",
        "free_mib": 0,
        "required_mib": 0,
    }
    assert error["code"] != "INTERNAL"
    assert called == [], "with no CUDA build nothing is indexed"
    assert _snapshot() == before, "zero writes: neither lock, nor db, nor models"

    # And in the direct flow: `_build_embedder` names the device BEFORE
    # materializing any snapshot (same guard, engine layer).
    with pytest.raises(Exception) as excinfo:  # noqa: B017 — pinned by class name
        flow_app._build_embedder(load_config(vault))
    assert type(excinfo.value).__name__ == "DeviceUnsupportedError"
    assert not (vault / ".tepochcalli" / "models").exists()


def test_add_source_inherits_typed_mismatch_and_device(tmp_path: Path) -> None:
    """`add_source` shares the seam: typed mismatch/device, never INTERNAL.

    The file was ALREADY written when the refresh fails — it stays in the vault and
    is indexed with the post-fix `index_refresh()` (same semantics
    as T6's `E_API_AUTH` in this tool).
    """
    from tepochcalli_mcp import embedder as mcp_embedder
    from tepochcalli_mcp.tools import add_source as add_source_handler

    def _run(vault: Path, refresh: object) -> dict[str, object]:
        source = vault / "staging" / "notas.md"
        source.parent.mkdir(parents=True, exist_ok=True)
        source.write_text("# Nota\n\nfuente dentro del vault\n", encoding="utf-8")

        async def _convert(_uri: str) -> str:
            return "# Nota convertida\n\ncontenido de prueba\n"

        return asyncio.run(
            add_source_handler.add_source(
                source.as_uri(),
                vault_root=lambda: vault,
                convert=_convert,
                refresh=refresh,  # type: ignore[arg-type]
                embedder_available=lambda: True,
                allowed_roots=lambda: ("00-resources",),
            )
        )

    def _raise_mismatch() -> dict[str, object]:
        raise mcp_embedder.EmbedderMismatchError({"fake/modelo-a"}, "fake/modelo-b")

    def _raise_device() -> dict[str, object]:
        # S1 (2026-12-29): the device refusal seam raises the VRAM error.
        raise mcp_embedder.EmbedderInsufficientVramError("device_unavailable", 0, 0)

    for label, refresh, code in (
        ("mismatch", _raise_mismatch, "E_MODEL_MISMATCH"),
        ("device", _raise_device, "E_INSUFFICIENT_VRAM"),
    ):
        vault = tmp_path / label
        vault.mkdir()
        payload = _run(vault, refresh)
        error = payload["error"]  # type: ignore[index]
        assert error["code"] == code, label
        assert (vault / "00-resources" / "_inbox" / "notas.md").is_file(), label


async def _read_rows(vault: Path) -> list[dict[str, object]]:
    import lancedb

    db = await lancedb.connect_async(str(vault / DB_RELPATH))
    try:
        table = await db.open_table(TABLE_NAME)
        arrow = await table.to_arrow()
        return list(arrow.to_pylist())
    finally:
        db.close()  # type: ignore[no-untyped-call]


def test_swap_a_to_b_rebuilds_rows_via_fresh_subprocess(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """(iii) Real swap A(8d)→B(8d, same-dimension TD-98): rebuild via a fresh subprocess.

    Level reached: stated in the module docstring (engine fakes +
    real CLI with a fake litellm); no real model download in this environment.
    """
    vault = _vault(
        tmp_path,
        '[embedding]\nprovider = "litellm"\nmodel = "fake/modelo-a"\n'
        'env_name_api_key = "FAKE_KEY_ENV"\n',
    )
    _wire(vault, monkeypatch)
    monkeypatch.setenv("FAKE_KEY_ENV", "sk-fake-test")
    monkeypatch.delenv("COCOINDEX_DB", raising=False)
    db_dir = vault / ".tepochcalli" / "db"
    db_dir.mkdir(parents=True, exist_ok=True)
    (db_dir / "index-meta.json").write_text(
        '{"model":"fake/modelo-a","dims":8,"revision":null}\n', encoding="utf-8"
    )

    # A: initial index with the engine fake embedder (subprocess, dims 8).
    env_a = {**os.environ, "TEPOCHCALLI_VAULT_ROOT": str(vault)}
    env_a.pop("COCOINDEX_DB", None)
    proc_a = subprocess.run(
        [sys.executable, "-c", _INDEX_A_SCRIPT],
        env=env_a,
        capture_output=True,
        text=True,
        timeout=300,
        check=False,
    )
    assert proc_a.returncode == 0, f"indexing A aborted:\n{proc_a.stderr}"
    rows_a = asyncio.run(_read_rows(vault))
    assert rows_a and {row["model"] for row in rows_a} == {"fake/modelo-a"}
    assert {len(row["embedding"]) for row in rows_a} == {8}  # type: ignore[arg-type]

    # Config swap A→B (same hot MCP process: process caches out).
    (vault / ".tepochcalli" / "tepochcalli.toml").write_text(
        '[embedding]\nprovider = "litellm"\nmodel = "fake/modelo-b"\n'
        'env_name_api_key = "FAKE_KEY_ENV"\n',
        encoding="utf-8",
    )
    monkeypatch.setattr(server, "_backend_instance", None)
    monkeypatch.setattr(server, "_config_cache", None)
    fake_pkg = tmp_path / "fakepkg"
    fake_pkg.mkdir()
    (fake_pkg / "litellm.py").write_text(_FAKE_LITELLM, encoding="utf-8")
    existing = os.environ.get("PYTHONPATH", "")
    monkeypatch.setenv("PYTHONPATH", str(fake_pkg) + (os.pathsep + existing if existing else ""))

    payload = _call_index_refresh(vault)

    assert "error" not in payload, payload
    assert payload["locked"] is False
    assert payload["roots"] == ["00-resources"]
    assert payload["indexed"] >= 1  # type: ignore[operator]

    rows_b = asyncio.run(_read_rows(vault))
    assert {row["model"] for row in rows_b} == {"fake/modelo-b"}, "the new model's rows"
    assert {len(row["embedding"]) for row in rows_b} == {8}  # type: ignore[arg-type]  # TD-98: same dim as A

    meta = json.loads((db_dir / "index-meta.json").read_text(encoding="utf-8"))
    assert meta["model"] == "fake/modelo-b" and meta["dims"] is None


# --- beta.24: postcheck after a partial rebuild (Obs.6), files passthrough,
# --- timeout bound (Obs.7) and scrubbed JSON failure logging -----------------


def _json_events(caplog: pytest.LogCaptureFixture) -> list[dict[str, object]]:
    events: list[dict[str, object]] = []
    for record in caplog.records:
        message = record.getMessage()
        if message.startswith("{"):
            events.append(json.loads(message))
    return events


def _litellm_vault(tmp_path: Path, model: str) -> Path:
    return _vault(
        tmp_path,
        '[embedding]\nprovider = "litellm"\n'
        f'model = "{model}"\n'
        'env_name_api_key = "FAKE_KEY_ENV"\n',
    )


def _sidecar(vault: Path, body: str) -> Path:
    db_dir = vault / ".tepochcalli" / "db"
    db_dir.mkdir(parents=True, exist_ok=True)
    (vault / DB_RELPATH).mkdir(parents=True, exist_ok=True)
    path = db_dir / "index-meta.json"
    path.write_text(body, encoding="utf-8")
    return path


def test_partial_rebuild_still_mismatched_is_typed_and_sidecar_untouched(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    """Obs.6 regression guard (must fail on pre-beta.24 code).

    The child exits 0 with a partial reseal (`indexed < scanned`) leaving a
    mixed index; the postcheck must answer `E_MODEL_MISMATCH` naming the
    fresh models and leave the sidecar byte-identical.
    """
    vault = _litellm_vault(tmp_path, "fake/modelo-c")
    _wire(vault, monkeypatch)
    monkeypatch.setenv("FAKE_KEY_ENV", "sk-fake-test")
    sidecar = _sidecar(vault, '{"model":"fake/modelo-a","dims":8,"revision":null}\n')
    before = sidecar.read_bytes()
    still = ({"fake/modelo-a", "fake/modelo-b"}, "fake/modelo-c")
    seq = iter([still, still])
    monkeypatch.setattr(server, "_index_mismatch", lambda: next(seq))
    monkeypatch.setattr(
        server,
        "_run_fresh_refresh_subprocess",
        lambda _root, **_kw: {
            "scanned": 7,
            "indexed": 3,
            "skipped": 4,
            "elapsed_ms": 9,
            "locked": False,
        },
    )

    with caplog.at_level(logging.INFO, logger="tepochcalli_mcp"):
        payload = _call_index_refresh(vault)

    error = payload["error"]  # type: ignore[index]
    assert error["code"] == "E_MODEL_MISMATCH"
    assert error["details"] == {"legacy_code": "INDEX_STALE_MODEL"}
    assert "fake/modelo-a" in error["message"] and "fake/modelo-b" in error["message"]
    assert "fake/modelo-c" in error["message"]
    assert sidecar.read_bytes() == before, "no false-success reseal of the sidecar"
    assert server._last_refresh_roots_seam() == (), "roots are not published either"
    kinds = {event.get("event") for event in _json_events(caplog)}
    assert "mismatch_detected" in kinds and "postcheck_failed" in kinds


def test_swap_mixed_index_a_b_rebuilds_all_rows_to_c(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    """Mixed {A,B} index → C: postcheck clears and the sidecar names C.

    Seam-level variant (justified): the real-engine A→B test above already
    proves the fresh subprocess rewrites every LanceDB row; seeding a mixed
    table would need row surgery plus a second engine run for no new seam
    coverage — mixed detection is set-based (`_index_mismatch`) and the
    beta.24 logic under test is the before/after postcheck sequence.
    """
    vault = _litellm_vault(tmp_path, "fake/modelo-c")
    _wire(vault, monkeypatch)
    sidecar = _sidecar(vault, '{"model":"fake/modelo-a","dims":8,"revision":null}\n')
    seq = iter([({"fake/modelo-a", "fake/modelo-b"}, "fake/modelo-c"), None])
    monkeypatch.setattr(server, "_index_mismatch", lambda: next(seq))
    monkeypatch.setattr(
        server,
        "_run_fresh_refresh_subprocess",
        lambda _root, **_kw: {
            "scanned": 2,
            "indexed": 2,
            "skipped": 0,
            "elapsed_ms": 9,
            "locked": False,
        },
    )

    with caplog.at_level(logging.INFO, logger="tepochcalli_mcp"):
        payload = _call_index_refresh(vault)

    assert "error" not in payload, payload
    meta = json.loads(sidecar.read_text(encoding="utf-8"))
    assert meta["model"] == "fake/modelo-c"
    events = _json_events(caplog)
    passed = [e for e in events if e.get("event") == "postcheck_passed"]
    assert passed and passed[0].get("expected_model") == "fake/modelo-c"
    assert passed[0].get("models_before") == ["fake/modelo-a", "fake/modelo-b"]


def test_fresh_rebuild_includes_files_when_child_reports_binaries(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """beta.24: child `files` (binaries/problems) travel on the fresh path."""
    vault = _litellm_vault(tmp_path, "fake/modelo-b")
    _wire(vault, monkeypatch)
    (vault / DB_RELPATH).mkdir(parents=True, exist_ok=True)
    seq = iter([({"fake/modelo-a"}, "fake/modelo-b"), None])
    monkeypatch.setattr(server, "_index_mismatch", lambda: next(seq))
    monkeypatch.setattr(
        server,
        "_run_fresh_refresh_subprocess",
        lambda _root, **_kw: {
            "scanned": 2,
            "indexed": 2,
            "skipped": 0,
            "elapsed_ms": 9,
            "locked": False,
            "files": [
                {
                    "path": "00-resources/doc.pdf",
                    "status": "indexed",
                    "ms": 5,
                    "reason": None,
                    "cause": None,
                }
            ],
        },
    )

    payload = _call_index_refresh(vault)

    assert payload["files"] == [{"path": "00-resources/doc.pdf", "status": "indexed", "ms": 5}]
    assert list(payload.keys())[-1] == "files", "same trailing position as the normal path"


def test_fresh_rebuild_omits_files_key_when_child_reports_none(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """beta.24: no child `files` ⇒ exact historical 6-key report (no key)."""
    vault = _litellm_vault(tmp_path, "fake/modelo-b")
    _wire(vault, monkeypatch)
    (vault / DB_RELPATH).mkdir(parents=True, exist_ok=True)
    seq = iter([({"fake/modelo-a"}, "fake/modelo-b"), None])
    monkeypatch.setattr(server, "_index_mismatch", lambda: next(seq))
    monkeypatch.setattr(
        server,
        "_run_fresh_refresh_subprocess",
        lambda _root, **_kw: {
            "scanned": 1,
            "indexed": 1,
            "skipped": 0,
            "elapsed_ms": 3,
            "locked": False,
        },
    )

    payload = _call_index_refresh(vault)

    assert "files" not in payload
    assert list(payload.keys()) == [
        "scanned",
        "indexed",
        "skipped",
        "elapsed_ms",
        "locked",
        "roots",
    ]


def test_files_count_reconciles_scanned_classes_on_wire(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Obs.4 pin (by design, unchanged).

    `files[]` lists only binaries and problems: 6 binaries + 1 text gives
    `scanned == 7` and `len(files) == 6`.
    """
    from tepochcalli_flow.models import FileDetail, RefreshReport

    vault = _litellm_vault(tmp_path, "fake/modelo-b")
    _wire(vault, monkeypatch)
    (vault / DB_RELPATH).mkdir(parents=True, exist_ok=True)
    monkeypatch.setattr(server, "_index_mismatch", lambda: None)
    files = tuple(
        FileDetail(path=f"00-resources/doc{i}.pdf", status="indexed", ms=1) for i in range(6)
    )
    report = RefreshReport(
        scanned=7,
        indexed=7,
        skipped=0,
        elapsed_ms=11,
        locked=False,
        roots=("00-resources",),
        files=files,
    )
    monkeypatch.setattr(flow_app, "refresh_blocking", lambda *a, **k: report)

    payload = _call_index_refresh(vault)

    assert payload["scanned"] == 7
    assert len(payload["files"]) == 6  # type: ignore[arg-type]


def test_fresh_subprocess_rc_failure_logs_tail_without_key(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    """beta.24: rc != 0 logs a scrubbed/capped JSON event.

    The raised error and the 3600 s bound (Obs.7) carry neither the key nor
    the child stderr.
    """
    vault = _litellm_vault(tmp_path, "fake/modelo-b")
    _wire(vault, monkeypatch)
    monkeypatch.setenv("FAKE_KEY_ENV", "sk-secret-xyz")
    fake = _patch_fresh_child(
        monkeypatch, stderr_text="x" * 2000 + " child boom sk-secret-xyz", returncode=3
    )

    with (
        caplog.at_level(logging.INFO, logger="tepochcalli_mcp"),
        pytest.raises(RuntimeError) as excinfo,
    ):
        server._run_fresh_refresh_subprocess(
            vault, index_models={"fake/modelo-a"}, expected_model="fake/modelo-b"
        )

    assert 3600 in fake.communicate_timeouts
    assert server._FRESH_REFRESH_TIMEOUT_SECONDS == 3600
    assert "sk-secret-xyz" not in str(excinfo.value)
    assert "child boom" not in str(excinfo.value)
    failed = [e for e in _json_events(caplog) if e.get("event") == "fresh_refresh_failed"]
    assert failed, caplog.text
    event = failed[0]
    assert event["kind"] == "rc_nonzero" and event["rc"] == 3
    assert event["expected_model"] == "fake/modelo-b"
    assert event["index_models"] == ["fake/modelo-a"]
    tail = str(event["stderr_tail"])
    assert len(tail) <= 500 and "***" in tail
    assert "sk-secret-xyz" not in caplog.text


def test_fresh_subprocess_timeout_is_typed_and_logged(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    """beta.24: timeout (and spawn `OSError`) are typed `RuntimeError`s.

    Both log a scrubbed event; the child text never reaches the wire.
    """
    vault = _litellm_vault(tmp_path, "fake/modelo-b")
    _wire(vault, monkeypatch)
    monkeypatch.setenv("FAKE_KEY_ENV", "sk-secret-xyz")

    fake = _patch_fresh_child(
        monkeypatch,
        stdout_text="partial sk-secret-xyz",
        stderr_text="tail sk-secret-xyz",
        timeouts=1,
    )
    killed_groups: list[tuple[int, int]] = []
    if refresh_child.os.name == "posix":
        monkeypatch.setattr(
            refresh_child.os, "killpg", lambda pid, sig: killed_groups.append((pid, sig))
        )

    with (
        caplog.at_level(logging.INFO, logger="tepochcalli_mcp"),
        pytest.raises(RuntimeError) as excinfo,
    ):
        server._run_fresh_refresh_subprocess(vault)

    assert "sk-secret-xyz" not in str(excinfo.value)
    assert "partial" not in str(excinfo.value)
    if refresh_child.os.name == "posix":
        assert killed_groups == [(fake.pid, signal.SIGKILL)]
    else:
        assert fake.killed
    assert 10 in fake.communicate_timeouts, "the reap communicate is bounded"
    failed = [e for e in _json_events(caplog) if e.get("event") == "fresh_refresh_failed"]
    assert failed and failed[0]["kind"] == "timeout"
    assert "sk-secret-xyz" not in caplog.text and "***" in caplog.text

    caplog.clear()

    def _spawn(*_args: object, **_kwargs: object) -> object:
        raise OSError("no exec sk-secret-xyz")

    monkeypatch.setattr(server.subprocess, "Popen", _spawn)
    with (
        caplog.at_level(logging.INFO, logger="tepochcalli_mcp"),
        pytest.raises(RuntimeError),
    ):
        server._run_fresh_refresh_subprocess(vault)
    failed = [e for e in _json_events(caplog) if e.get("event") == "fresh_refresh_failed"]
    assert failed and failed[0]["kind"] == "spawn_failed"
    assert "sk-secret-xyz" not in caplog.text


def test_mcp_tool_error_logged_for_typed_failure_not_for_internal(
    monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    """beta.24 wrapper: error payloads log `mcp_tool_error`, except `INTERNAL`.

    The guard already logs the `INTERNAL` traceback, so no duplicate event.
    """

    async def _mismatch(**_kwargs: object) -> dict[str, object]:
        return errors.model_mismatch({"fake/modelo-a"}, "fake/modelo-b")

    monkeypatch.setattr(server.index_refresh_handler, "index_refresh", _mismatch)
    with caplog.at_level(logging.INFO, logger="tepochcalli_mcp"):
        result = asyncio.run(server.index_refresh())
    assert result.is_error is True
    events = [e for e in _json_events(caplog) if e.get("event") == "mcp_tool_error"]
    assert events == [
        {"event": "mcp_tool_error", "tool": "index_refresh", "code": "E_MODEL_MISMATCH"}
    ]

    caplog.clear()

    async def _internal(**_kwargs: object) -> dict[str, object]:
        return errors.internal()

    monkeypatch.setattr(server.index_refresh_handler, "index_refresh", _internal)
    with caplog.at_level(logging.INFO, logger="tepochcalli_mcp"):
        result = asyncio.run(server.index_refresh())
    assert result.is_error is True
    assert [e for e in _json_events(caplog) if e.get("event") == "mcp_tool_error"] == []


# --- ADR-034: wipe-then-rebuild on model swap (beta.24 field proof) ----------
# --- Real engine: A indexed with the fake engine embedder (8d), B via the   ---
# --- real fresh subprocess + fake litellm (8d TOO — TD-98 same-dimension,    ---
# --- see the module docstring) whose failures are scoped by marker so the   ---
# --- latency gate ("test") and the control phrase stay OK.                    ---


def _swap_fake_litellm(mode: str) -> str:
    return (
        "import types\n"
        f"_MODE = {mode!r}\n"
        "async def aembedding(*, model, input, **kwargs):\n"
        "    dims = 8  # TD-98: same dimension as model A on purpose\n"
        "    inputs = input if isinstance(input, (list, tuple)) else [input]\n"
        '    joined = "\\n".join(str(t) for t in inputs)\n'
        '    if _MODE == "bravo_fails" and "BRAVO_MARKER_XYZ" in joined:\n'
        '        raise RuntimeError("bravo embed boom")\n'
        '    if _MODE == "all_docs_fail" and "DOCTEXT" in joined:\n'
        '        raise RuntimeError("doc embed boom")\n'
        '    if _MODE == "preflight_fails" and (\n'
        '        joined.strip() == "tepochcalli embedding check" or "DOCTEXT" in joined\n'
        "    ):\n"
        '        raise RuntimeError("control embed boom")\n'
        '    data = [{"index": i, "embedding": [0.0] * dims} for i, _ in enumerate(inputs)]\n'
        "    return types.SimpleNamespace(data=data)\n"
    )


async def _read_rows_or_empty(vault: Path) -> list[dict[str, object]]:
    """Rows of the table, or `[]` when the wipe left no table (honestly empty)."""
    if not (vault / DB_RELPATH).exists():
        return []
    try:
        return await _read_rows(vault)
    except Exception:  # noqa: BLE001 — absent table after a wipe reads as empty
        return []


def _seeded_swap_vault(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, fake_mode: str
) -> tuple[Path, Path]:
    """Vault with alpha/bravo/charlie indexed under A (8d), config swapped to B.

    Returns `(vault, sidecar)`. The B fake litellm goes on `PYTHONPATH` so the
    real fresh subprocess (`python -m tepochcalli_flow refresh`) imports it.
    """
    vault = tmp_path / "vault"
    resources = vault / "00-resources"
    resources.mkdir(parents=True)
    docs = {
        "alpha.md": "# Alpha\n\nDOCTEXT alpha body about resolvable citations.\n",
        "bravo.md": "# Bravo\n\nDOCTEXT bravo body BRAVO_MARKER_XYZ resolvable.\n",
        "charlie.md": "# Charlie\n\nDOCTEXT charlie body about resolvable citations.\n",
    }
    for name, body in docs.items():
        (resources / name).write_text(body, encoding="utf-8")
    (vault / ".tepochcalli").mkdir(exist_ok=True)
    (vault / ".tepochcalli" / "tepochcalli.toml").write_text(
        '[embedding]\nprovider = "litellm"\nmodel = "fake/modelo-a"\n'
        'env_name_api_key = "FAKE_KEY_ENV"\n',
        encoding="utf-8",
    )
    _wire(vault, monkeypatch)
    monkeypatch.setenv("FAKE_KEY_ENV", "sk-fake-test")
    monkeypatch.delenv("COCOINDEX_DB", raising=False)
    db_dir = vault / ".tepochcalli" / "db"
    db_dir.mkdir(parents=True, exist_ok=True)
    sidecar = db_dir / "index-meta.json"
    sidecar.write_text('{"model":"fake/modelo-a","dims":8,"revision":null}\n', encoding="utf-8")

    env_a = {**os.environ, "TEPOCHCALLI_VAULT_ROOT": str(vault)}
    env_a.pop("COCOINDEX_DB", None)
    proc_a = subprocess.run(
        [sys.executable, "-c", _INDEX_A_SCRIPT],
        env=env_a,
        capture_output=True,
        text=True,
        timeout=300,
        check=False,
    )
    assert proc_a.returncode == 0, f"indexing A aborted:\n{proc_a.stderr}"
    rows_a = asyncio.run(_read_rows(vault))
    assert rows_a and {row["model"] for row in rows_a} == {"fake/modelo-a"}
    assert {len(row["embedding"]) for row in rows_a} == {8}  # type: ignore[arg-type]
    assert {row["source_path"] for row in rows_a} == {
        "00-resources/alpha.md",
        "00-resources/bravo.md",
        "00-resources/charlie.md",
    }

    (vault / ".tepochcalli" / "tepochcalli.toml").write_text(
        '[embedding]\nprovider = "litellm"\nmodel = "fake/modelo-b"\n'
        'env_name_api_key = "FAKE_KEY_ENV"\n',
        encoding="utf-8",
    )
    monkeypatch.setattr(server, "_backend_instance", None)
    monkeypatch.setattr(server, "_config_cache", None)
    fake_pkg = tmp_path / "fakepkg"
    fake_pkg.mkdir()
    (fake_pkg / "litellm.py").write_text(_swap_fake_litellm(fake_mode), encoding="utf-8")
    existing = os.environ.get("PYTHONPATH", "")
    monkeypatch.setenv("PYTHONPATH", str(fake_pkg) + (os.pathsep + existing if existing else ""))
    return vault, sidecar


def test_swap_rebuild_purges_rows_of_embed_failing_file(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """ADR-034 partial rebuild: bravo's A-rows cannot survive the wipe.

    Fail-first property (TD-98, corrected harness): on pre-ADR-034 code
    the fresh delta exits rc=0 with bravo's old A-rows retained in the
    SAME-dimension table ⇒ mixed index ⇒ the postcheck answers typed
    `E_MODEL_MISMATCH` and bravo's rows are still there (this test fails
    there). Honest history: as originally written (8→16 dims) this test
    did NOT fail pre-ADR-034 — the dimension change recreated the table
    and purged bravo's rows by accident, masking the retention it claimed
    to pin (beta25 diagnosis §Test blind spots). The same-dimension
    harness above is what makes the claim true today.
    """
    vault, sidecar = _seeded_swap_vault(tmp_path, monkeypatch, "bravo_fails")

    payload = _call_index_refresh(vault)

    assert "error" not in payload, payload
    assert payload["locked"] is False
    assert payload["indexed"] >= 2  # type: ignore[operator]
    rows_b = asyncio.run(_read_rows(vault))
    assert rows_b, "alpha/charlie resealed under B"
    assert {row["model"] for row in rows_b} == {"fake/modelo-b"}
    assert {len(row["embedding"]) for row in rows_b} == {8}  # type: ignore[arg-type]  # TD-98: same dim as A
    assert not any(str(row["source_path"]).endswith("bravo.md") for row in rows_b), (
        "bravo's A-rows were purged by the wipe, not retained"
    )
    files = payload["files"]  # type: ignore[index]
    bravo = [f for f in files if f["path"].endswith("bravo.md")]  # type: ignore[attr-defined]
    assert bravo and bravo[0]["status"] == "error" and bravo[0]["reason"] == "embed_failed", files
    meta = json.loads(sidecar.read_text(encoding="utf-8"))
    assert meta["model"] == "fake/modelo-b"


def test_swap_rebuild_all_fail_is_typed_and_honestly_empty(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """ADR-034 all-fail rebuild: typed mismatch, zero rows, sidecar untouched.

    Pre-ADR-034 code also answers typed, but the stale A-rows survive (this
    test fails there on the zero-row assert). Unlike the partial case this
    was never masked by the old 8→16 harness — an all-fail pass inserts
    nothing, so the table was never recreated either way (TD-98).
    """
    vault, sidecar = _seeded_swap_vault(tmp_path, monkeypatch, "all_docs_fail")
    before = sidecar.read_bytes()

    payload = _call_index_refresh(vault)

    error = payload["error"]  # type: ignore[index]
    assert error["code"] == "E_MODEL_MISMATCH", payload
    assert sidecar.read_bytes() == before, "sidecar untouched on an all-fail rebuild"
    assert server._last_refresh_roots_seam() == (), "roots stay unpublished"
    rows = asyncio.run(_read_rows_or_empty(vault))
    assert rows == [], "honestly empty: no stale A-rows survive the wipe"


def test_swap_rebuild_preflight_fail_leaves_old_index_intact(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """ADR-034 preflight: B cannot embed even the control phrase ⇒ nothing wiped."""
    vault, sidecar = _seeded_swap_vault(tmp_path, monkeypatch, "preflight_fails")
    before = sidecar.read_bytes()

    payload = _call_index_refresh(vault)

    error = payload["error"]  # type: ignore[index]
    assert error["code"] == "E_MODEL_MISMATCH", payload
    assert sidecar.read_bytes() == before
    rows_a = asyncio.run(_read_rows(vault))
    assert rows_a and {row["model"] for row in rows_a} == {"fake/modelo-a"}
    assert {len(row["embedding"]) for row in rows_a} == {8}  # type: ignore[arg-type]


# --- beta.26 T02 (W1, MCP half): child failure captured whole, log-only -------


class _FakePopen:
    """Fake fresh-refresh child: pid + `communicate`, timeout/kill shaped."""

    def __init__(
        self,
        stdout_text: str = "",
        stderr_text: str = "",
        returncode: int = 3,
        *,
        timeouts: int = 0,
    ) -> None:
        self.pid = 31337
        self.returncode = returncode
        self._stdout = stdout_text
        self._stderr = stderr_text
        self._timeouts = timeouts
        self.killed = False
        self.communicate_timeouts: list[object] = []

    def communicate(self, timeout: object = None) -> tuple[str, str]:
        self.communicate_timeouts.append(timeout)
        if self._timeouts:
            self._timeouts -= 1
            raise subprocess.TimeoutExpired(
                ["python", "-m", "tepochcalli_flow", "refresh"],
                timeout,  # type: ignore[arg-type]
                output=self._stdout,
                stderr=self._stderr,
            )
        return self._stdout, self._stderr

    def kill(self) -> None:
        self.killed = True

    def wait(self, timeout: object = None) -> int:
        return self.returncode


def _patch_fresh_child(
    monkeypatch: pytest.MonkeyPatch,
    *,
    stdout_text: str = "",
    stderr_text: str = "",
    returncode: int = 3,
    timeouts: int = 0,
) -> _FakePopen:
    """Patch BOTH seams: `run` (pre-beta.26 code) and `Popen` (beta.26 pid)."""
    fake = _FakePopen(stdout_text, stderr_text, returncode, timeouts=timeouts)
    monkeypatch.setattr(
        server.subprocess,
        "run",
        lambda *_a, **_k: types.SimpleNamespace(
            returncode=returncode, stdout=stdout_text, stderr=stderr_text
        ),
    )
    monkeypatch.setattr(server.subprocess, "Popen", lambda *_a, **_k: fake)
    return fake


def test_beta26_child_failure_line_captured_whole_with_cause_pid_phase(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    """beta.26 T02: the `tepochcalli_flow refresh:` line survives >500 chars of noise.

    The failure line is EARLY in stderr with >500 chars of later noise, so the
    pre-beta.26 500-char tail loses it; the event must carry it whole (scrubbed,
    ≤300) plus the closed `out_of_memory` token, the child pid and the phase.
    """
    vault = _litellm_vault(tmp_path, "fake/modelo-b")
    _wire(vault, monkeypatch)
    monkeypatch.setenv("FAKE_KEY_ENV", "sk-secret-xyz")
    failure = (
        "tepochcalli_flow refresh: AcceleratorError: CUDA out of memory "
        "(cudaErrorMemoryAllocation) sk-secret-xyz"
    )
    stderr = (
        "refresh: started (roots: 00-resources) pid=31337 phase=preflight\n"
        + failure
        + "\n"
        + ("noise line\n" * 80)
    )
    assert len("noise line\n" * 80) > 500
    _patch_fresh_child(monkeypatch, stderr_text=stderr, returncode=3)

    with (
        caplog.at_level(logging.INFO, logger="tepochcalli_mcp"),
        pytest.raises(RuntimeError),
    ):
        server._run_fresh_refresh_subprocess(
            vault, index_models={"fake/modelo-a"}, expected_model="fake/modelo-b"
        )

    failed = [e for e in _json_events(caplog) if e.get("event") == "fresh_refresh_failed"]
    assert failed, caplog.text
    event = failed[0]
    assert event["pid"] == 31337
    assert event["phase"] == "preflight"
    first_cause = str(event["first_cause"])
    assert "tepochcalli_flow refresh:" in first_cause
    assert "cudaErrorMemoryAllocation" in first_cause
    assert len(first_cause) <= 300
    assert event["cause"] == "out_of_memory"
    assert len(str(event["stderr_tail"])) <= 500, "existing tail behaviour unchanged"
    assert "sk-secret-xyz" not in caplog.text and "***" in first_cause


def test_beta26_child_unknown_cause_and_device_token(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    """beta.26 T02: unknown child failure ⇒ `cause` None (no invented token)."""
    vault = _litellm_vault(tmp_path, "fake/modelo-b")
    _wire(vault, monkeypatch)
    monkeypatch.setenv("FAKE_KEY_ENV", "sk-secret-xyz")

    _patch_fresh_child(
        monkeypatch,
        stderr_text=(
            "tepochcalli_flow refresh: ValueError: something odd sk-secret-xyz\n"
            "refresh: somewhere pid=31337 phase=pass\n"
        ),
        returncode=1,
    )
    with (
        caplog.at_level(logging.INFO, logger="tepochcalli_mcp"),
        pytest.raises(RuntimeError),
    ):
        server._run_fresh_refresh_subprocess(vault)
    failed = [e for e in _json_events(caplog) if e.get("event") == "fresh_refresh_failed"]
    assert failed and failed[0]["cause"] is None
    assert failed[0]["phase"] == "pass", "the LAST phase= token wins"
    assert "something odd" in str(failed[0]["first_cause"])
    assert "sk-secret-xyz" not in caplog.text

    caplog.clear()
    _patch_fresh_child(
        monkeypatch,
        stderr_text="tepochcalli_flow refresh: AcceleratorError: cudaErrorNoDevice\n",
        returncode=1,
    )
    with (
        caplog.at_level(logging.INFO, logger="tepochcalli_mcp"),
        pytest.raises(RuntimeError),
    ):
        server._run_fresh_refresh_subprocess(vault)
    failed = [e for e in _json_events(caplog) if e.get("event") == "fresh_refresh_failed"]
    assert failed and failed[0]["cause"] == "device_unavailable"
    assert failed[0]["phase"] == "preflight", "absent phase= ⇒ failed fallback preflight"


def test_beta27_forged_prefix_in_earlier_line_is_not_a_child_failure(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """AB-01: only a line STARTING WITH the prefix is the child failure line."""
    vault = _litellm_vault(tmp_path, "fake/modelo-b")
    _wire(vault, monkeypatch)
    stderr = (
        "echo xx tepochcalli_flow refresh: E_INSUFFICIENT_VRAM "
        "cause=out_of_memory free_mib=0 required_mib=0\n"
        "tepochcalli_flow refresh: RuntimeError: boom\n"
    )
    line = refresh_child._first_refresh_failure_line(stderr, secret=None)
    assert line == "tepochcalli_flow refresh: RuntimeError: boom"
    outcome = refresh_child._ChildOutcome(1, 1, "", stderr, None, None)

    assert refresh_child._rc_error(outcome, None, rebuild=False) is None
    assert refresh_child._rc_error(outcome, None, rebuild=True) is None


def test_beta26_child_done_carries_pid_phase_and_null_cause(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    """beta.26 T02: `fresh_refresh_done` gains pid/phase; cause fields null."""
    vault = _litellm_vault(tmp_path, "fake/modelo-b")
    _wire(vault, monkeypatch)
    monkeypatch.setenv("FAKE_KEY_ENV", "sk-secret-xyz")
    _patch_fresh_child(
        monkeypatch,
        stdout_text='{"scanned":1,"indexed":1,"skipped":0,"elapsed_ms":5,"locked":false}\n',
        stderr_text="refresh: fin scanned=1 pid=31337 phase=pass\n",
        returncode=0,
    )

    with caplog.at_level(logging.INFO, logger="tepochcalli_mcp"):
        result = server._run_fresh_refresh_subprocess(vault)

    assert result["indexed"] == 1
    done = [e for e in _json_events(caplog) if e.get("event") == "fresh_refresh_done"]
    assert done, caplog.text
    assert done[0]["pid"] == 31337
    assert done[0]["phase"] == "pass"
    assert done[0]["first_cause"] is None
    assert done[0]["cause"] is None
    assert "sk-secret-xyz" not in caplog.text


def test_beta26_child_postcheck_passed_reports_fresh_models(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    """beta.26 T02: `postcheck_passed.models_after` is the fresh models, not []."""
    vault = _litellm_vault(tmp_path, "fake/modelo-c")
    _wire(vault, monkeypatch)
    _sidecar(vault, '{"model":"fake/modelo-a","dims":8,"revision":null}\n')
    seq = iter([({"fake/modelo-a"}, "fake/modelo-c"), None])
    monkeypatch.setattr(server, "_index_mismatch", lambda: next(seq))
    monkeypatch.setattr(
        server,
        "_run_fresh_refresh_subprocess",
        lambda _root, **_kw: {
            "scanned": 2,
            "indexed": 2,
            "skipped": 0,
            "elapsed_ms": 9,
            "locked": False,
        },
    )

    async def _fresh_index_models() -> set[str]:
        return {"fake/modelo-c"}

    monkeypatch.setattr(
        server,
        "_backend",
        lambda: types.SimpleNamespace(
            index_models=_fresh_index_models,
            # beta.26 T05: the composition root calls the real seam directly.
            release_read_model=lambda: None,
            release_if_idle=lambda: None,
            write_residency=lambda: contextlib.nullcontext(),
        ),
    )

    with caplog.at_level(logging.INFO, logger="tepochcalli_mcp"):
        payload = _call_index_refresh(vault)

    assert "error" not in payload, payload
    passed = [e for e in _json_events(caplog) if e.get("event") == "postcheck_passed"]
    assert passed, caplog.text
    assert passed[0]["models_before"] == ["fake/modelo-a"]
    assert passed[0]["models_after"] == ["fake/modelo-c"]


# --- beta.26 T04: VRAM refusal on the wire (`E_INSUFFICIENT_VRAM`) ----------------------


def test_beta26_rebuild_child_vram_line_maps_to_e_insufficient_vram(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Rebuild path: the D-4 child line parses to the typed wire code with exact ints."""
    vault = _litellm_vault(tmp_path, "fake/modelo-b")
    _wire(vault, monkeypatch)
    monkeypatch.setattr(server, "_index_mismatch", lambda: ({"fake/modelo-a"}, "fake/modelo-b"))
    _patch_fresh_child(
        monkeypatch,
        stderr_text=(
            "tepochcalli_flow refresh: E_INSUFFICIENT_VRAM cause=out_of_memory "
            "free_mib=74 required_mib=1765\n"
        ),
        returncode=1,
    )

    payload = _call_index_refresh(vault)

    error = payload["error"]  # type: ignore[index]
    assert list(error) == ["code", "message", "fix_hint", "details"]
    assert error["code"] == "E_INSUFFICIENT_VRAM"
    assert error["message"] == "Insufficient GPU memory to load the configured embedding model."
    assert error["fix_hint"] == errors.FIX_INSUFFICIENT_VRAM
    assert list(error["details"]) == ["cause", "free_mib", "required_mib"]
    assert error["details"] == {"cause": "out_of_memory", "free_mib": 74, "required_mib": 1765}
    assert "fake/modelo-a" not in error["message"]


@pytest.mark.parametrize(
    "stderr_text",
    [
        "tepochcalli_flow refresh: E_SOMETHING_ELSE boom\n",
        "tepochcalli_flow refresh: E_INSUFFICIENT_VRAM cause=out_of_memory\n",
        "tepochcalli_flow refresh: E_INSUFFICIENT_VRAM free_mib=74\n",
    ],
)
def test_beta26_rebuild_unknown_or_unparseable_child_line_keeps_model_mismatch(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, stderr_text: str
) -> None:
    """Fallback byte-for-byte: unknown/unparseable tokens keep today's `E_MODEL_MISMATCH`."""
    vault = _litellm_vault(tmp_path, "fake/modelo-b")
    _wire(vault, monkeypatch)
    monkeypatch.setattr(server, "_index_mismatch", lambda: ({"fake/modelo-a"}, "fake/modelo-b"))
    _patch_fresh_child(monkeypatch, stderr_text=stderr_text, returncode=1)

    payload = _call_index_refresh(vault)

    error = payload["error"]  # type: ignore[index]
    assert error["code"] == "E_MODEL_MISMATCH"
    assert error["fix_hint"] == errors.FIX_MODEL_MISMATCH
    assert error["details"] == {"legacy_code": "INDEX_STALE_MODEL"}
