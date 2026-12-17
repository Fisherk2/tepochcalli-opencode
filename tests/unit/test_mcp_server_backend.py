"""R2 (riesgo de CP-B) + el borde de solo lectura del índice (review Phase 2, 2026-10-27).

El problema: `_backend_instance` cacheaba `Config` + lector POR PROCESO
mientras `rag_status` recargaba el toml por llamada (T4) — tras un swap de
modelo (ADR-008: `tepochcalli config embedder` + reindex en la MISMA sesión),
`search` nombraría la config VIEJA como «actual» y compararía el índice nuevo
contra el modelo antiguo.

**Decisión (documentada aquí, en `_backend()` y en el reporte T6):**
RE carga barata por invocación (`load_config` = lectura de toml, µs — el
coste caro es el embedder, que sigue perezoso) + RECONSTRUCCIÓN del backend
cuando la config cambió (`Config.__eq__` compara secciones, no `models_dir`).
Así `search` y `rag_status` nombran SIEMPRE la misma config en una sesión, y
el lector/embedder del swap nuevo se construye en la primera búsqueda
posterior (reader perezoso: nada de carga de modelo en el rebuild mismo).
"""

from __future__ import annotations

import asyncio
import sys
import threading
import time
import types
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, field
from pathlib import Path

import pytest
from tepochcalli_flow.config import load_config
from tepochcalli_flow.layout import DB_RELPATH, TABLE_NAME
from tepochcalli_mcp import backend as backend_module
from tepochcalli_mcp import server

NEW_MODEL = "openai/text-embedding-3-small"


def _wire_vault(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    """Vault temporal como raíz del server + reinicio del cache de proceso."""
    monkeypatch.setattr(server, "_backend_instance", None)
    monkeypatch.setenv("TEPOCHCALLI_VAULT_ROOT", str(tmp_path))


def test_backend_is_cached_while_the_config_is_unchanged(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Sin cambios, la factory cachea: una sola construcción por sesión (criterio T2)."""
    _wire_vault(tmp_path, monkeypatch)

    first = server._backend()

    assert server._backend() is first
    assert first.expected_model is not NEW_MODEL


def test_backend_construction_under_thread_race_builds_exactly_once(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Beta.15: `_backend()` entra vía `asyncio.to_thread` desde cada request.

    Ocho hilos saliendo a la vez con la construcción ralentizada (ventana del
    check-then-set ensanchada) deben construir UN backend y recibir el mismo
    objeto — sin el candado, construían varios (y varias ops/modelos).
    """
    _wire_vault(tmp_path, monkeypatch)
    builds: list[int] = []
    barrier = threading.Barrier(8)
    real_backend = server._VaultSearchBackend

    class _SlowBackend(real_backend):  # type: ignore[valid-type, misc]
        def __init__(self, *args: object, **kwargs: object) -> None:
            builds.append(1)
            time.sleep(0.05)  # ensancha la ventana check-then-set a propósito
            super().__init__(*args, **kwargs)  # type: ignore[arg-type]

    monkeypatch.setattr(server, "_VaultSearchBackend", _SlowBackend)

    def _race() -> object:
        barrier.wait(timeout=10)
        return server._backend()

    with ThreadPoolExecutor(max_workers=8) as pool:
        results = list(pool.map(lambda _i: _race(), range(8)))

    assert len(builds) == 1, f"construcciones bajo carrera: {len(builds)} (esperado: 1)"
    assert all(result is results[0] for result in results)


def test_backend_rebuilds_after_a_config_swap_in_the_same_session(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Swap (ADR-008) en la misma sesión ⇒ backend NUEVO con la config NUEVA (R2)."""
    _wire_vault(tmp_path, monkeypatch)
    first = server._backend()
    config_dir = tmp_path / ".tepochcalli"
    config_dir.mkdir(parents=True)
    (config_dir / "tepochcalli.toml").write_text(
        f'[embedding]\nprovider = "litellm"\nmodel = "{NEW_MODEL}"\n',
        encoding="utf-8",
    )

    swapped = server._backend()

    assert swapped is not first, "R2: el cache viejo NO puede sobrevivir a un swap de config"
    assert swapped.expected_model == NEW_MODEL, "la config nombrada por search es la NUEVA"
    assert server._backend() is swapped, "tras el rebuild vuelve a cachebar (sin rebuild en bucle)"


def test_unreadable_table_escalates_instead_of_faking_empty(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """`ValueError` de lancedb sobre una tabla EXISTENTE pero ilegible ⇒ ESCALA (review 2026-10-27).

    Semántica NUEVA (roto ≠ vacío): solo la ausencia (DB o tabla) devolvía
    antes el vacío honesto de `INDEX_EMPTY`; una tabla con esquema
    incompatible es un índice ROTO — fingir `rows == 0` escondía el fallo —
    y el `ValueError` sube para que `internal_guard` lo vuelva `INTERNAL`.
    """
    import lancedb
    from tepochcalli_flow.config import load_config
    from tepochcalli_flow.layout import DB_RELPATH, TABLE_NAME

    (tmp_path / DB_RELPATH).mkdir(parents=True)  # la DB existe: el fallo es de LECTURA

    class _UnreadableDb:
        """Entrada que LISTA la tabla pero falla al abrirla (esquema incompatible)."""

        async def list_tables(self) -> object:
            return types.SimpleNamespace(tables=[TABLE_NAME])

        async def open_table(self, name: str) -> object:
            raise ValueError(f"tabla {name} ilegible (esquema incompatible)")

        def close(self) -> None:
            """`close()` sync sin anotar en lancedb 0.40.0 — el backend no lo espera."""

    async def _connect(_uri: str) -> _UnreadableDb:
        return _UnreadableDb()

    monkeypatch.setattr(lancedb, "connect_async", _connect)
    backend = server._VaultSearchBackend(tmp_path, load_config(tmp_path))

    with pytest.raises(ValueError, match="ilegible"):
        asyncio.run(backend.index_models())
    with pytest.raises(ValueError, match="ilegible"):
        asyncio.run(backend.index_meta())


def test_table_absent_after_db_exists_yields_the_honest_empty(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """DB presente pero SIN tabla `chunks` ⇒ set() / meta vacío (`INDEX_EMPTY`, no `INTERNAL`).

    La diferenciación review 2026-10-27: la ausencia se detecta CON
    `list_tables()` (lancedb 0.40) ANTES de abrir, sin fingir el vacío por
    código de excepción — y sin conectar cuando ni siquiera existe `db/`.
    """
    import lancedb
    from tepochcalli_flow.config import load_config

    class _EmptyDb:
        async def list_tables(self) -> object:
            return types.SimpleNamespace(tables=[])

        async def open_table(self, name: str) -> object:
            raise AssertionError(f"no se debe abrir {name}: la tabla no existe")

        def close(self) -> None:
            """`close()` sync sin anotar en lancedb 0.40.0 — el backend no lo espera."""

    async def _connect(_uri: str) -> _EmptyDb:
        return _EmptyDb()

    monkeypatch.setattr(lancedb, "connect_async", _connect)
    backend = server._VaultSearchBackend(tmp_path, load_config(tmp_path))

    assert asyncio.run(backend.index_models()) == set()
    meta = asyncio.run(backend.index_meta())
    assert (meta["rows"], meta["models"], meta["last_refresh"]) == (0, set(), None)


# --- eje perf: la caché de modelos (sin proyectar el índice entero por búsqueda) ---------


class _FakeQuery:
    """`AsyncQuery` mínimo: registra la proyección y devuelve las filas vigentes."""

    def __init__(self, table: _FakeTable) -> None:
        self._table = table
        self._columns: tuple[str, ...] = ()

    def select(self, columns: list[str]) -> _FakeQuery:
        self._columns = tuple(columns)
        return self

    async def to_list(self) -> list[dict[str, object]]:
        self._table.select_calls.append(self._columns)
        if not self._columns:
            return [dict(row) for row in self._table.rows]
        # lancedb real falla si se proyecta una columna ausente: el fake lo emula
        for row in self._table.rows:
            missing = [column for column in self._columns if column not in row]
            if missing:
                raise ValueError(f"No field named {missing[0]}")
        return [{column: row[column] for column in self._columns} for row in self._table.rows]


class _FakeTable:
    """Tabla `chunks` con filas mutables: espía `count_rows` y las proyecciones."""

    def __init__(self, rows: list[dict[str, object]]) -> None:
        self.rows = rows
        self.count_calls = 0
        self.select_calls: list[tuple[str, ...]] = []

    async def count_rows(self) -> int:
        self.count_calls += 1
        return len(self.rows)

    def query(self) -> _FakeQuery:
        return _FakeQuery(self)


class _FakeDb:
    """Conexión mínima que lista y abre la tabla falsa."""

    def __init__(self, table: _FakeTable) -> None:
        self._table = table

    async def list_tables(self) -> object:
        return types.SimpleNamespace(tables=[TABLE_NAME])

    async def open_table(self, name: str) -> _FakeTable:
        assert name == TABLE_NAME
        return self._table

    def close(self) -> None:
        """`close()` sync sin anotar en lancedb 0.40.0 — el backend no lo espera."""


def _install_fake_table(monkeypatch: pytest.MonkeyPatch, table: _FakeTable, vault: Path) -> None:
    """Vault con DB presente + `lancedb.connect_async` apuntando a la tabla falsa."""
    import lancedb

    (vault / DB_RELPATH).mkdir(parents=True)

    async def _connect(_uri: str) -> _FakeDb:
        return _FakeDb(table)

    monkeypatch.setattr(lancedb, "connect_async", _connect)


def test_models_on_empty_index_uses_count_rows_and_never_projects(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Índice vacío: `count_rows()` (O(1)) decide el vacío SIN proyectar filas."""
    table = _FakeTable([])
    _install_fake_table(monkeypatch, table, tmp_path)
    backend = server._VaultSearchBackend(tmp_path, load_config(tmp_path))

    assert asyncio.run(backend.index_models()) == set()
    assert table.count_calls == 1, "el vacío se decide con count_rows"
    assert table.select_calls == [], "sin filas NO se materializa ninguna proyección"


def test_models_cache_serves_stale_until_the_generation_is_bumped(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Caché por generación: sin invalidar sirve el estado viejo; al bumpear, el nuevo."""
    table = _FakeTable([{"model": "modelo-A", "indexed_at": "2026-01-01T00:00:00+00:00"}])
    _install_fake_table(monkeypatch, table, tmp_path)
    backend = server._VaultSearchBackend(tmp_path, load_config(tmp_path))

    assert asyncio.run(backend.index_models()) == {"modelo-A"}
    table.rows = [{"model": "modelo-B", "indexed_at": "2026-02-02T00:00:00+00:00"}]
    assert asyncio.run(backend.index_models()) == {"modelo-A"}, "sin invalidar NO re-lee"

    backend_module.invalidate_models_cache()  # lo que hace un refresh efectivo

    assert asyncio.run(backend.index_models()) == {"modelo-B"}, "invalidar ⇒ modelo nuevo"


def test_index_meta_derives_last_refresh_with_its_own_projection(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """`index_meta` lee `max(indexed_at)` con su PROPIA proyección (fuera de `search`)."""
    table = _FakeTable(
        [
            {"model": "modelo-A", "indexed_at": "2026-01-01T00:00:00+00:00"},
            {"model": "modelo-A", "indexed_at": "2026-03-03T00:00:00+00:00"},
        ]
    )
    _install_fake_table(monkeypatch, table, tmp_path)
    backend = server._VaultSearchBackend(tmp_path, load_config(tmp_path))

    meta = asyncio.run(backend.index_meta())

    assert (meta["rows"], meta["models"]) == (2, {"modelo-A"})
    assert meta["last_refresh"] == "2026-03-03T00:00:00+00:00"
    assert ("indexed_at",) in table.select_calls


def test_model_only_table_serves_search_and_index_models(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Tabla legacy/parcial sin `indexed_at`: `search` sigue sirviendo; `rag_status` escala.

    Contrato pre-ola: `index_models` (gate de `search`) proyecta SOLO `model`, así
    que una tabla sin `indexed_at` no rompe búsquedas; `index_meta` lee esa columna
    aparte y su `ValueError` sube a `INTERNAL` (roto ≠ vacío, sin enmascararlo).
    """
    table = _FakeTable([{"model": "modelo-A"}])
    _install_fake_table(monkeypatch, table, tmp_path)
    backend = server._VaultSearchBackend(tmp_path, load_config(tmp_path))

    assert asyncio.run(backend.index_models()) == {"modelo-A"}
    assert table.select_calls == [("model",)], "el camino de search no proyecta indexed_at"
    with pytest.raises(ValueError, match="indexed_at"):
        asyncio.run(backend.index_meta())


@dataclass
class _FakeReport:
    """Sustituto de `RefreshReport` para `asdict` (campos del contrato de refresh)."""

    scanned: int = 0
    indexed: int = 0
    skipped: int = 0
    elapsed_ms: int = 1
    locked: bool = False
    roots: list[str] = field(default_factory=list)


def test_refresh_invalidates_the_models_cache_without_restarting(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """`index_refresh` (modelo A) → `search` ve B tras el refresh, SIN reiniciar el proceso.

    Pina la cadena completa: `_refresh_once` (el ÚNICO escritor) invalida la
    generación del `backend` y la siguiente lectura de modelos ve el índice NUEVO.
    """
    table = _FakeTable([{"model": "modelo-A", "indexed_at": "2026-01-01T00:00:00+00:00"}])
    _install_fake_table(monkeypatch, table, tmp_path)
    backend = server._VaultSearchBackend(tmp_path, load_config(tmp_path))
    assert asyncio.run(backend.index_models()) == {"modelo-A"}

    def _refresh_blocking(
        directories: tuple[str, ...] | None = None, *, latency_gate: bool = True
    ) -> _FakeReport:
        table.rows = [{"model": "modelo-B", "indexed_at": "2026-02-02T00:00:00+00:00"}]
        return _FakeReport(roots=list(directories or ()))

    fake_app = types.ModuleType("tepochcalli_flow.app")
    # Beta.23: `_refresh_once` resuelve el vault vía el seam del composition
    # root ANTES del Δ (guardia de device/detección de mismatch) — el fake
    # debe exponer la misma superficie de `app` que el root importa.
    fake_app.VAULT_ROOT_ENV = "TEPOCHCALLI_VAULT_ROOT"
    fake_app.resolve_vault_root = lambda: tmp_path
    fake_app.EmbeddingApiKeyMissingError = type("EmbeddingApiKeyMissingError", (Exception,), {})
    # D-GATE beta.18: el composition root importa también la excepción de latencia.
    fake_app.ProviderLatencyGateError = type("ProviderLatencyGateError", (Exception,), {})
    fake_app.refresh_blocking = _refresh_blocking
    monkeypatch.setitem(sys.modules, "tepochcalli_flow.app", fake_app)

    report = server._refresh_once(())

    assert report["locked"] is False
    assert asyncio.run(backend.index_models()) == {"modelo-B"}, (
        "el refresh invalida la caché: search ve el modelo nuevo sin reiniciar"
    )
