"""Backend de lectura del vault: `_VaultSearchBackend` — adaptador del puerto (W2/A-02).

Módulo de INFRAESTRUCTURA de la capa MCP (como `adapters/lancedb_reader` en el
flow y al lado de `embedder.py`): implementa el puerto fino `SearchBackend`
(`tools/search.py`, decisión T2 — el handler depende del puerto, no del motor)
y alimenta `rag_status` vía su DTO `IndexMeta` (T4). Es el SEGUNDO adaptador
del server y con el composition root (`server.py`, que lo construye e inyecta)
son los únicos módulos de la capa MCP que tocan el motor (`lancedb`, `cocoindex`
— solo en el corte de lectura). Solo lectura.
"""

from __future__ import annotations

import contextlib
import threading
from collections.abc import AsyncIterator, Callable
from pathlib import Path
from typing import TYPE_CHECKING, NamedTuple

from tepochcalli_flow import citation
from tepochcalli_flow.config import Config
from tepochcalli_flow.layout import DB_RELPATH, TABLE_NAME
from tepochcalli_flow.ports import ChunkReader, CitedChunk

from tepochcalli_mcp import embedder
from tepochcalli_mcp.tools.rag_status import IndexMeta  # DTO del contrato de rag_status (T4)

if TYPE_CHECKING:
    from lancedb.table import AsyncTable


_models_generation = 0
"""Contador de versión del índice: la invalidación EXPLÍCITA de su caché.

El ÚNICO escritor del índice en este proceso son los handlers de refresh
(`index_refresh`/`add_source`, que en el composition root comparten
`_refresh_once`); cada refresh efectivo llama `invalidate_models_cache()`. Se
prefiere al `mtime` de lancedb 0.40 porque un `rename`/`version` interno no
garantiza un mtime fiable y el contrato exige ver el modelo NUEVO tras un
refresh sin reiniciar el proceso (test de `test_mcp_server_backend`).
"""


def invalidate_models_cache() -> None:
    """Invalida el estado cacheado del índice tras un refresh (write path)."""
    global _models_generation
    _models_generation += 1


class _IndexState(NamedTuple):
    """Estado cacheable del índice derivado de UNA lectura de la tabla.

    Solo lo que `search` necesita (`rows` + `models`): `indexed_at` NO entra
    aquí — una tabla legacy/parcial sin esa columna debe seguir sirviendo
    búsquedas (el gate de modelo solo mira `model`).
    """

    rows: int
    models: frozenset[str]


class _VaultSearchBackend:
    """`SearchBackend` sobre el vault real: lector Phase 1 + estado del índice.

    Implementa el puerto fino que `tools/search.py` consume (decisión T2:
    el handler depende del puerto, no del motor). Solo lectura. El lector y su
    embedder se construyen en la PRIMERA búsqueda (no en el arranque): el
    proceso stdio no paga el coste de torch y del embedder hasta que alguien busca.
    """

    def __init__(self, vault_root: Path, config: Config) -> None:
        """Prepara el backend sobre `vault_root` con su config resuelta."""
        self._vault_root = vault_root
        self._config = config
        self._reader: ChunkReader | None = None
        self._reader_lock = threading.Lock()
        """Candado de la construcción perezosa del lector (doble chequeo en `cited_chunks`)."""
        self._state_cache: tuple[int, _IndexState] | None = None
        self._db_size_cache: tuple[int, int] | None = None

    @property
    def config(self) -> Config:
        """Config con la que se construyó este backend (R2: la compara `_backend()`)."""
        return self._config

    @property
    def expected_model(self) -> str:
        """Modelo configurado — el MISMO id que las filas guardan en `model` (ADR-006)."""
        return citation.model_id(self._config)

    async def index_models(self) -> set[str]:
        """Conjunto de `model` de las filas: vacío ⇒ índice inexistente (`INDEX_EMPTY`).

        Sale del estado cacheado por `_index_state`: la proyección de filas
        (O(n) en ancho mínimo) se paga UNA vez por refresh efectivo, no en cada
        búsqueda. Tabla EXISTENTE pero ilegible ⇒ el `ValueError` SUBE (el
        guard lo vuelve `INTERNAL`) — roto ya no finge vacío.
        """
        return set((await self._index_state()).models)

    async def index_meta(self) -> IndexMeta:
        """DTO de estado del índice para `rag_status` (T4) — derivado, sin estado nuevo.

        `rows`/`models` salen del MISMO estado cacheado que `index_models` (una
        lectura por refresh); `db_size_bytes` = walk de TODO
        `<vault>/.tepochcalli/db/`, cacheado por la misma generación (la spec dice
        `db/`, no solo el `.lance`). `last_refresh` se lee APARTE con su propia
        proyección de `indexed_at`: `search` no puede depender de esa columna, así
        que una tabla sin ella sigue sirviendo búsquedas y solo `rag_status`
        escala (`INTERNAL`) — el contrato pre-ola de este DTO.
        """
        state = await self._index_state()
        return IndexMeta(
            rows=state.rows,
            models=set(state.models),
            last_refresh=None if state.rows == 0 else await self._last_refresh(),
            db_size_bytes=self._db_size_bytes(),
        )

    @contextlib.asynccontextmanager
    async def _open_table(self) -> AsyncIterator[AsyncTable | None]:
        """Apertura de solo lectura de `chunks` — `None` si DB/tabla AUSENTE.

        Revisión Phase 2: la diferenciación vacío vs ROTO es honesta — DB
        ausente ∉ conectar (`connect_async` crearía el directorio) y tabla
        ausente se distingue con `list_tables()`; si la tabla EXISTE y es
        ilegible (`ValueError` de lancedb 0.40: esquema incompatible) el error
        ESCALA al caller → `internal_guard` ⇒ `INTERNAL` — jamás se finge
        `INDEX_EMPTY` con índice roto.
        """
        import lancedb  # adaptador: con el composition root, el único motor tocado aquí

        db_uri = self._vault_root / DB_RELPATH
        if not db_uri.exists():
            yield None
            return
        db = await lancedb.connect_async(str(db_uri))
        try:
            names = (await db.list_tables()).tables
            if TABLE_NAME not in names:
                yield None
                return
            yield await db.open_table(TABLE_NAME)
        finally:
            db.close()  # type: ignore[no-untyped-call]  # close() sin anotar en lancedb 0.40.0

    async def _index_state(self) -> _IndexState:
        """Estado del índice cacheado por `_models_generation` (una lectura por refresh).

        La generación se lee ANTES del `await`: si un refresh la incrementa
        durante la lectura, el valor guardado queda con la vieja y la siguiente
        llamada recalcula — nunca se publica un modelo equivocado.
        """
        generation = _models_generation
        cached = self._state_cache
        if cached is not None and cached[0] == generation:
            return cached[1]
        state = await self._read_index_state()
        self._state_cache = (generation, state)
        return state

    async def _read_index_state(self) -> _IndexState:
        """`count_rows()` (O(1)) y, SOLO con filas, UNA proyección de `model`.

        Índice vacío ⇒ sin proyección (antes se materializaba una fila por
        chunk en cada búsqueda y el `count_rows` ni se usaba). Ver `_open_table`
        para el borde de ausencia/ilegibilidad (roto ⇒ escala).

        shortcut: lancedb 0.40.0 no expone `execute_sql` (DISTINCT como
        pushdown); la proyección O(n) se recalcula por refresh efectivo, no por
        búsqueda.
        """
        async with self._open_table() as table:
            if table is None:  # DB o tabla AUSENTE: índice inexistente (vacío honesto)
                return _IndexState(0, frozenset())
            total = await table.count_rows()
            if total == 0:
                return _IndexState(0, frozenset())
            rows: list[dict[str, object]] = await table.query().select(["model"]).to_list()
        return _IndexState(total, frozenset(str(row["model"]) for row in rows))

    async def _last_refresh(self) -> str | None:
        """`max(indexed_at)` con su PROPIA proyección — solo la consume `rag_status`.

        ISO-8601 UTC con offset fijo ⇒ orden lexicográfico = cronológico. No se
        cachea: `rag_status` es raro y una tabla sin `indexed_at` escala a
        `INTERNAL` (contrato pre-ola), sin tocar el camino de `search`.
        """
        async with self._open_table() as table:
            if table is None:
                return None
            rows: list[dict[str, object]] = await table.query().select(["indexed_at"]).to_list()
        return max((str(row["indexed_at"]) for row in rows), default=None)

    def _db_size_bytes(self) -> int:
        """Walk de `db/` cacheado por la misma generación del estado del índice.

        El artefacto (LanceDB + estado del engine) solo crece con un refresh, que
        ya invalida esta caché: `rag_status` repetido no repite el `rglob`.
        """
        generation = _models_generation
        cached = self._db_size_cache
        if cached is not None and cached[0] == generation:
            return cached[1]
        db_root = self._vault_root / DB_RELPATH.parent
        size = (
            sum(path.stat().st_size for path in db_root.rglob("*") if path.is_file())
            if db_root.is_dir()
            else 0
        )
        self._db_size_cache = (generation, size)
        return size

    async def cited_chunks(
        self, query: str, top_k: int, path_filter: str | None
    ) -> list[CitedChunk]:
        """Búsqueda por el puerto `ChunkReader` — el adaptador vectoriza la query (T2).

        El corte se construye con `_read_embedder` (este módulo, fábrica T6/D59):
        usa `SentenceTransformerEmbedder` sobre el **mismo path local** que el
        write path. Si el snapshot falta, `EmbedderModelError` sube al handler
        ⇒ `E_MODEL_INVALID` sin descargar nada.
        """
        if self._reader is None:
            # Doble chequeo bajo candado: dos búsquedas frías en paralelo no
            # deben construir dos lectores (y dos ops/modelos) en carrera.
            with self._reader_lock:
                if self._reader is None:
                    from tepochcalli_flow.adapters.lancedb_reader import LanceDBChunkReader

                    self._config.apply_model_cache_env()
                    self._reader = LanceDBChunkReader(
                        self._vault_root / DB_RELPATH,
                        embed=_read_embedder(self._config),
                    )
        return await self._reader.search(query, top_k, path_filter)


def _local_op(path: Path, device: str) -> embedder.AsyncEmbedder:
    """Op local de cocoindex (import perezoso: el arranque stdio no carga torch)."""
    from cocoindex.ops.sentence_transformers import SentenceTransformerEmbedder

    return SentenceTransformerEmbedder(str(path), device=device)


def _api_op(model: str, api_key: str, kwargs: dict[str, str]) -> embedder.AsyncEmbedder:
    """Op de API de cocoindex (import perezoso: `litellm` no entra sin usarse).

    Rasgos de la op que el producto hereda (verificados en `ops/litellm.py`):
    reintentos con backoff exponencial (1 s ×2, tope 30 s) dentro del deadline
    `timeout` — cierra TD-16; batching de 64
    (`@coco.fn.as_async(batching=True, max_batch_size=64)`); y un texto que
    empieza por `data:…;base64,`, `gs://` o `files/` se incrusta con un espacio
    delante — igual en write y read porque AMBOS usan esta op, así que la
    búsqueda sigue siendo consistente.

    Adenda D-ATTEMPTS (N1b): la op de lectura nace con `timeout=120`
    (`embedder.EMBED_TIMEOUT`, misma constante `EMBED_TIMEOUT_SECONDS` del
    flow): el bound del caller ya era 120 s; sin esto la corrutina seguía
    reteniendo el lock serializado hasta 600 s tras el timeout del caller.
    """
    from cocoindex.ops.litellm import LiteLLMEmbedder

    # `kwargs` sale de la construcción única (`litellm_model_and_kwargs` en el
    # flow, vía `embedder.build_read_cut`): `api_base`/`api_version` si aplica.
    # Misma firma instalada que en el write path: `**kwargs` es passthrough a
    # `litellm.aembedding` sin tipar — borde acotado con ignore puntual.
    return LiteLLMEmbedder(
        model,
        api_key=api_key,
        timeout=embedder.EMBED_TIMEOUT,
        **kwargs,  # type: ignore[arg-type]
    )


def _read_embedder(config: Config) -> Callable[[str], list[float]]:
    """Fábrica del corte de LECTURA (T6/D59) — una sola implementación.

    Construye la op de cocoindex con el **path estable** del snapshot
    (`config.embedding_model_path`) y se la pasa a `embedder.build_read_cut`
    (que aplica la estrategia de provider y el dialecto de errores). El módulo
    `embedder` NO importa `cocoindex`: la frontera se cruza solo en este
    módulo adaptador y en el composition root, como con `lancedb`/`markitdown`.

    - `local`: `SentenceTransformerEmbedder(str(path), device=…)` — la op
      acepta «name **or path**» (fuente instalada: `ops/sentence_transformers.py:59-65`).
    - `api`: `LiteLLMEmbedder(model, api_key=…)` — constructor inerte; los
      reintentos con backoff y el batching de 64 son de la op (TD-16).
    """
    return embedder.build_read_cut(
        config,
        local_op_factory=_local_op,
        api_op_factory=_api_op,
    )
