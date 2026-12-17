"""Beta.23: cura MCP del swap de modelo — guardias de regresión.

Nivel de prueba declarado (iii): engine real en subprocesos — el índice A nace
con el fake embedder de los tests de engine (patrón beta19, dims 8) y el
rebuild B corre por el subproceso FRESCO real (`python -m tepochcalli_flow
refresh`, CLI de producción) con un `litellm` fake por `PYTHONPATH` (dims 16
según el modelo). Sin descarga de modelo real: lo que se prueba es el
cableado seam-MCP → detección de mismatch → subproceso fresco → filas del
modelo nuevo, que es el requisito previo para retirar `reindex` del wizard.
"""

from __future__ import annotations

import asyncio
import json
import os
import subprocess
import sys
import types
from pathlib import Path

import pytest
from tepochcalli_flow import app as flow_app
from tepochcalli_flow.config import load_config
from tepochcalli_flow.layout import DB_RELPATH, TABLE_NAME
from tepochcalli_mcp import errors, server
from tepochcalli_mcp.tools import index_refresh as index_refresh_handler

SHA40 = "a" * 40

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
    dims = 16 if "modelo-b" in str(model) else 8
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
    """(i) Mismatch + subproceso fresco que falla ⇒ `E_MODEL_MISMATCH`, jamás INTERNAL."""
    vault = _vault(
        tmp_path,
        '[embedding]\nprovider = "litellm"\nmodel = "fake/modelo-b"\n'
        'env_name_api_key = "FAKE_KEY_ENV"\n',
    )
    _wire(vault, monkeypatch)
    monkeypatch.setenv("FAKE_KEY_ENV", "sk-fake-test")
    monkeypatch.setattr(server, "_index_mismatch", lambda: ({"fake/modelo-a"}, "fake/modelo-b"))

    def _boom(_vault_root: Path) -> dict[str, object]:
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
    assert called == [], "el Δ en proceso jamás corre con mismatch (lifespan caliente)"


def test_mismatch_successful_rebuild_synthesizes_report_and_updates_sidecar(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """(i bis) Rebuild fresco OK ⇒ reporte de 6 claves + sidecar al modelo nuevo."""
    vault = _vault(
        tmp_path,
        '[embedding]\nprovider = "litellm"\nmodel = "fake/modelo-b"\n'
        'env_name_api_key = "FAKE_KEY_ENV"\n',
    )
    _wire(vault, monkeypatch)
    monkeypatch.setattr(server, "_index_mismatch", lambda: ({"fake/modelo-a"}, "fake/modelo-b"))
    monkeypatch.setattr(
        server,
        "_run_fresh_refresh_subprocess",
        lambda _root: {
            "scanned": 2,
            "indexed": 2,
            "skipped": 0,
            "elapsed_ms": 9,
            "locked": False,
        },
    )
    db_dir = vault / ".tepochcalli" / "db"
    db_dir.mkdir(parents=True)
    (vault / DB_RELPATH).mkdir(parents=True)  # el subproceso real la crearía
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
    """(ii) device=cuda + torch solo-CPU ⇒ tipado (`E_MODEL_INVALID`), cero escritura."""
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
    assert error["code"] == "E_MODEL_INVALID", "tipado accionable, jamás INTERNAL"
    assert error["code"] != "INTERNAL"
    assert called == [], "sin build CUDA no se indexa nada"
    assert _snapshot() == before, "cero escrituras: ni lock, ni db, ni modelos"

    # Y en el flow directo: `_build_embedder` nombra el device ANTES de
    # materializar snapshot alguno (misma guardia, capa del motor).
    with pytest.raises(Exception) as excinfo:  # noqa: B017 — se pinza por nombre de clase
        flow_app._build_embedder(load_config(vault))
    assert type(excinfo.value).__name__ == "DeviceUnsupportedError"
    assert not (vault / ".tepochcalli" / "models").exists()


def test_add_source_inherits_typed_mismatch_and_device(tmp_path: Path) -> None:
    """`add_source` comparte el seam: mismatch/device tipados, jamás INTERNAL.

    El fichero YA se escribió cuando el refresh falla — queda en el vault y
    se indexa con el `index_refresh()` posterior al arreglo (misma semántica
    que el `E_API_AUTH` de T6 en esta tool).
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
        raise mcp_embedder.EmbedderModelError("device CUDA no disponible")

    for label, refresh, code in (
        ("mismatch", _raise_mismatch, "E_MODEL_MISMATCH"),
        ("device", _raise_device, "E_MODEL_INVALID"),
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
    """(iii) Swap real A(8d)→B(16d): `index_refresh` reconstruye vía subproceso fresco.

    Nivel alcanzado: declarado en el docstring del módulo (fakes de engine +
    CLI real con litellm fake); sin descarga de modelo real en este entorno.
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

    # A: índice inicial con el fake embedder de engine (subproceso, dims 8).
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
    assert proc_a.returncode == 0, f"indexado A abortó:\n{proc_a.stderr}"
    rows_a = asyncio.run(_read_rows(vault))
    assert rows_a and {row["model"] for row in rows_a} == {"fake/modelo-a"}
    assert {len(row["embedding"]) for row in rows_a} == {8}  # type: ignore[arg-type]

    # Swap de config A→B (mismo proceso MCP caliente: caches de proceso fuera).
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
    assert {row["model"] for row in rows_b} == {"fake/modelo-b"}, "filas del modelo nuevo"
    assert {len(row["embedding"]) for row in rows_b} == {16}  # type: ignore[arg-type]

    meta = json.loads((db_dir / "index-meta.json").read_text(encoding="utf-8"))
    assert meta["model"] == "fake/modelo-b" and meta["dims"] is None
