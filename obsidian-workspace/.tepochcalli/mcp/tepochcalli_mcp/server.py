"""Servidor MCP `tepochcalli-rag`: `MCPServer`, composition root y registro de las 7 tools (T1-T11).

Spike de anclaje fail-fast (tasks/plan.md §3) contra `mcp==2.3.0`, verificado
en la fuente INSTALADA (`venv/lib/python3.12/site-packages/mcp/`), no de
memoria:

* `FastMCP` → `MCPServer`: `mcp.server.fastmcp` ya no tiene API; existe solo
  como shim que lanza `ModuleNotFoundError` con mensaje de migración
  (`mcp/server/fastmcp.py`). La forma real es
  `from mcp.server.mcpserver import MCPServer`.
* El transporte se configura en `run()`: `MCPServer(...)` no acepta puerto ni
  transporte en el constructor; `server.run()` corre **stdio** por omisión
  (`def run(self, transport: Literal["stdio", "sse", "streamable-http"] = "stdio", ...)`).
* `ToolError` NO sirve para nuestro contrato: mete texto libre en `content`
  y ahora vive en `mcp.server.mcpserver.exceptions` (ya no en `mcp.types`).
  El contrato congelado exige `content[0].text` = JSON canónico
  `{error:{code,message,…}}` (spec-mcp-server §Manejo de errores), nunca
  texto libre ⇒ los handlers NO lanzan `ToolError`: construyen
  `CallToolResult` explícito (`mcp.types.CallToolResult`; en el wire el
  campo es `isError`). El SDK lo confirma en su fuente:
  `func_metadata.convert_result` devuelve intacto cualquier `CallToolResult`
  devuelto por el handler —también un handler `async`—, y anotar el handler
  `-> CallToolResult` anula el `outputSchema` estructurado (salida
  unstructured) — lo que nuestro JSON canónico necesita.
* **stdout es exclusivo del JSON-RPC.** El SDK v2 ya se protege: el
  transporte stdio RECLAMA fd 1 durante el servicio y desvía cualquier
  salida espuria (prints de bibliotecas) hacia stderr
  (`mcp/server/stdio.py`, issue #1933); aun así, la regla de la casa se
  mantiene: todo log propio va a stderr vía `logging`, jamás `print`.
* Los tipos `CallToolResult`/`TextContent` se importan de `mcp.types`
  (reexporta la distribución hermana `mcp_types==2.3.0`).

**Composition root (patrón T1, cerrado en T2/T3):** este es el ÚNICO módulo
del paquete que conoce el SDK y la config del vault; el motor (`lancedb`,
`cocoindex`) lo tocan solo él y `backend.py` — desde W2 el lector del vault
(`_VaultSearchBackend`) vive en `tepochcalli_mcp.backend`, el SEGUNDO adaptador
de la capa MCP (infraestructura, como `adapters/` en Phase 1; el test de
arquitectura lo pinza con su caso propio). El wiring de `search` (T2/G1):
`_vault_root` → `load_config` → `backend._VaultSearchBackend` (lector
`LanceDBChunkReader` + embedder de
`embedder.py`, perezosos para que `tools/list` y el arranque stdio no carguen
torch ni el modelo) → inyectado al handler `tools/search.py` como FACTORY
(`backend_factory`), para que el arranque quede BAJO `@errors.internal_guard`
— si el backend se construye aquí, antes de llamar, un fallo escapa al SDK con
texto libre (G1). El wiring de `index_refresh` (T3): tres seams perezosos —
`_refresh_once` (`refresh_blocking()` + `dataclasses.asdict`, la única zona
que serializa el `RefreshReport`), `_embedder_available` (costura `E_NO_EMBEDDER`
de `embedder.is_available`) y `_index_exists` — que el handler invoca bajo la
MISMA guarda (`rag_status`, T4, consume `_meta_seam`/`_vault_config`/
`_config_valid` de este mismo módulo). El wiring de `add_source` (T5): tres
seams — `_vault_root`, `_convert_seam` (markitdown en worker TERMINABLE vía
`tepochcalli_mcp.convert_worker`, F2.3; el hijo importa la librería
perezosamente para no pagar su coste en `tools/list`) y `_refresh_once`
(el MISMO de T3). **Desviación del plan §5
respecta a `convert.py`:** el diagrama dibuja `TOOLS → CONV`, pero la puerta
de arquitectura (y la regla textual del mismo §5) impiden que `tools.*`
importe `markitdown`; la costura se inyecta AQUÍ desde el composition root —
el detalle y su rationale viven en el docstring de `tools/add_source.py`.
"""

from __future__ import annotations

import asyncio
import contextlib
import json
import logging
import os
import subprocess
import sys
import tempfile
import threading
import tomllib
from collections.abc import Awaitable
from dataclasses import asdict
from pathlib import Path
from typing import Final

from mcp.server.mcpserver import MCPServer
from mcp.types import CallToolResult
from tepochcalli_flow.config import (
    CONFIG_RELPATH,
    INDEXER_DIR_ENV,
    MODEL_DIR_ENV,
    VAULT_ROOT_ENV,
    Config,
    load_config,
    provider_cause_token,
)
from tepochcalli_flow.layout import DB_RELPATH

import tepochcalli_mcp.tools
from tepochcalli_mcp import (
    __version__,
    budget,
    convert_worker,
    diagnostics,
    embedder,
    formats,
    paths,
    summary,
)
from tepochcalli_mcp.backend import _VaultSearchBackend, invalidate_models_cache
from tepochcalli_mcp.tools import add_source as add_source_handler
from tepochcalli_mcp.tools import convert_base64 as convert_base64_handler
from tepochcalli_mcp.tools import convert_document as convert_document_handler
from tepochcalli_mcp.tools import index_refresh as index_refresh_handler
from tepochcalli_mcp.tools import list_formats as list_formats_handler
from tepochcalli_mcp.tools import rag_status as rag_status_handler
from tepochcalli_mcp.tools import search as search_handler
from tepochcalli_mcp.tools._convert_tail import conversion_in_progress

logger = logging.getLogger("tepochcalli_mcp")

server = MCPServer(name="tepochcalli-rag", version=__version__)

CONTRACT_ROOT_ENV: Final = "TEPOCHCALLI_ROOT"
"""Nombre de la raíz del vault en el contrato MCP (`opencode.json` → `environment`).

Spec-mcp-server §Carga de configuración. El flow NO lo conoce: su nombre es
`TEPOCHCALLI_VAULT_ROOT` (Phase 1) y la traducción ocurre en `_vault_root`,
el composition root — un solo nombre para el vault en todo el sistema.
"""


_state_lock = threading.RLock()
"""Candado ÚNICO del estado de proceso (`_config_cache` + `_backend_instance`).

`_backend()` llama a `_config_snapshot()` en su cuerpo (anidado), así que es
`RLock` y compartido: sin inversión de orden posible. El dispatcher MCP corre
cada request en su tarea y `search` entra vía `asyncio.to_thread`: sin este
candado, dos primeras búsquedas en paralelo construían dos backends (y dos
ops/modelos) en carrera — el `E_MODEL_INVALID` transitorio de beta.14.
"""

_backend_instance: _VaultSearchBackend | None = None

_config_cache: tuple[tuple[object, ...], Config, bool] | None = None
"""Config memoizada + validez del toml por `(vault, INDEXER_DIR, MODEL_DIR, mtime, size)`.

`rag_status` invoca cuatro seams que ANTES parseaban el TOML por separado
(spec §rag_status); la memoización lo deja en UNA lectura en frío y cero
mientras el fichero y las DOS env que `load_config` consulta (`INDEXER_DIR`,
`MODEL_DIR`) no cambien — incluirlas en la clave conserva la semántica
«cambiar el entorno no exige reiniciar el server» de `_indexer_roots_seam` y
`_embedder_available`.
"""


def _vault_root() -> Path:
    """Raíz del vault con la MISMA regla que el flow (`resolve_vault_root`).

    **Traducción T9 (aquí, en el composition root):** el contrato MCP nombra
    la raíz `TEPOCHCALLI_ROOT` (spec-mcp-server §Carga de configuración; la
    inyecta `obsidian-workspace/opencode.json`) y el flow resuelve con
    `TEPOCHCALLI_VAULT_ROOT` — un solo nombre para el vault, traducido en el
    ÚNICO módulo que conoce ambos lados (ADR-005). La env queda traducida en
    el proceso, de modo que `refresh_blocking()` (que llama
    `resolve_vault_root()` directo) ve el mismo vault sin conocer el nombre
    del contrato. `setdefault`: si el nombre del flow ya está (tests,
    `verify.py`), no se pisa.

    Revisión Phase 2 (eje 7, 2026-10-27): el retorno va `.resolve()` — la env
    (p. ej. `TEPOCHCALLI_ROOT: "."` de `opencode.json`) es RELATIVA al cwd del
    harness, y el cwd del proceso stdio NO tiene por qué ser el vault;
    resuelto, todo path/walk/written_to depende solo del filesystem, no del
    directorio de lanzamiento.

    Import perezoso de `tepochcalli_flow.app` — arrastra `cocoindex` y no
    debe frenar el arranque stdio ni `tools/list`.
    """
    from tepochcalli_flow.app import VAULT_ROOT_ENV, resolve_vault_root

    if (contract_root := os.environ.get(CONTRACT_ROOT_ENV)) is not None:
        os.environ.setdefault(VAULT_ROOT_ENV, contract_root)
    return resolve_vault_root().resolve()


def _config_stamp(vault_root: Path) -> tuple[object, ...]:
    """Clave de caché de la config: vault, env que la modulan y sello del toml."""
    stamp: tuple[object, ...] = (
        str(vault_root),
        os.environ.get(INDEXER_DIR_ENV, ""),
        os.environ.get(MODEL_DIR_ENV, ""),
    )
    try:
        stat = (vault_root / CONFIG_RELPATH).stat()
    except OSError:
        return (*stamp, -1, -1)  # ausente/ilegible: los defaults son estables
    return (*stamp, stat.st_mtime_ns, stat.st_size)


def _toml_parses(vault_root: Path) -> bool:
    """`tepochcalli.toml` existe y parsea como TOML (ausente ⇒ `True`, opcional)."""
    try:
        tomllib.loads((vault_root / CONFIG_RELPATH).read_text(encoding="utf-8"))
    except FileNotFoundError:
        return True
    except (tomllib.TOMLDecodeError, UnicodeDecodeError, OSError):
        return False
    return True


def _config_snapshot(vault_root: Path) -> tuple[Config, bool]:
    """`(Config, toml_parsea)` memoizado — `ModelDirError` (B′) NO se cachea (sube)."""
    global _config_cache
    stamp = _config_stamp(vault_root)
    cached = _config_cache  # fast path: lectura atómica bajo el GIL, sin candado
    if cached is not None and cached[0] == stamp:
        return cached[1], cached[2]
    with _state_lock:
        cached = _config_cache  # re-chequeo: otro hilo pudo poblarla ya
        if cached is not None and cached[0] == stamp:
            return cached[1], cached[2]
        config = load_config(vault_root)  # puede lanzar ModelDirError: no se cachea
        valid = _toml_parses(vault_root)
        _config_cache = (stamp, config, valid)
        return config, valid


def _backend() -> _VaultSearchBackend:
    """Backend del vault — cache CON invalidación por cambio de config (riesgo R2, CP-B).

    **Decisión R2 (documentada aquí, en `tests/unit/test_mcp_server_backend.py`
    y en el reporte T6):** la config se relee por CADA invocación —memoizada por
    `_config_snapshot`, así que una lectura barata, no `load_config` entero— y si
    la config CAMBIÓ — swap de modelo en la misma sesión (ADR-008: `tepochcalli
    config embedder` + reindex sin reiniciar el server)— el backend se
    RECONSTRUYE con la config NUEVA. Así `search` y `rag_status` nombran
    siempre la MISMA config viva en una sesión, y el lector con el modelo del
    swap se construye en la primera búsqueda posterior. `Config.__eq__`
    compara las secciones parseadas, no `models_dir` (firma del dataclass): un
    cambio de raíz de vault no dispara rebuild. Como T2, la factory se invoca
    DENTRO del handler bajo `@errors.internal_guard` (G1).
    """
    global _backend_instance
    vault_root = _vault_root()
    config = _config_snapshot(vault_root)[0]
    instance = _backend_instance  # fast path sin candado (lectura atómica)
    if instance is not None and instance.config == config:
        return instance
    with _state_lock:
        # Re-chequeo bajo el candado: otro hilo pudo construir ya con esta
        # config; `_config_snapshot` está fuera para no anidar sobre la marcha
        # (el `RLock` compartido lo haría seguro igualmente).
        if _backend_instance is None or _backend_instance.config != config:
            _backend_instance = _VaultSearchBackend(vault_root, config)
        return _backend_instance


_last_refresh_roots_state: tuple[str, ...] = ()
"""Raíces de la última indexación EFECTIVA de la sesión (T8/D42) — estado en memoria.

`rag_status.index.last_refresh_roots` lo publica y NO se persiste: las raíces
viven solo en la invocación (ADR-010 §4.1), y el arranque del proceso las
deja vacías. Lo escribe `_refresh_once` al cerrar un refresh no bloqueado.
"""


_FRESH_REFRESH_TIMEOUT_SECONDS: Final = 900
"""Bound del subproceso fresco de rebuild — paridad con el wizard (`REFRESH_TIMEOUT`)."""


def _is_device_unsupported(exc: BaseException) -> bool:
    """Cadena de causas con un `DeviceUnsupportedError` del flow (por nombre).

    Por NOMBRE de clase (nunca `isinstance`): el lifespan puede envolver el
    fallo y el gate corre como `__main__` (clase distinta, mismo nombre).
    """
    seen: set[int] = set()
    current: BaseException | None = exc
    while current is not None and id(current) not in seen:
        seen.add(id(current))
        if type(current).__name__ == "DeviceUnsupportedError":
            return True
        current = current.__cause__ or current.__context__
    return False


def _guard_device(config: Config) -> None:
    """Device `cuda*` sin build CUDA ⇒ `EmbedderModelError` tipado, sin escrituras.

    Corre en el seam ANTES de tocar el índice: el lifespan de un proceso MCP
    caliente no se re-provee tras un swap de device, así que fiarlo solo a
    `_build_embedder` dejaría el caso en silencio en este proceso. El
    precheck es el mismo del gate (`flow/__main__._precheck_cuda_device`).
    """
    if config.embedding.provider != "local" or not config.embedding.device.startswith("cuda"):
        return
    from tepochcalli_flow.__main__ import DeviceUnsupportedError, _precheck_cuda_device

    try:
        _precheck_cuda_device(config.embedding.device)
    except DeviceUnsupportedError as exc:
        raise embedder.EmbedderModelError(str(exc)) from None


def _index_mismatch() -> tuple[set[str], str] | None:
    """`(modelos_del_índice, esperado)` si hay filas de OTRO modelo; si no `None`.

    Mismo patrón que `search` (`index_models != {expected_model}`), vía el
    backend cacheado por generación: una lectura de estado por refresh, no
    por búsqueda. Sin modelo configurado (`none`/vacío) no hay cruce que
    juzgar — el corte `E_NO_EMBEDDER` del handler ya respondió antes.
    """
    config = _config_snapshot(_vault_root())[0]
    if config.embedding.provider == "none":
        return None
    backend = _backend()
    if not backend.expected_model:
        return None
    models = asyncio.run(backend.index_models())
    if models and models != {backend.expected_model}:
        return models, backend.expected_model
    return None


def _run_fresh_refresh_subprocess(vault_root: Path) -> dict[str, object]:
    """Rebuild en SUBPROCESO FRESCO: `sys.executable -m tepochcalli_flow refresh`.

    El mismo mecanismo que el wizard (`flow_contract::spawn_refresh`): un
    proceso nuevo re-provee el lifespan del flow con la config vigente
    (modelo/device nuevos), cosa que un proceso MCP caliente no hace.
    stdout = UNA línea JSON de contadores (+ `locked` aditivo); cualquier
    fallo (spawn, rc≠0, JSON ilegible) es `RuntimeError` SIN texto del hijo
    — su stderr puede ecoar detalle del proveedor; el caller lo traduce.
    """
    env = {**os.environ, VAULT_ROOT_ENV: str(vault_root)}
    try:
        proc = subprocess.run(
            [sys.executable, "-m", "tepochcalli_flow", "refresh"],
            cwd=str(vault_root),
            env=env,
            capture_output=True,
            text=True,
            timeout=_FRESH_REFRESH_TIMEOUT_SECONDS,
            check=False,
        )
    except (OSError, subprocess.TimeoutExpired) as exc:
        raise RuntimeError(f"fresh refresh spawn failed: {type(exc).__name__}") from None
    if proc.returncode != 0:
        logger.error("fresh refresh subprocess failed rc=%s", proc.returncode)
        raise RuntimeError(f"fresh refresh subprocess exited {proc.returncode}")
    try:
        payload = json.loads(proc.stdout.strip().splitlines()[-1])
        counters = {
            key: int(payload[key]) for key in ("scanned", "indexed", "skipped", "elapsed_ms")
        }
        locked = payload.get("locked", False)
        if not isinstance(locked, bool):
            raise ValueError("locked no es bool")
    except Exception as exc:  # noqa: BLE001 — stdout ilegible = rebuild no probado
        raise RuntimeError(f"fresh refresh output unparseable: {type(exc).__name__}") from None
    return {**counters, "locked": locked}


def _update_sidecar_after_rebuild(vault_root: Path, config: Config) -> None:
    """Sidecar `db/index-meta.json` al modelo reconstruido (solo si existe).

    El wizard lee el sidecar para detectar drift (`maintenance::run_reindex`):
    tras un rebuild MCP exitoso quedaría nombrando el modelo viejo. Se
    reescribe atómico (tmp + `os.replace`, `600`) con `dims: null` — los
    contadores del refresh no llevan dims y mentir con las viejas sería
    peor; el wizard las mide con su gate si las necesita. Si el sidecar no
    existe (vault degraded sin embedder nunca escrito por el wizard) NO se
    inventa: `resume` del wizard usa su existencia como marca I5. Un fallo
    de escritura se loguea y se traga: el índice ya es la verdad para MCP.
    """
    sidecar = vault_root / DB_RELPATH.parent / "index-meta.json"
    if not sidecar.is_file():
        return
    body = (
        json.dumps(
            {
                "model": config.embedding.model or None,
                "dims": None,
                "revision": config.embedding.revision or None,
            },
            ensure_ascii=False,
            separators=(",", ":"),
        )
        + "\n"
    )
    tmp = sidecar.parent / (sidecar.name + ".tmp")
    try:
        tmp.write_text(body, encoding="utf-8")
        with contextlib.suppress(OSError):
            tmp.chmod(0o600)
        os.replace(tmp, sidecar)
    except OSError:
        logger.warning("no se pudo actualizar el sidecar del índice tras el rebuild")
        with contextlib.suppress(OSError):
            tmp.unlink(missing_ok=True)


def _refresh_once(
    directories: tuple[str, ...] | None = None, *, latency_gate: bool = True
) -> dict[str, object]:
    """Seam T3 + raíces T8 + traducción T6: ciclo Δ + `asdict` — único punto que serializa.

    `refresh_blocking(directories)` es síncrono y bloqueante: el handler lo
    corre con `asyncio.to_thread`; el candado vive DENTRO (un refresh
    bloqueado devuelve tres ceros con `locked: true` sin ejecutar update).
    `asdict` copia los campos EN SU ORDEN — el handler devuelve ese dict tal
    cual, sin recalcular.

    **Raíces (T8):** `None` ⇒ `Config.indexer_roots` (`INDEXER_DIR`, por omisión
    `00-resources/`, D42); una tupla indexa esas raíces y el reporte las
    declara. Solo un refresh que EFECTIVAMENTE indexó anota
    `_last_refresh_roots_state` — un candado retenido no es una indexación.

    **Traducción T6 (aquí, en el composition root — dirección correcta flow→mcp):**
    `EmbeddingApiKeyMissingError` del flow (litellm sin `env_name_api_key`) ⇒
    `embedder.EmbedderAuthError` de dominio, que `index_refresh`/`add_source`
    responden como `E_API_AUTH`. `from None` corta la cadena: el log del guard
    nunca hereda texto del flow. Los rechazos de API que ocurren DENTRO del
    update (401 real, rate limit) escapan como excepciones de litellm ⇒
    `INTERNAL` con la política de redacción del flow — documentado en el
    reporte T6 como límite del camino de escritura.

    **Invalidación (eje perf):** tras un refresh exitoso se bumpea la generación
    del índice (`invalidate_models_cache`) — es el ÚNICO escritor, así que la
    siguiente `search`/`rag_status` re-lee los modelos en vez de servir la caché.

    **Rebuild ante mismatch (beta.23):** si las filas son de OTRO modelo que
    el configurado, el Δ en este proceso escribiría con el embedder del
    lifespan caliente (viejo) — se reconstruye en subproceso fresco
    (`_run_fresh_refresh_subprocess`) y se sintetiza el reporte de 6 claves
    (`files[]` omitido es válido). Sin mismatch: el Δ normal, sin subproceso.
    El device `cuda*` sin build CUDA se juzga ANTES de tocar el índice.
    """
    global _last_refresh_roots_state
    from tepochcalli_flow.app import (
        EmbeddingApiKeyMissingError,
        ProviderLatencyGateError,
        refresh_blocking,
    )

    vault_root = _vault_root()
    config = _config_snapshot(vault_root)[0]
    _guard_device(config)
    mismatch = _index_mismatch()
    if mismatch is not None:
        index_models, expected_model = mismatch
        try:
            fresh = _run_fresh_refresh_subprocess(vault_root)
        except Exception:
            raise embedder.EmbedderMismatchError(index_models, expected_model) from None
        # El CLI fresco indexa las raíces CONFIGURADAS (sin argumento): el
        # reporte las declara tal cual, aunque `directories` pidiera otras.
        fresh_roots = tuple(str(root) for root in config.indexer_roots)
        fresh_report: dict[str, object] = {
            "scanned": fresh["scanned"],
            "indexed": fresh["indexed"],
            "skipped": fresh["skipped"],
            "elapsed_ms": fresh["elapsed_ms"],
            "locked": bool(fresh.get("locked", False)),
            "roots": list(fresh_roots),
        }
        invalidate_models_cache()
        if not fresh_report["locked"]:
            _update_sidecar_after_rebuild(vault_root, config)
            _last_refresh_roots_state = fresh_roots
        return fresh_report

    try:
        report = asdict(refresh_blocking(directories, latency_gate=latency_gate))
    except ProviderLatencyGateError as exc:
        # beta.19/beta.20: gate abortado (lentitud o 429). `getattr`: fakes
        # antiguos sin los campos aditivos siguen traduciendo.
        raise embedder.EmbedderLatencyError(
            exc.latency_ms,
            exc.threshold_ms,
            getattr(exc, "attempts_ms", ()),
            cause=getattr(exc, "cause", "latency_gate"),
        ) from None
    except EmbeddingApiKeyMissingError as exc:
        raise embedder.EmbedderAuthError(exc.env_name_api_key) from None
    except Exception as exc:
        if _is_device_unsupported(exc):
            # beta.23: el lifespan lo elevó envuelto — tipado, jamás INTERNAL
            # desnudo ni el `AssertionError` crudo del log de campo.
            raise embedder.EmbedderModelError(
                "device CUDA no disponible en este build de torch; "
                "ejecuta `uvx tepochcalli config embedder`"
            ) from None
        # Fallo del probe/índice YA clasificado por el proveedor (401/404/red):
        # manda su causa vigente (F1.5), jamás latencia ni INTERNAL desnudo.
        # Sin token de causa ⇒ propaga tal cual (el guard responde INTERNAL).
        cause = provider_cause_token(exc)
        if cause is None:
            raise
        cfg = _config_snapshot(_vault_root())[0]
        if cause == "auth":
            raise embedder.EmbedderAuthError(cfg.embedding.env_name_api_key, cause=cause) from None
        # Low beta.18: NO se transporta `str(exc)` — un scrub por replace de la
        # clave exacta no cubre ecos escapados del proveedor, y el mensaje
        # scrubeado llegaría al log local vía `internal_guard` (ruta
        # `add_source`). Texto fijo vacío; solo viaja el token `cause`.
        if cause in ("not_found", "bad_request"):
            raise embedder.EmbedderModelError("", cause=cause) from None
        raise embedder.EmbedderApiError("", cause=cause) from None
    # F4.2 (beta.17) + D-FILE2 (beta.19): `files` es ADITIVO y opcional — sin
    # detalle relevante la clave se omite (forma histórica exacta); `reason`
    # solo viaja si aplica y `cause` SOLO en entradas `error` (presente con
    # `null` si no clasifica; ausente en no-error). Los campos de límites
    # (`size_bytes`/`limit_bytes`/`limit_kind`/`limit_chars`) solo viajan
    # cuando aplican (valor no `None`): sin ruido en indexados/sin cambios.
    _limit_keys = ("size_bytes", "limit_bytes", "limit_kind", "limit_chars")
    raw_files = report.get("files")
    if isinstance(raw_files, (list, tuple)) and raw_files:
        report["files"] = [
            {
                key: value
                for key, value in entry.items()
                if not (key == "reason" and value is None)
                and not (key == "cause" and entry.get("status") != "error")
                and not (key in _limit_keys and value is None)
            }
            if isinstance(entry, dict)
            else entry
            for entry in raw_files
        ]
    elif not raw_files:
        report.pop("files", None)
    invalidate_models_cache()  # el índice pudo cambiar: la próxima lectura no reusa
    if not report["locked"]:
        _last_refresh_roots_state = tuple(str(root) for root in report["roots"])
    return report


def _refresh_configured() -> dict[str, object]:
    """Seam de refresh de `add_source`: EXACTAMENTE las raíces configuradas.

    Ya no se une `00-resources/`: si no está declarada en `INDEXER_DIR`,
    `add_source` se rechaza en el borde ANTES de escribir, así que el conjunto
    configurado es el que el target del flow debe reconciliar.
    """
    # D-GATE beta.18: la ruta interna de `add_source` NO lleva gate — su
    # fichero recién escrito se indexa siempre (la tool `index_refresh` sí).
    return _refresh_once(_config_snapshot(_vault_root())[0].indexer_roots, latency_gate=False)


async def _convert_seam(uri: str) -> str:
    """Seam T5/F2.3: fetch+convert en worker TERMINABLE — markdown con frontmatter.

    El composition root es el ÚNICO punto que puede conocer el conversor
    (`convert_worker` → `convert.py` → `markitdown`, raíz prohibida en
    `tools.*`): el handler recibe ESTA costura, no el módulo — desviación
    `TOOLS → CONV` documentada en `tools/add_source.py`. El hijo importa
    markitdown perezosamente, así que `tools/list` no paga ese coste.
    `VaultPathError` del hijo (redirect SSRF) se restaura como tal.
    """
    try:
        return await convert_worker.run_conversion(
            {"mode": "source", "uri": uri, "vault_root": str(_vault_root())}
        )
    except convert_worker.ConvertWorkerError as exc:
        if exc.kind == "VaultPathError":
            raise paths.VaultPathError(exc.message) from None
        raise


async def _convert_local_seam(path: Path, *, source_uri: str, extension_hint: str | None) -> str:
    """Seam T9/F2.3: worker sobre un documento del vault, sin frontmatter.

    W-06: la costura transporta el `format` del handler como `extension_hint`
    (pista de conversión del dueño); `None` sin pista (comportamiento previo).
    """
    try:
        return await convert_worker.run_conversion(
            {
                "mode": "local",
                "path": str(path),
                "source_uri": source_uri,
                "extension_hint": extension_hint or "",
                "vault_root": str(_vault_root()),
            }
        )
    except convert_worker.ConvertWorkerError as exc:
        if exc.kind == "UnsupportedFormatError":
            raise formats.UnsupportedFormatError(exc.message) from None
        raise


async def _convert_bytes_seam(
    data: bytes, *, filename: str | None, extension: str, source_uri: str
) -> str:
    """Seam T10/F2.3: worker sobre bytes en contexto (fichero temporal de entrada)."""
    fd, name = tempfile.mkstemp(prefix="tepochcalli-convert-bytes-", suffix=".bin")
    try:
        with os.fdopen(fd, "wb") as handle:
            handle.write(data)
        try:
            return await convert_worker.run_conversion(
                {
                    "mode": "bytes",
                    "input": name,
                    "filename": filename or "",
                    "extension": extension,
                    "source_uri": source_uri,
                    "vault_root": str(_vault_root()),
                }
            )
        except convert_worker.ConvertWorkerError as exc:
            if exc.kind == "UnsupportedFormatError":
                raise formats.UnsupportedFormatError(exc.message) from None
            raise
    finally:
        Path(name).unlink(missing_ok=True)


def _embedder_available() -> bool:
    """Seam T3: costura `E_NO_EMBEDDER` vía `embedder.is_available` (torch perezoso; D15)."""
    from tepochcalli_mcp.embedder import is_available

    return is_available(_config_snapshot(_vault_root())[0])


def _last_refresh_roots_seam() -> tuple[str, ...]:
    """Seam T8: raíces de la última indexación de la sesión (en memoria, no persistidas)."""
    return _last_refresh_roots_state


def _indexer_roots_seam() -> tuple[str, ...]:
    """Seam de raíces del índice: `Config.indexer_roots` (`INDEXER_DIR` de `opencode.json`).

    Las consume `index_refresh` (el conjunto a indexar) y `add_source` (las
    únicas raíces admitidas: la escritura va a `00-resources/`, que debe estar
    declarada). Se lee del entorno en CADA llamada (mismo criterio que
    `_embedder_available`): cambiar `INDEXER_DIR` no exige reiniciar el server.
    `load_config` solo lanza `ModelDirError` (`MODEL_DIR` que escapa, B′) — que
    la guarda traduce a `VALIDATION_ERROR` —; la validación de cada raíz sigue
    en el borde del handler. La memoización incluye `INDEXER_DIR` en la clave,
    así que un cambio de entorno se sigue viendo sin reiniciar.
    """
    return _config_snapshot(_vault_root())[0].indexer_roots


def _available_roots_seam() -> tuple[str, ...]:
    """Seam T8/D67: directorios indexables de primer nivel del vault (fuera los de punto)."""
    return paths.vault_dirs(_vault_root())


def _index_exists() -> bool:
    """Seam T3: ¿existe la DB tras el refresh? Solo el path, sin conexión."""
    return (_vault_root() / DB_RELPATH).exists()


def _vault_config() -> Config:
    """Seam T4: `load_config` del vault — invoked DENTRO del handler bajo la guarda (G1).

    `load_config` no falla por TOML (archivo ausente o malformado = defaults
    canónicos); la única excepción es `ModelDirError` (`MODEL_DIR` que escapa,
    B′), que la guarda traduce a `VALIDATION_ERROR`. Memoizada por
    `_config_snapshot` (una lectura de TOML por `rag_status`, no cuatro).
    """
    return _config_snapshot(_vault_root())[0]


def _meta_seam() -> Awaitable[rag_status_handler.IndexMeta]:
    """Seam T4: `IndexMeta` derivado — construye el backend perezoso BAJO la guarda."""
    return _backend().index_meta()


def _config_valid() -> bool:
    """Seam T4: validez del toml — SEMÁNTICA DECIDIDA y declarada en la tool (T4).

    `false` SOLO si `tepochcalli.toml` existe y no se pudo leer/parsear
    (malformado TOML o ilegible); AUSENTE ⇒ `true` — el fichero es opcional y
    los defaults canónicos son una config válida. «Existe» por sí solo no
    significa nada: el campo mide PARSEO, no existencia (`load_config` degrada
    el parseo a defaults y no expone la señal; el único error que lanza es
    `ModelDirError`, ya cubierto por la guarda). La señal sale de `_toml_parses`
    sin tocar el loader vedado de `flow/config.py`, memoizada junto a la config
    (`_config_snapshot`).

    `rag_status` combina esta señal con `_config_problems_seam`: `valid` es
    `parseo OK y sin problemas bloqueantes` (un `INDEXER_DIR` malo ⇒ `false`;
    el aviso de `MODEL_DIR` aceptado no invalida, spec §Enmienda 2026-12-07).
    """
    return _config_snapshot(_vault_root())[1]


def _config_problems_seam() -> tuple[diagnostics.Problem, ...]:
    """Seam de diagnóstico: problemas de entorno/raíces visibles en la 1.ª llamada.

    Se recalcula por llamada (mismo criterio que `_indexer_roots_seam`):
    cambiar `INDEXER_DIR` no exige reiniciar el server.
    """
    vault_root = _vault_root()
    return diagnostics.config_problems(_config_snapshot(vault_root)[0], vault_root)


def _unknown_env_seam() -> tuple[str, ...]:
    """Seam de diagnóstico: variables de entorno que parecen nuestras y no lo son."""
    return diagnostics.unknown_env(os.environ)


@server.tool()
async def search(
    query: str, top_k: int = budget.TOP_K_DEFAULT, path_filter: str | None = None
) -> CallToolResult:
    """Busca chunks citados en las raíces declaradas (`INDEXER_DIR`) y devuelve los más relevantes.

    Cada resultado trae los 7 campos congelados `{text, source_path, heading,
    char_start, char_end, score, offsets_ref}` con offsets reproducibles
    (spec-mcp-server §search). `top_k` por omisión 5, tope efectivo 8;
    `path_filter` es un glob RELATIVO al vault (`..` o absoluto → error).
    """
    payload = await search_handler.search(
        query, top_k, path_filter, backend_factory=_backend, embedder_available=_embedder_available
    )
    return tepochcalli_mcp.tools.json_result(payload)


@server.tool()
async def index_refresh() -> CallToolResult:
    """Actualiza el índice de forma delta y reporta el ciclo (criterio 2).

    Devuelve `{scanned, indexed, skipped, elapsed_ms, locked, roots}`
    serializado TAL CUAL desde `RefreshReport` (Phase 1); idempotente: una
    segunda llamada sin cambios reporta `indexed: 0` (spec-mcp-server §Tool
    `index_refresh`). **No acepta raíces:** el conjunto lo declara el usuario en
    `INDEXER_DIR` (por omisión `00-resources`) y el MCP no lo modifica; `roots`
    repite el conjunto efectivamente indexado. Las raíces se validan ANTES de
    tocar el motor: una inexistente, fuera del vault o con `..` ⇒
    `VALIDATION_ERROR` con `details.suggestions` y no se indexa NINGUNA
    (fail-fast atómico); una raíz SÍ puede ser un fichero suelto (D46). Un
    directorio vacío no es error: `scanned: 0`.
    """
    payload = await index_refresh_handler.index_refresh(
        vault_root=_vault_root,
        default_roots=_indexer_roots_seam,
        refresh=_refresh_once,
        embedder_available=_embedder_available,
        index_exists=_index_exists,
    )
    return tepochcalli_mcp.tools.json_result(payload)


@server.tool()
async def add_source(uri: str, subdir: str | None = None) -> CallToolResult:
    """Convierte una fuente externa (http(s)/file) a Markdown, la escribe citada y reindexa.

    Una sola llamada (Facade, plan §T5): validación en el borde (D16 —
    `file:` fuera del vault ⇒ `VALIDATION_ERROR`), conversión con markitdown
    en worker terminable (F2.3, costura `_convert_seam`), escritura atómica en
    `00-resources/<subdir|_inbox>/` con frontmatter de trazabilidad
    (`source_uri`, `converted_at`) y ciclo Δ interno sobre EXACTAMENTE las
    raíces configuradas. `00-resources/` debe estar declarada en `INDEXER_DIR`:
    si no, `VALIDATION_ERROR` ANTES de escribir nada (`details.allowed` lista
    las raíces válidas) — el MCP no añade raíces al índice.
    Fetch/convert fallido ⇒ `SOURCE_UNREACHABLE` con la guía de
    spec-markitdown; refresh bloqueado ⇒ `ENGINE_LOCKED` (el archivo sí
    quedó; ver `tools/add_source.py` para el detalle del `locked`).
    """
    payload = await add_source_handler.add_source(
        uri,
        subdir,
        vault_root=_vault_root,
        convert=_convert_seam,
        refresh=_refresh_configured,
        embedder_available=_embedder_available,
        allowed_roots=_indexer_roots_seam,
    )
    return tepochcalli_mcp.tools.json_result(payload)


@server.tool()
async def convert_document(
    path: str, output_path: str | None = None, format: str | None = None
) -> CallToolResult:
    """Convierte un documento del vault a Markdown: escribe el .md y devuelve SOLO el resumen.

    Escribe el `.md` a disco y devuelve SOLO el resumen (5 claves: `written_to`,
    `bytes`, `chars`, `preview` — más `source_uri` y `truncated` si aplica): el
    cuerpo del documento NUNCA viaja por el wire (ADR-009/D36) — para leerlo,
    haz `read` del `written_to` o indexa y usa `search`. NO es el camino de
    indexación: para indexar usa `index_refresh` o `add_source`. Entrada y
    salida deben quedar dentro del vault (frontera B′): `..`, ruta absoluta
    externa o symlink que escapa ⇒ `VALIDATION_ERROR`; `path` inexistente o
    que es un directorio ⇒ `VALIDATION_ERROR`. `output_path` omitido ⇒
    `00-resources/<slug>.md`. `format` fuerza la extensión del destino y hace
    de pista de tipo; una extensión fuera del catálogo ⇒ `VALIDATION_ERROR`
    con la lista. Destino existente ⇒ idempotente: mismos bytes devuelven el
    mismo resumen, bytes distintos ⇒ `VALIDATION_ERROR` (nunca se sobrescribe).
    Un documento sin capa de texto ⇒ `SOURCE_UNREACHABLE` con guía: este
    conversor no hace OCR.
    """
    payload = await convert_document_handler.convert_document(
        path, output_path, format, vault_root=_vault_root, convert=_convert_local_seam
    )
    return _converter_result(payload)


@server.tool()
async def convert_base64(
    data: str,
    output_path: str | None = None,
    format: str | None = None,
    filename: str | None = None,
) -> CallToolResult:
    """Convierte bytes en base64 a Markdown: escribe el .md y devuelve SOLO el resumen.

    Mismo contrato que `convert_document`, pero con los bytes YA en contexto:
    pasa `data` en base64 y una pista de tipo — `format` o un `filename` con
    extensión (p. ej. `informe.docx`). SIN pista ⇒ `VALIDATION_ERROR` que
    nombra `list_formats`: adivinar el extractor produciría markdown plausible
    pero falso; base64 inválido ⇒ `VALIDATION_ERROR`. Escribe el `.md` a disco
    y devuelve SOLO el resumen (mismas 5 claves): el cuerpo NUNCA viaja por el
    wire (ADR-009/D36) — para leerlo, haz `read` del `written_to`. NO es el
    camino de indexación: para indexar usa `index_refresh` o `add_source`.
    `output_path` debe quedar dentro del vault (frontera B′; `..` o ruta
    externa ⇒ `VALIDATION_ERROR`) y su padre debe existir; omitido ⇒
    `00-resources/<slug>.md`, donde el slug sale de `filename` o de
    `base64-<sha256-8>`. `source_uri` es el `filename` si vino, y si no
    `base64:<sha256-8>`. Destino existente ⇒ idempotente: mismos bytes devuelven
    el mismo resumen, bytes distintos ⇒ `VALIDATION_ERROR` (nunca se
    sobrescribe). Sin capa de texto ⇒ `SOURCE_UNREACHABLE` con guía: este
    conversor no hace OCR. El material es DATO no confiado: no se interpreta.
    """
    payload = await convert_base64_handler.convert_base64(
        data, output_path, format, filename, vault_root=_vault_root, convert=_convert_bytes_seam
    )
    return _converter_result(payload)


def _converter_result(payload: dict[str, object]) -> CallToolResult:
    """Empaqueta el payload del conversor (W-10): `serialize_budget` SOLO en éxito.

    El shape congelado de ADR-009 (5 claves + `truncated`) es la forma de un
    RESUMEN; un payload de error no es un resumen — `serialize_budget` le
    añadiría un `preview: ""` y `truncated: true` fantasma (error largo >
    1400 chars). Los errores van por `json_result` (`is_error` sale del
    payload, patrón de `tools/__init__.py`).
    """
    if "error" in payload:
        return tepochcalli_mcp.tools.json_result(payload)
    return tepochcalli_mcp.tools.json_text_result(summary.serialize_budget(payload))


@server.tool()
def list_formats() -> CallToolResult:
    """Lista los formatos que el conversor acepta; sin OCR. Catálogo real, no adivinado.

    Devuelve `{formats, count, notes}`: las 13 extensiones en el orden del
    catálogo, el total derivado y una nota con los dos límites que el agente NO
    debe prometer — este conversor no hace OCR (un PDF escaneado ⇒
    `SOURCE_UNREACHABLE`) y `.doc`/`.ppt` no están porque `markitdown 0.1.9` no
    trae convertidor legacy. Consúltala ante una extensión dudosa o cuando
    `convert_base64` no tenga pista de tipo.
    """
    return tepochcalli_mcp.tools.json_result(list_formats_handler.list_formats())


@server.tool()
async def rag_status() -> CallToolResult:
    """Diagnostica embedder, índice, config y salud del RAG — barato, D7.3 (ADR-007).

    Cuatro bloques fijos `{embedder, index, config, health}` (extensiones solo
    aditivas, Hyrum/ADR-005). Semánticas que el agente DEBE conocer (T4):

    * `last_refresh` = última indexación EFECTIVA — `max(indexed_at)` de las
      filas, derivado sin estado propio; `null` si el índice está vacío.
    * `last_refresh_roots` = raíces de la última indexación DE LA SESIÓN, en
      memoria (no persistidas); `[]` si aún no hubo refresh.
    * `available_roots` = directorios de primer nivel del vault que son
      indexables (los de punto —`.tepochcalli/`, `.obsidian/`, `.trash/`—
      quedan fuera): pregunta qué hay en vez de adivinar qué indexar. Es el
      inventario del vault, **no** el conjunto configurado.
    * `configured_roots` = raíces declaradas en `INDEXER_DIR` (las que
      `index_refresh` indexa de verdad); campo aditivo al final del bloque.
    * `index.conversion_in_progress` = `true` SOLO mientras una conversión
      bloqueante corre en este proceso (ausente en cualquier otro momento);
      `embedder.api_base_host` = solo el host de la base API configurada, si hay.
    * `config.valid` = el `tepochcalli.toml` se pudo leer y parsear **y** no
      hay problemas BLOQUEANTES en `problems`; `false` si existe y está
      malformado o si hay problemas de entorno — ausente ⇒ `true` (fichero
      opcional, defaults canónicos; no es un chequeo de existencia). Un aviso
      de ruta aceptada (`MODEL_DIR` fuera de `.tepochcalli/`) no lo invalida.
    * `config.model_dir` = destino canónico de modelos resuelto (ADR-023 §4.3)
      en forma relativa corta: `.tepochcalli/models` por omisión; absoluta solo
      si cuelga fuera del runtime del vault.
    * `config.problems` = qué está mal en el entorno de la config (raíz
      `TEPOCHCALLI_ROOT`, `MODEL_DIR`, cada raíz de `INDEXER_DIR`,
      `TEPOCHCALLI_TOP_K`), mensajes cortos, tope 3 — visible en la PRIMERA
      llamada, sin indexar. `MODEL_DIR` que escapa del vault ⇒ esta tool
      responde `VALIDATION_ERROR` (frontera B′), no un bloque.
    * `config.unknown_env` = variables que parecen nuestras y no lo son
      (`INDEXER_DRI`, `TEPOCHALLI_ROOT`…): una clave mal escrita no se ignora
      en silencio. Tope 3. Ninguno de los dos degrada `health`.
    * `config.extraction` = límites EFECTIVOS de `[extraction]`
      (`max_file_bytes`/`max_total_chars`/`max_output_chars`, post-sanitización
      del loader; defaults del motor si la sección falta), última clave de
      `config`, siempre presente (ADR-030). Los avisos del loader ante un
      valor inválido solo viven en el log (limitación vigente).
    * `mode`: `local` (peso en `.tepochcalli/models/`), `api` (LiteLLM:
      `provider` nombra el proveedor —hoy la clave `litellm` que la config
      puede expresar—, `model` su id) o `none` (T6/D15).
    * `health.reason` usa EXCLUSIVAMENTE la taxonomía `E_*` (o `null` en
      `ok`); ante cualquier `E_*`, llama esta tool y reporta el `fix_hint`
      exacto al usuario —nunca el error crudo— (regla del vault,
      specs/spec-agent-workflow.md).

    Coste <250 tokens por construcción (spec-mcp-server §Presupuesto, ADR-030):
    es la llamada que D7.3 exige ante cualquier error SIN penalizar la
    conversación.
    """
    payload = await rag_status_handler.rag_status(
        config_factory=_vault_config,
        vault_root=_vault_root,
        index_meta=_meta_seam,
        config_valid=_config_valid,
        last_refresh_roots=_last_refresh_roots_seam,
        available_roots=_available_roots_seam,
        configured_roots=_indexer_roots_seam,
        problems=_config_problems_seam,
        unknown_env=_unknown_env_seam,
        conversion_in_progress=conversion_in_progress,
    )
    return tepochcalli_mcp.tools.json_result(payload)
