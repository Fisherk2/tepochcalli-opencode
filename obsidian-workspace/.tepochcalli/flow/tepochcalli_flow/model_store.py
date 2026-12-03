"""Materialización del snapshot local del embedder — una sola función (T6/D59).

El write path (refresh) y el `embed-check` del CLI llaman aquí para garantizar
`<vault>/.tepochcalli/models/<slug>@<sha>/`. El read path (MCP) **no** llama:
solo exige el snapshot con `snapshot_defect` (`tepochcalli_mcp.embedder.require_local_model`)
y nunca descarga.

**Por qué en el flow y no en el wizard (D25):** el wizard Rust no descarga
modelos; ejecuta el CLI Python (`embed-check`), que es el único que habla con
HuggingFace. La descarga usa `revision=<sha>` y una caché ESTABLE dentro de
`<models>/.cache/<slug>@<sha>/`; después `SentenceTransformer.save(<stable>)`
materializa el directorio estable y solo el staging del intento se borra. Si el
estable ya existe y no está vacío, no se descarga nada (idempotente).

**Reanudación (corrección): NO existe entre procesos.** `huggingface_hub 1.33.0`
descarga cada blob a `<etag>.<uuid>.incomplete` y lo borra en un `finally`; los
reintentos con `Range` solo ocurren DENTRO de una corrida. La cancelación la
posee el wizard Rust (SIGINT + rollback V-18); aquí no hay señales ni modo
degradado de instalación.

APIs verificadas en `huggingface_hub 1.33.0` (instalado + docs oficiales):
`dry_run=True` de `snapshot_download` devuelve `DryRunFileInfo` con `file_size`
y `will_download` (https://github.com/huggingface/huggingface_hub/blob/v1.33.0/docs/source/en/guides/download.md);
`HfApi().list_repo_tree(repo_id, revision=, recursive=True)` da `RepoFile.path`
(https://github.com/huggingface/huggingface_hub/blob/v1.33.0/docs/source/en/package_reference/hf_api.md);
`tqdm_class` se pasa a `snapshot_download`, NO a cada `hf_hub_download`
(`_snapshot_download.py:202-206` del pin).

Firma verificada en el pin: `SentenceTransformer(model_name_or_path, *,
cache_folder=None, revision=None, device=None, ...)` (`sentence_transformers/
sentence_transformer/model.py:154-176`) y `SentenceTransformer.save(path: str,
...)` (`sentence_transformers/base/model.py:715-725`), que crea el directorio y
escribe el modelo reutilizable por `SentenceTransformer(path)`.
"""

from __future__ import annotations

import logging
import os
import shutil
import sys
import tempfile
from collections.abc import Callable, Sequence
from pathlib import Path
from typing import Final, Protocol

from huggingface_hub.utils.tqdm import tqdm as hub_tqdm

from .config import Config, model_slug

logger = logging.getLogger(__name__)

_WEIGHT_FILES: Final = ("model.safetensors", "pytorch_model.bin")
"""Pesos que la librería acepta (`SAFE_WEIGHTS_NAME`/`WEIGHTS_NAME` de transformers, pin
verificado): `SentenceTransformer.save()` escribe safetensors.

shortcut: no se reconoce el snapshot shardeado (`model.safetensors.index.json`); los modelos
soportados tienen pesos de un solo fichero — añadirlo si se adopta uno con shards.
"""

_HUB_SNAPSHOTS_DIR: Final = "snapshots"
"""Nivel del layout de caché hub de HuggingFace: `models--<slug>/snapshots/<sha>/`."""

_HEAVY_FORMAT_MARKERS: Final = ("onnx", "openvino", "tf", "pytorch")
"""Formatos que NO se descargan: el tree del repo los excluye de `allow_patterns`.

shortcut: filtro por substring del path; un nombre legítimo que contenga `tf`
también se excluiría — afinar con globs por directorio si aparece ese caso.
"""


class _DryRunInfo(Protocol):
    """Los dos campos del `DryRunFileInfo` que necesita el denominador real."""

    file_size: int | None
    will_download: bool


class _LoadableModel(Protocol):
    """Superficie mínima que usamos del modelo cargado (solo `save`)."""

    def save(self, path: str) -> None:
        """Escribe el modelo y su config en `path` (crea el directorio)."""
        ...


type ModelLoader = Callable[..., _LoadableModel]
"""Cargador inyectable (`SentenceTransformer` en producción; doble en tests)."""


class _StderrTqdm(hub_tqdm):
    """Barra de HF con salida forzada a stderr: stdout es el canal del protocolo."""

    def __init__(self, *args: object, **kwargs: object) -> None:
        kwargs["file"] = sys.stderr
        super().__init__(*args, **kwargs)  # type: ignore[no-untyped-call]  # HF tqdm sin anotar


class _StatusOnlyTqdm(_StderrTqdm):
    """Sin `{percentage}`: con total desconocido solo se emite texto de estado."""

    def __init__(self, *args: object, **kwargs: object) -> None:
        kwargs["bar_format"] = "{desc}: {n_fmt} [{elapsed}, {rate_fmt}]"
        super().__init__(*args, **kwargs)


def _progress_class(total: int | None) -> type[hub_tqdm]:
    """Barra con porcentaje solo si el denominador real existe; si no, estado."""
    return _StderrTqdm if total else _StatusOnlyTqdm


def _download_status(repo_id: str, revision: str, total: int | None) -> str:
    """Texto de estado del inicio de la descarga, SIN porcentajes inventados."""
    if total is None:
        return f"descargando {repo_id}@{revision}: tamaño desconocido, sin porcentaje"
    if total == 0:
        return f"descargando {repo_id}@{revision}: sin descargas pendientes"
    return f"descargando {repo_id}@{revision}: {total} bytes pendientes"


def _pending_download_bytes(entries: Sequence[_DryRunInfo]) -> int | None:
    """Denominador REAL: suma `file_size` de los ficheros que `will_download`.

    Un `file_size` desconocido entre los pendientes invalida el total: `None`
    fuerza texto de estado en vez de un `%` fabricado. Los ya cacheados no cuentan.
    """
    sizes = [entry.file_size for entry in entries if entry.will_download]
    if any(size is None for size in sizes):
        return None
    return sum(size for size in sizes if size is not None)


def _hub_tree_paths(repo_id: str, revision: str) -> list[str]:
    """Paths de `RepoFile` del tree pineado (v1.33.0, `HfApi.list_repo_tree`)."""
    from huggingface_hub import HfApi, RepoFile

    return [
        item.path
        for item in HfApi().list_repo_tree(repo_id, revision=revision, recursive=True)
        if isinstance(item, RepoFile)
    ]


def _hub_dry_run(
    repo_id: str, revision: str, cache_dir: str, allow_patterns: list[str]
) -> Sequence[_DryRunInfo]:
    """Solo METADATA: what-would-download, sin descargar ningún blob."""
    from huggingface_hub import snapshot_download

    return snapshot_download(
        repo_id,
        revision=revision,
        cache_dir=cache_dir,
        allow_patterns=allow_patterns,
        dry_run=True,
        tqdm_class=_StderrTqdm,
    )


def _hub_snapshot(
    repo_id: str,
    revision: str,
    cache_dir: str,
    allow_patterns: list[str],
    tqdm_class: type[hub_tqdm],
) -> None:
    """Descarga real filtrada, con la barra en stderr (v1.33.0, `tqdm_class`)."""
    from huggingface_hub import snapshot_download

    snapshot_download(
        repo_id,
        revision=revision,
        cache_dir=cache_dir,
        allow_patterns=allow_patterns,
        tqdm_class=tqdm_class,
    )


def _download_allow_patterns(repo_id: str, revision: str) -> list[str]:
    """Todos los ficheros del tree salvo los formatos pesados que no usa el embedder."""
    return [
        path
        for path in _hub_tree_paths(repo_id, revision)
        if not any(marker in path.lower() for marker in _HEAVY_FORMAT_MARKERS)
    ]


def is_materialized(config: Config) -> bool:
    """Indica si el snapshot estable existe y NO está vacío (sin tocar red)."""
    path = config.embedding_model_path
    return path.is_dir() and any(path.iterdir())


def snapshot_defect(path: Path, revision: str) -> str | None:
    """Qué le falta al snapshot para que la librería lo cargue; `None` si está completo.

    Comprobación **barata** (sin cargar torch): manifiesto `config.json`, un fichero de
    pesos real (`model.safetensors`, el que escribe `save()`, o `pytorch_model.bin`) y
    —si el snapshot es una caché hub de HuggingFace (`snapshots/<sha>/`, layout real del
    cache)— que la revisión resuelta sea la pineada. Una descarga interrumpida deja el
    directorio con entradas y sin pesos: mirar solo «no vacío» lo daba por bueno (TD-29).
    """
    if not path.is_dir():
        return "no existe"
    if not (path / "config.json").is_file():
        return "falta el manifiesto config.json"
    if not any((path / weight).is_file() for weight in _WEIGHT_FILES):
        return f"faltan los pesos ({' o '.join(_WEIGHT_FILES)})"
    resolved = path.resolve()
    if resolved.parent.name == _HUB_SNAPSHOTS_DIR and resolved.name != revision:
        return f"la revisión del snapshot es {resolved.name}, no la configurada {revision}"
    return None


def ensure_local_model(config: Config, *, loader: ModelLoader | None = None) -> Path:
    """Materializa (si falta) y devuelve el path estable `<models>/<slug>@<sha>/`.

    Idempotente: con el directorio ya poblado no llama al loader. Consulta el tree
    del repo pineado para excluir los formatos pesados, mide los bytes pendientes
    con `dry_run=True` y descarga con `tqdm_class` a stderr (sin `%` si el total es
    desconocido). Luego guarda con `save()` en un staging temporal por intento y
    lo renombra atómicamente al path estable. Solo el staging se borra siempre.
    La cancelación y el rollback son del wizard Rust; este módulo no instala señales.
    """
    stable = config.embedding_model_path
    if is_materialized(config):
        return stable
    config.models_dir.mkdir(parents=True, exist_ok=True)
    download_cache = (
        config.models_dir
        / ".cache"
        / f"{model_slug(config.embedding.model)}@{config.embedding.revision}"
    )
    download_cache.mkdir(parents=True, exist_ok=True)
    staging = Path(tempfile.mkdtemp(prefix=".model-staging-", dir=config.models_dir))
    try:
        repo_id = config.embedding.model
        revision = config.embedding.revision
        allow = _download_allow_patterns(repo_id, revision)
        total = _pending_download_bytes(_hub_dry_run(repo_id, revision, str(download_cache), allow))
        logger.info("%s", _download_status(repo_id, revision, total))
        if total != 0:  # todo en caché ⇒ no hay barra que mostrar
            _hub_snapshot(repo_id, revision, str(download_cache), allow, _progress_class(total))
        model = (loader or _default_loader)(
            repo_id,
            device=config.embedding.device,
            revision=revision,
            cache_folder=str(download_cache),
            trust_remote_code=config.embedding.trust_remote_code,
        )
        model.save(str(staging))
        try:
            os.replace(staging, stable)
        except OSError:
            # Carrera con otra materialización: si el ganador dejó el path
            # poblado, ese es el bueno; si no, el fallo es real.
            if is_materialized(config):
                return stable
            raise
        return stable
    finally:
        # `.cache/` es estable, pero HF borra sus blobs `.incomplete` en SU
        # propio `finally`: no hay reanudación entre procesos. Aquí se descarta
        # SOLO el staging; si el rename triunfó, ya no existe.
        if staging.exists():
            shutil.rmtree(staging, ignore_errors=True)


def _default_loader(
    model: str,
    *,
    device: str,
    revision: str,
    cache_folder: str,
    trust_remote_code: bool = False,
) -> _LoadableModel:
    """Carga real con `sentence-transformers` (import perezoso: torch pesa)."""
    from sentence_transformers import SentenceTransformer

    return SentenceTransformer(
        model,
        device=device,
        revision=revision,
        cache_folder=cache_folder,
        trust_remote_code=trust_remote_code,
    )
