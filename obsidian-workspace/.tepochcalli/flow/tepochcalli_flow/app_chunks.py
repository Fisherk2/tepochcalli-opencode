"""Núcleo por contenido + sellado por fichero del flow (F5.3, extraído en I6).

Extracción mecánica desde `app.py` (corrector beta.17): este módulo NO importa
`app` — la dependencia corre en una dirección (`app` → `app_chunks`), como el
resto del paquete. Aquí viven el registro de outcomes de la pasada, el hash
streaming de contenido, el núcleo memoizado por contenido (extraer+trocear+
embeber, sin ruta), la capa fina de sellado por fichero (memoizada por
ruta+hash+digest) y el consumo incremental de núcleos con concurrencia acotada.
"""

from __future__ import annotations

import asyncio
import hashlib
import os
import threading
import time
from collections.abc import Awaitable, Callable, Sequence
from dataclasses import dataclass
from datetime import UTC, datetime
from pathlib import Path
from typing import Final

import cocoindex as coco
import numpy as np
from cocoindex.connectors import lancedb
from cocoindex.resources.id import IdGenerator

from . import config as flow_config
from . import progress, source
from .citation import normalize_source_path
from .embed_batch import embed_texts
from .models import EMBEDDER, ROOT_KEY, ChunkRow, FileDetail
from .parsers import ExtractionError, chunk_document, extract_text

_pass_lock = threading.Lock()
"""Candado del registro de outcomes de la pasada (componentes en hilos del engine)."""

_pass_outcomes: dict[str, FileDetail] = {}
"""Resultado por fichero de la pasada en curso (F4.2): éxito en `index_file`,
error vía `_observe_component_failure`. Se limpia en cada `refresh_blocking`
(bajo el lock de refresh, que serializa las pasadas) y `build_flow` lo cosecha
al tally al terminar el `mount_each`. Un binario SIN outcome fue omitido por
el memo: el merge lo lee como `skipped`/`unchanged`."""

_pass_starts: dict[str, float] = {}
"""`monotonic` de entrada a `index_file` por ruta, para medir `ms` también en error."""


def _record_pass_start(path: str) -> None:
    """Anota la entrada de un fichero a procesar (para su `ms`, también si falla)."""
    with _pass_lock:
        _pass_starts[path] = time.monotonic()


def _record_pass_outcome(detail: FileDetail) -> None:
    """Publica el resultado final de un fichero en la pasada en curso."""
    with _pass_lock:
        _pass_outcomes[detail.path] = detail
        _pass_starts.pop(detail.path, None)


def _clear_pass_outcomes() -> None:
    """Vacía el registro al abrir una pasada (lo llama `refresh_blocking` con lock)."""
    with _pass_lock:
        _pass_outcomes.clear()
        _pass_starts.clear()


def _pass_outcomes_snapshot() -> tuple[FileDetail, ...]:
    """Foto de los outcomes al cerrar el `mount_each` de la pasada."""
    with _pass_lock:
        return tuple(_pass_outcomes.values())


def _sha256_file(file_path: Path) -> str:
    """sha256 del fichero en streaming (trozos de 1 MiB, sin cargarlo entero).

    F5.3: es la mitad barata de la clave del núcleo memoizado — leer el
    fichero una vez por pasada cuesta órdenes menos que extraerlo y embeberlo.
    """
    digest = hashlib.sha256()
    with file_path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def _verify_content_hash(file_path: Path, expected: str) -> None:
    """I1 corrector: re-hashea lo leído y exige igualdad con el hash del walk.

    Si el fichero cambió entre el hash del walk y la lectura del núcleo, el
    payload extraído no corresponde a la clave memoizada: se falla el
    componente con `ExtractionError` (sin memoizar nada) en vez de envenenar
    el memo con el contenido equivocado. Sin hash esperado (`""`, fichero
    desaparecido en el walk) no hay nada que contrastar.
    """
    if expected and _sha256_file(file_path) != expected:
        raise ExtractionError(
            f"contenido cambió durante la lectura (hash ≠ esperado): {file_path.name}"
        )


def _sha256_file_or_empty(file_path: Path) -> str:
    """Como `_sha256_file`, pero un fichero desaparecido en el walk da `""`.

    El fallo TOCTOU walk→read lo aisla el componente `index_file` (su `stat`
    falla por fichero, como hoy), no el pase entero en el walk.
    """
    try:
        return _sha256_file(file_path)
    except OSError:
        return ""


@dataclass(frozen=True)
class _FileWork:
    """Trabajo por fichero para el componente fino: cita actual + hash de contenido."""

    relative_path: str
    """Ruta vault-relativa POSIX (la clave de componente y el re-sellado, D62/F5.3)."""

    content_hash: str
    """sha256 hex del contenido en el walk (F5.3); `""` si desapareció al hashear."""

    absolute_path: str = ""
    """Ruta absoluta para leer/stat (fuera de toda clave: no memoiza ni cita)."""

    size_bytes: int | None = None
    """Tamaño del walk (`SourceEntry.size_bytes`); feedback en `extraction_failed`."""


@dataclass(frozen=True)
class _ChunkPayload:
    """Chunk ya extraído y embebido, SIN ruta: la salida del núcleo memoizado (F5.3).

    Nada de `source_path` aquí — un hit tras renombrar re-sella la ruta actual
    en `_seal_chunk`; si el payload la trajera, la cita sería la vieja.
    """

    text: str
    heading: str | None
    char_start: int
    char_end: int
    doc_kind: str
    model: str
    vector: list[float]
    vector_dtype: str


class _EmbedPhaseError(RuntimeError):
    """Fallo del segmento embed del núcleo (D-FILE2 beta.19): fase propia.

    Envuelve SOLO las excepciones de embed/conversión de vectores de
    `_extract_and_embed`, preservando la causa en `__cause__`: un rate-limit
    del proveedor jamás se disfraza de error de extracción. Interno: jamás
    cruza al wire (su clasificación sale como `embed_failed` + token cerrado).

    `cause_token` (adenda D-ATTEMPTS): token cerrado ya resuelto —lo fija el
    breaker al cortar sin llamar al proveedor—; `_load_core` lo prefiere
    sobre `provider_cause_token(causa)` cuando existe.
    """

    def __init__(self, message: str, *, cause_token: str | None = None) -> None:
        """`cause_token` solo si la causa ya viene clasificada (breaker)."""
        super().__init__(message)
        self.cause_token = cause_token


_BREAKER_MAX_CONSECUTIVE_FAILURES: Final = 3
"""Fallos embed consecutivos que disparan el breaker de la pasada (D-ATTEMPTS N3)."""


class _EmbedBreaker:
    """Breaker W=3 por pasada (adenda D-ATTEMPTS): corta pendientes, no en vuelo.

    Estado en memoria, creado por `refresh_blocking` en cada pasada: contador
    de fallos embed consecutivos, latcheo `tripped` y última cause observada.
    `observe_success` resetea los consecutivos pero NUNCA deslatchea: un
    núcleo en vuelo que acierta tras el disparo queda indexado sin rearmar.
    Sin lock propio: el conteo ocurre en `_load_core` y el chequeo en el
    cuerpo del núcleo, ambos sobre el loop del environment (un solo hilo).
    """

    def __init__(self) -> None:
        self._consecutive_failures = 0
        self.tripped = False
        self._last_cause: str | None = None

    def observe_failure(self, cause: str | None) -> None:
        """Registra un `embed_failed`: incrementa, guarda la cause y dispara a los 3."""
        self._consecutive_failures += 1
        self._last_cause = cause
        if self._consecutive_failures >= _BREAKER_MAX_CONSECUTIVE_FAILURES:
            self.tripped = True

    def observe_success(self) -> None:
        """Registra un núcleo con éxito (incluido un hit de memo): resetea consecutivos."""
        self._consecutive_failures = 0

    def check(self) -> None:
        """Si está disparado, aborta el núcleo con la última cause como token prefijado."""
        if self.tripped:
            raise _EmbedPhaseError("embed breaker tripped", cause_token=self._last_cause)


_active_breaker: _EmbedBreaker | None = None
"""Breaker de la pasada en curso (holder de módulo, como `_pass_outcomes`).

Transporte por módulo y no por `ContextVar`: verificado por test de engine
en la adenda D-ATTEMPTS —las tareas de componente del core Rust no heredan
el contexto del hilo que llama a `refresh_blocking` (corrían con `None` y
los 8 documentos llegaron al embedder)—. El lock de refresh serializa las
pasadas, así que un solo holder activo es seguro; `refresh_blocking` lo fija
tras el gate y lo restaura en `finally`, pase lo que pase.
"""


def _pass_breaker() -> _EmbedBreaker | None:
    """Breaker de la pasada en curso; `None` fuera de un refresh (chequeo no-op)."""
    return _active_breaker


def _set_pass_breaker(breaker: _EmbedBreaker) -> _EmbedBreaker | None:
    """Fija el breaker de la pasada y devuelve el anterior (para restaurarlo)."""
    global _active_breaker
    previous = _active_breaker
    _active_breaker = breaker
    return previous


def _reset_pass_breaker(previous: _EmbedBreaker | None) -> None:
    """Restaura el breaker anterior (lo llama `refresh_blocking` en `finally`)."""
    global _active_breaker
    _active_breaker = previous


@coco.fn(memo=True, memo_key={"file_path": None})
async def _extract_and_embed(
    content_hash: str, file_path: Path, config: flow_config.Config
) -> _CoreResult:
    """Núcleo CARO memoizado por CONTENIDO (F5.3): extraer + trocear + embeber.

    La clave es `(content_hash, config)` — `file_path` queda EXCLUIDO vía
    `memo_key` (API pineada 1.0.25: `None` excluye el parámetro de la huella):
    mismos bytes con otro nombre = hit, sin re-parsear ni re-embeder. Devuelve
    payload SIN ruta; el sellado con la ruta vigente es de `_seal_chunk`.
    Embeddings en ventanas de 64 (un lote en vuelo por documento; entre
    ficheros sigue `max_inflight=4` en el `mount_each`).

    Adenda D-ATTEMPTS (N3): primera sentencia útil = chequeo del breaker de
    la pasada ANTES de extraer —un núcleo pendiente disparado aborta sin
    extracción con la última cause—. Los hits de memo no ejecutan este cuerpo
    ⇒ inmunes por construcción (resellan igual, sin chequeo).
    """
    breaker = _pass_breaker()
    if breaker is not None:
        breaker.check()
    try:
        display = file_path.relative_to(coco.use_context(ROOT_KEY)).as_posix()
    except ValueError:
        display = file_path.name
    progress.extraction_started(display)
    extraction_start = time.monotonic()
    # `extract_text` está decorado con @coco.fn (D58): `as_async` lo ejecuta en
    # un hilo sin bloquear el loop del environment (D60). Es el ÚNICO
    # decodificador: md/txt UTF-8 estricto; binarios vía markitdown (D50).
    text = await extract_text.as_async(file_path, extraction=config.extraction)
    progress.extraction_finished(display, int((time.monotonic() - extraction_start) * 1000))
    _verify_content_hash(file_path, content_hash)  # I1: TOCTOU hash↔lectura
    # La ruta sintética solo aporta el sufijo (`doc_kind`): la cita real la
    # pone el sellado; el chunker no necesita el nombre verdadero.
    chunks = chunk_document(text, f"contenido{file_path.suffix}", config=config)
    payloads: list[_ChunkPayload] = []
    digest = hashlib.sha256()
    # Segmento embed (D-FILE2 beta.19): todo fallo de aquí —embedder o vector—
    # sale como `_EmbedPhaseError` con su causa; la extracción queda intacta.
    try:
        embedder = coco.use_context(EMBEDDER)
        vectors = await embed_texts([chunk.text for chunk in chunks], embedder.embed)
        for chunk, vector in zip(chunks, vectors, strict=True):
            # Digest incremental del miss (D58): viaja memoizado y la capa fina lo
            # usa como clave — un payload distinto (lógica nueva) ⇒ digest nuevo.
            digest.update(chunk.text.encode("utf-8"))
            digest.update(str(chunk.char_start).encode())
            digest.update(str(chunk.char_end).encode())
            digest.update((chunk.heading or "").encode("utf-8"))
            digest.update(np.asarray(vector).tobytes())
            payloads.append(
                _ChunkPayload(
                    text=chunk.text,
                    heading=chunk.heading,
                    char_start=chunk.char_start,
                    char_end=chunk.char_end,
                    doc_kind=str(chunk.doc_kind),
                    model=chunk.model,
                    vector=[float(value) for value in vector.tolist()],
                    vector_dtype=str(vector.dtype),
                )
            )
    except Exception as exc:  # noqa: BLE001 — frontera de fase: se envuelve TODO el segmento
        raise _EmbedPhaseError("embed phase failed") from exc
    return _CoreResult(payloads=tuple(payloads), digest=digest.hexdigest())


@coco.fn
async def _seal_chunk(
    payload: _ChunkPayload,
    source_path: str,
    id_gen: IdGenerator,
    table: lancedb.TableTarget[ChunkRow],
) -> None:
    """Declara la fila LanceDB re-sellando la ruta ACTUAL (F5.3, F1/F2).

    El id sale de `IdGenerator.next_id(text)` —condición 3/3 de la purga F2,
    igual que antes del split— y el vector viene del núcleo (sin re-embeder).
    """
    table.declare_row(
        row=ChunkRow(
            id=await id_gen.next_id(payload.text),
            source_path=source_path,
            doc_kind=payload.doc_kind,
            heading=payload.heading,
            char_start=payload.char_start,
            char_end=payload.char_end,
            text=payload.text,
            embedding=np.asarray(payload.vector, dtype=np.dtype(payload.vector_dtype)),
            model=payload.model,
            indexed_at=datetime.now(UTC).isoformat(),
        )
    )


@dataclass(frozen=True)
class _CoreResult:
    """Salida del núcleo: payload sin ruta + digest que lo identifica (F5.3/D58).

    El digest se calcula UNA vez en el miss (sobre textos y vectores) y viaja
    en el valor memoizado: la clave de la capa fina lo incluye, así un cambio
    de lógica del parser —que invalida el núcleo y produce payload distinto—
    también invalida el sellado, sin hashear vectores en cada pasada.
    """

    payloads: tuple[_ChunkPayload, ...]
    """Chunks extraídos y embebidos, sin ruta (el sellado pone la actual)."""

    digest: str
    """sha256 de (textos, offsets, vectores) del payload en este miss."""

    core_ms: int = 0
    """Wall time del núcleo medido en `_load_core` (D-FILE2 beta.19): viaja al
    sellado para que `FileDetail.ms` sea núcleo + sellado. Lo fija la capa de
    orquestación con `dataclasses.replace`; el núcleo memoizado lo deja a 0."""


@dataclass(frozen=True)
class _CoreFailure:
    """Fallo del núcleo ya clasificado por fase (D-FILE2 beta.19).

    Viaja de `_load_core` al sellado en vez de la excepción cruda: el engine
    memoiza resultados, no excepciones, y el token de causa cerrado debe
    sobrevivir al componente sin depender de cómo envuelva el engine.
    """

    reason: str
    """Token estable: `embed_failed` | `extraction_failed`."""

    cause: str | None
    """Token cerrado `provider_cause_token` de la causa; `None` si no clasifica."""

    core_ms: int
    """Tiempo del núcleo hasta el fallo, ms monótonos (suma al sellado)."""

    limit_kind: str | None = None
    """Cupo PDF que ligó (`ExtractionError.limit_kind`); solo límite de extracción."""

    limit_chars: int | None = None
    """Valor efectivo del cupo que ligó; solo junto a `limit_kind`."""


@dataclass(frozen=True)
class _SealWork:
    """Entrada de la capa fina: fichero + payload del núcleo (o su fallo)."""

    file: _FileWork
    """Ruta actual + hash (la identidad del componente de sellado)."""

    payloads: tuple[_ChunkPayload, ...] | None
    """Chunks del núcleo por contenido; `None` si el núcleo falló para este hash."""

    failure_reason: str | None
    """Tipo de la excepción del núcleo (`ExtractionError`…); `None` en éxito."""

    payload_digest: str = ""
    """Digest del payload (del núcleo memoizado); vacío si el núcleo falló."""

    cause: str | None = None
    """Token cerrado de causa del proveedor (D-FILE2); solo si el núcleo falló."""

    core_ms: int = 0
    """Wall time del núcleo (D-FILE2): `FileDetail.ms` = core_ms + sellado."""

    limit_kind: str | None = None
    """Cupo PDF que ligó; viaja del `_CoreFailure` al `FileDetail` del sellado."""

    limit_chars: int | None = None
    """Valor efectivo del cupo que ligó; solo junto a `limit_kind`."""


def _seal_memo_key(work: _SealWork) -> tuple[str, str, str | None, str]:
    """Clave de la capa fina: ruta + hash + fallo + digest del payload.

    El digest (ya calculado en el miss del núcleo) es lo que propaga la
    invalidación D58: misma ruta y mismo contenido con lógica nueva ⇒
    payload nuevo ⇒ digest nuevo ⇒ la capa fina re-sella, sin hashear
    vectores en cada pasada.
    """
    return (
        work.file.relative_path,
        work.file.content_hash,
        work.failure_reason,
        work.payload_digest,
    )


@coco.fn(memo=True, memo_key={"work": _seal_memo_key})
async def index_file(
    work: _SealWork,
    table: lancedb.TableTarget[ChunkRow],
    config: flow_config.Config,
) -> None:
    """Capa fina por fichero (F5.3): re-sella las filas del núcleo con la ruta ACTUAL.

    Memoizada por `(ruta, hash, config)`: sin cambios ni entra; renombrada con
    los mismos bytes entra como componente nuevo y declara las filas del
    payload YA calculado (el núcleo hitó por contenido: sin re-parsear ni
    re-embeder) bajo la ruta nueva. Si el núcleo falló para este contenido,
    registra el outcome `error` con su tipo y falla ESTE componente (aislado,
    contado en `skipped`, sin fila vacía — la semántica de stats no cambia).
    """
    file_path = (
        Path(work.file.absolute_path)
        if work.file.absolute_path
        else coco.use_context(ROOT_KEY) / work.file.relative_path
    )
    # Re-chequeo TOCTOU classify→read (como hasta hoy): crecer tras el walk
    # falla ESTE componente en vez de indexar por encima del cap efectivo.
    # Sin config (tests históricos con `config=None`) manda la constante del motor.
    _byte_limit = (
        config.extraction.max_file_bytes if config is not None else source.DEFAULT_MAX_FILE_BYTES
    )
    if (size := os.stat(file_path).st_size) > _byte_limit:
        raise ValueError(
            f"{file_path}: creció a {size} bytes tras el classify "
            f"(> {_byte_limit}); cambió durante el pase"
        )
    _record_pass_start(work.file.relative_path)
    started = time.monotonic()
    if work.failure_reason is not None or work.payloads is None:
        reason = work.failure_reason or "ExtractionError"
        # Feedback de límites: solo `extraction_failed` lleva size/limit_*;
        # `limit_bytes` queda `None` (no es un descarte por tamaño).
        _is_limit = reason == "extraction_failed" and work.limit_kind is not None
        _record_pass_outcome(
            FileDetail(
                path=work.file.relative_path,
                status="error",
                ms=work.core_ms + int((time.monotonic() - started) * 1000),
                reason=reason,
                cause=work.cause,
                size_bytes=work.file.size_bytes if _is_limit else None,
                limit_kind=work.limit_kind if _is_limit else None,
                limit_chars=work.limit_chars if _is_limit else None,
            )
        )
        raise RuntimeError(reason)
    id_gen = IdGenerator()
    await coco.map(
        _seal_chunk,
        work.payloads,
        normalize_source_path(work.file.relative_path),
        id_gen,
        table,
    )
    # F4.2: outcome de éxito (el merge decide si el fichero es relevante).
    _record_pass_outcome(
        FileDetail(
            path=work.file.relative_path,
            status="indexed",
            ms=work.core_ms + int((time.monotonic() - started) * 1000),
        )
    )


async def _seal_consuming_cores[WorkT, ResultT](
    works: Sequence[WorkT],
    load_one: Callable[[WorkT], Awaitable[tuple[str, ResultT]]],
    seal_batch: Callable[[str, ResultT], Awaitable[None]],
    *,
    max_inflight: int = 4,
) -> None:
    """Consume núcleos en orden de FINALIZACIÓN, sellando cada lote al llegar (I4).

    La concurrencia de cargas queda acotada por `max_inflight` y cada resultado
    se suelta tras su sellado: ningún payload espera a que terminen los demás
    para empezar a declarar filas. Límite restante honesto: el payload sellado
    lo retienen los args del componente hasta que el engine lo ejecuta — la
    estructura de `mount_each` impone materializar los componentes, así que la
    cota real de RAM es `max_inflight` núcleos + componentes en vuelo del engine.
    """
    semaphore = asyncio.Semaphore(max_inflight)

    async def _bounded(work: WorkT) -> tuple[str, ResultT]:
        async with semaphore:
            return await load_one(work)

    tasks = [asyncio.ensure_future(_bounded(work)) for work in works]
    try:
        for completed in asyncio.as_completed(tasks):
            key, result = await completed
            await seal_batch(key, result)
    finally:
        for task in tasks:
            if not task.done():
                task.cancel()
