"""Configuración del flow: carga de `tepochcalli.toml` con fallbacks a defaults (T3).

Fuentes de verdad de claves y defaults:

* specs/spec-embeddings.md §"Estructura de `tepochcalli.toml` (raíz de `.tepochcalli/`)" (D11):
  plantilla canónica — sin modelo default / 1536 bytes / 192 bytes / top_k 5.
* specs/spec-rag-engine.md §Embeddings — E1: `[embedding] device`, default `"cpu"`.
* ADR-020: embeddings sin modelo ni revisión por defecto (C5.5: sin fallback).

Política de errores (decisión T3): el loader **nunca lanza**, salvo `ModelDirError`
(`MODEL_DIR` que escapa del vault, frontera B′). Archivo ausente =
defaults (sin modelo ⇒ aviso y `provider = "none"`); TOML malformado = warning +
defaults (se pierden todas las overrides); clave/sección desconocida, tipo
erróneo o `provider` fuera de
{local, litellm, none} = warning + default de ese campo (las overrides hermanas se
respetan). Todo se loggea con `logging.getLogger(__name__)`.

Config por entorno: además del toml, `load_config` lee `INDEXER_DIR` (raíces
indexables por omisión, `Config.indexer_roots`). `TEPOCHCALLI_TOP_K` (el default
de `search`) NO se lee aquí: lo consume `tepochcalli_mcp.budget` en import,
donde tampoco hay vault del que leer el toml.

Seguridad: dos fuentes de clave, env > fichero (fix cross-layer 2026-10-28).
`env_name_api_key` es el NOMBRE de la variable; `api_key` es la clave literal
que el wizard escribe en el
toml gitignored. Ninguna de las dos se renderiza: `api_key` lleva `repr=False` y
el log del loader solo nombra `env_name_api_key` (docs/SECURITY.md;
spec-embeddings.md §Security Considerations).

Este módulo es código de dominio: NO importa `cocoindex` ni `lancedb` (test de
arquitectura, T9).
"""

from __future__ import annotations

import logging
import os
import re
import tomllib
from dataclasses import Field, dataclass, field, fields, replace
from pathlib import Path
from typing import Any, ClassVar, Final, Literal, Protocol
from urllib.parse import urlparse

logger = logging.getLogger(__name__)

CONFIG_RELPATH: Final = Path(".tepochcalli/tepochcalli.toml")
MODELS_RELPATH: Final = Path(".tepochcalli/models")

type EmbeddingProvider = Literal["local", "litellm", "none"]
"""Valores de `[embedding].provider` — dominio cerrado (D15/T6)."""

DEFAULT_EMBEDDING_PROVIDER: Final[EmbeddingProvider] = "none"
"""Proveedor por defecto; `none` = instalación degradada (D15/T6)."""

DEFAULT_EMBEDDING_DEVICE: Final = "cpu"
DEFAULT_ENV_NAME_API_KEY: Final = "TEPOCHCALLI_EMBED_API_KEY"
DEFAULT_MAX_CHUNK_SIZE: Final = 1536
DEFAULT_CHUNK_OVERLAP: Final = 192
MIN_MAX_CHUNK_SIZE: Final = 256
MAX_MAX_CHUNK_SIZE: Final = 32768
MIN_CHUNK_OVERLAP: Final = 0
MAX_CHUNK_OVERLAP: Final = 32767
DEFAULT_TOP_K: Final = 5
DEFAULT_MAX_FILE_BYTES: Final = 104_857_600
"""Default del motor para `[extraction].max_file_bytes` (100 MiB; F5)."""
DEFAULT_MAX_TOTAL_CHARS: Final = 20_000_000
"""Default del motor para `[extraction].max_total_chars` (glifos, doble pasada)."""
DEFAULT_MAX_OUTPUT_CHARS: Final = 10_000_000
"""Default del motor para `[extraction].max_output_chars` (chars de salida)."""
MIN_MAX_FILE_BYTES: Final = 1_048_576
MAX_MAX_FILE_BYTES: Final = 1_073_741_824
MIN_MAX_TOTAL_CHARS: Final = 1_000_000
MAX_MAX_TOTAL_CHARS: Final = 200_000_000
MIN_MAX_OUTPUT_CHARS: Final = 1_000_000
MAX_MAX_OUTPUT_CHARS: Final = 100_000_000
DEFAULT_INDEXER_ROOTS: Final[tuple[str, ...]] = ("00-resources",)
"""Raíces indexadas cuando `INDEXER_DIR` no declara ninguna (`citation.RESOURCES_DIR`).

Literal propio porque `citation` importa este módulo (el dominio apunta hacia
dentro): un import inverso sería circular.
"""

INDEXER_DIR_ENV: Final = "INDEXER_DIR"
"""Raíces a indexar declaradas en `opencode.json` (`mcp.servers.*.environment`).

Multi-valor separado por COMAS — nunca `os.pathsep`: `:` colisiona con `C:\\`.
Las rutas son relativas al vault; el borde (`paths.validate_roots`) rechaza las
que caen fuera (B′).
"""

TOP_K_ENV: Final = "TEPOCHCALLI_TOP_K"
"""Nombre de la env con el default de `search.top_k` (`opencode.json` → `environment`).

La consume `tepochcalli_mcp.budget` en import (aquí no: el toml no la declara).
"""

MODEL_DIR_ENV: Final = "MODEL_DIR"
"""Destino de modelos declarado en `opencode.json` (`mcp.servers.*.environment`).

Canónico (ADR-023 §4.3): lo leen el wizard, el MCP y este loader. Relativa al
vault o absoluta DENTRO del vault; `..`/escape por symlink ⇒ `ModelDirError`
(frontera B′) ANTES del primer escrito. Sin la variable ⇒ default
`vault_root / MODELS_RELPATH` + línea DEBUG, cero fallo.
"""


class ModelDirError(ValueError):
    """`MODEL_DIR` que escapa del vault — frontera B′ (ADR-023 §4.3).

    `ValueError`: la guarda compartida `internal_guard` la traduce a
    `VALIDATION_ERROR` (antes del `except Exception` genérico), así que el
    borde responde el código canónico sin tocar el mapeo de errores.
    """


def is_under_runtime(path: Path, vault_root: Path) -> bool:
    """¿`path` cuelga del runtime del vault (`.tepochcalli/`)? Frontera B′ (ADR-023 §4.3).

    Única derivación de «dentro del runtime»: la usan el warning de
    `resolve_models_dir`, `model_dir_problems` y `display_model_dir` — antes
    eran tres comprobaciones distintas que podían divergir. Solo se normaliza
    el ancla (`vault_root`); `path` se compara tal cual para que el default sin
    resolver —el symlink `<vault>/.tepochcalli/models`— siga contando como dentro
    del runtime pese a apuntar fuera (`HF_HOME` exige la ruta del symlink).
    """
    return path.is_relative_to((vault_root / ".tepochcalli").resolve())


def resolve_models_dir(vault_root: Path) -> Path:
    """Resuelve el destino de modelos desde `MODEL_DIR` o el default canónico.

    Sin la variable ⇒ `vault_root / MODELS_RELPATH` SIN resolver + DEBUG, sin
    fallo (se conserva la ruta del symlink: `apply_model_cache_env` publica
    `HF_HOME` sobre ella, contrato de `<vault>/.tepochcalli/models`). Con valor,
    si resuelve al MISMO destino que el default canónico se acepta y se devuelve
    sin resolver (el symlink a otro disco es legítimo): `..`, ruta inválida o
    escape por symlink ⇒ `ModelDirError` antes de crear nada; dentro del vault
    pero fuera de `.tepochcalli/` ⇒ warning en log y se usa igual (acumulación
    sin sorpresas, ADR-023 §4.5).
    """
    raw = (os.environ.get(MODEL_DIR_ENV) or "").strip()
    default = vault_root / MODELS_RELPATH
    if not raw:
        logger.debug("MODEL_DIR ausente: default %s", default)
        return default
    candidate = Path(raw)
    if ".." in candidate.parts:
        raise ModelDirError(f"MODEL_DIR con segmentos '..' (escape del vault): {raw!r}")
    root = vault_root.resolve()
    try:
        resolved = (candidate if candidate.is_absolute() else root / candidate).resolve()
        canonical = default.resolve()
    except (ValueError, RuntimeError, OSError) as exc:
        # null byte / bucle de symlinks / error de FS al resolver: la ruta es
        # inutilizable, igual que un escape — validación de usuario, no INTERNAL.
        # Solo el tipo de excepción: el texto de `Path.resolve` puede traer rutas absolutas.
        raise ModelDirError(f"MODEL_DIR inválido: {raw!r} ({type(exc).__name__})") from None
    if resolved == canonical:
        # El payload declara el default canónico: se acepta aunque
        # `.tepochcalli/models` sea symlink a otro disco (benchmarks y modelos
        # movidos), y se devuelve SIN resolver — `HF_HOME` publica esta ruta.
        logger.debug("MODEL_DIR canónico: %s", raw)
        return default
    if not resolved.is_relative_to(root):
        # El mensaje viaja al cliente (`validation_error(str(exc))`): solo el
        # valor crudo, nunca la raíz resuelta — `rag_status` promete no filtrar el home.
        raise ModelDirError(f"MODEL_DIR fuera del vault (B′): {raw!r}")
    if not is_under_runtime(resolved, root):
        logger.warning("MODEL_DIR %r fuera de .tepochcalli/ (se usa igual)", raw)
    return resolved


VAULT_ROOT_ENV: Final = "TEPOCHCALLI_VAULT_ROOT"
"""Override de la raíz del vault (pruebas/vaults alternativos); default: la del payload.

Vive aquí (S2) y no en `app`: el gate `embed-check` resuelve la raíz sin
importar el motor (`cocoindex`/`SentenceTransformerEmbedder` de `app.py`).
`app` lo re-exporta para sus consumidores existentes.
"""


def resolve_vault_root() -> Path:
    """Resuelve la raíz del vault (absoluta): env `TEPOCHCALLI_VAULT_ROOT` o la del payload.

    La derivación por `__file__` es estable porque el paquete es editable desde
    `<vault>/.tepochcalli/flow/` (mismo layout que instala el wizard, D2):
    este fichero cuelga del mismo directorio que `app.py`, así que
    `parents[3]` da el mismo vault. Se resuelve SIEMPRE: `source_path` y el
    walk deben ser independientes del cwd (misma regla que el composition
    root del MCP).
    """
    override = os.environ.get(VAULT_ROOT_ENV)
    if override:
        return Path(override).resolve()
    return Path(__file__).resolve().parents[3]


def is_sha40(revision: str) -> bool:
    """ADR-020 §4.5: `revision` es commit SHA de 40 hex, nunca branch ni tag.

    Misma regla que el wizard (`domain::is_sha40_revision`, gate antes del
    primer connect); aquí la aplica el read path al cargar el TOML.
    """
    return re.fullmatch(r"[0-9a-fA-F]{40}", revision) is not None


def model_slug(model: str) -> str:
    """Nombre de directorio seguro para un id de modelo (sin `/` ni separadores).

    Los ids de HuggingFace pueden llevar `org/nombre` (`BAAI/bge-m3`): el `/`
    se sustituye por `__` para que `<models>/<slug>@<sha>/` sea UN nivel de
    directorio y no una ruta anidada. La fórmula la comparte el wizard (F6) al
    materializar el modelo.
    """
    return model.replace("/", "__")


EMBEDDING_PROVIDERS: Final = ("local", "litellm", "none")
"""Valores aceptados de `[embedding].provider` — `none` es el 3.er valor (D15, T6).

`none` (instalación degradada, salida 5 del wizard) era inexpressable hasta
T6: el loader lo advertía y caía a `local` EN SILENCIO justamente cuando la
config degradada lo escribe. Es corrección de hechos (ADR-007 ya había
decidido el estado `none`) ⇒ sin ADR nuevo (plan §2 D15).
"""
_KNOWN_SECTIONS: Final = ("embedding", "chunking", "extraction")


@dataclass(frozen=True)
class EmbeddingConfig:
    """Sección `[embedding]` — spec-embeddings.md §tepochcalli.toml; device: E1 (D11).

    `env_name_api_key` es el nombre de la variable y `api_key` la clave literal que
    el wizard escribe en el toml gitignored; solo se usan con
    `provider = "litellm"` y SIEMPRE vía `resolve_api_key()`.
    """

    provider: EmbeddingProvider = DEFAULT_EMBEDDING_PROVIDER
    model: str = ""
    revision: str = ""
    """SHA de la revisión HF del modelo — `[embedding].revision` (T6/D59).

    Sin defaults (ADR-020/C5.5): el usuario declara su modelo y su SHA de 40
    hex; sin modelo configurado el loader avisa y degrada a `provider = "none"`.
    """

    device: str = DEFAULT_EMBEDDING_DEVICE
    """`cpu|cuda|cuda:N|mps|auto` (minúsculas exactas, ADR-015); inválido ⇒ `cpu` con aviso."""
    env_name_api_key: str = DEFAULT_ENV_NAME_API_KEY
    """Nombre de entorno `^[A-Za-z_][A-Za-z0-9_]*$`; inválido ⇒ default con aviso."""
    api_key: str | None = field(default=None, repr=False)
    """Clave LITERAL del toml (el wizard la escribe en el fichero gitignored).

    `repr=False`: ni `repr(EmbeddingConfig())` ni `repr(Config())` la exponen —
    en logs sale solo el símbolo `env_name_api_key`. Se resuelve siempre vía
    `resolve_api_key()`, nunca leyendo el campo a pelo.
    """

    api_base: str | None = None
    """URL base del endpoint API (`[embedding].api_base`, F1.1 beta.17) — solo `litellm`.

    Aditivo y opcional: ausente ⇒ el id pasa a LiteLLM tal cual (rutas nativas
    intactas); presente y válida ⇒ modelo efectivo `openai/<id>` + kwarg
    `api_base` (ver `litellm_model_and_kwargs`). Malformada ⇒ warning y
    `provider = "none"` en el loader, nunca lanza.
    """

    api_version: str | None = None
    """Versión de API de Azure (`[embedding].api_version`, excepción Azure beta.17).

    Aditivo y opcional, consumido solo por la ruta Azure: el `model` guardado es
    el deployment y el kwarg es `api_version`. Presente ⇒ string no vacío sin
    espacios (inválido ⇒ degrada a `none` con aviso).
    """

    last_probe_dims: int = 0
    """Dims del último probe manual de API que el wizard persiste (F4.3 beta.17).

    Aditivo y opcional: `0` = nunca se probó (o el wizard aún no lo escribe —
    la persistencia es del slice de cierre); `rag_status` lo omite entonces.
    """

    last_probe_latency_ms: int = 0
    """Latencia ms del último probe manual (par de `last_probe_dims`); `0` = ausente."""

    last_probe_cause: str | None = None
    """Causa clasificada del último probe fallido (token corto); `None` si no hubo fallo."""

    trust_remote_code: bool = False
    """Constancia del consentimiento informado para ejecutar código del repo HF.

    Aditivo y `false` por defecto: NO autoriza a descargar ni a ejecutar código
    remoto en modo no-interactivo. Solo el wizard, tras consentimiento explícito,
    activa el flag `--trust-remote-code` del gate; Python se limita a registrarlo.
    """

    def resolve_api_key(self) -> str | None:
        """Clave del proveedor: env nombrada por `env_name_api_key`, si no `api_key`, si no `None`.

        Única implementación de la precedencia (env > fichero) para los dos
        readers (`app.py` y `tepochcalli_mcp/embedder.py`). Recorta espacios y
        trata la cadena vacía como ausente; devuelve SOLO el valor a mano, que
        nunca debe concatenarse en mensajes, `repr` ni logs.
        """
        from_env = os.environ.get(self.env_name_api_key, "").strip()
        if from_env:
            return from_env
        return (self.api_key or "").strip() or None


def litellm_model_and_kwargs(
    model: str, api_base: str | None, api_version: str | None
) -> tuple[str, dict[str, str]]:
    """Construcción ÚNICA de la op API (F1.2): `(modelo efectivo, kwargs)` para LiteLLM.

    * Con `api_version` (ruta Azure): `azure/<deployment>` (anti-doble) +
      kwargs `api_base` (si hay) y `api_version`.
    * Con `api_base`: `openai/<id>` (anti-doble) + kwarg `api_base` — requisito
      documentado para endpoints OpenAI-compatibles (informe beta.16 §3).
    * Sin base ni versión: el id tal cual y sin kwargs (nativas intactas).

    El TOML guarda el id pelado del usuario; esta normalización vive solo aquí
    y la usan igual el write path (`app._build_embedder`) y el read path
    (`tepochcalli_mcp.embedder.build_read_cut`).
    """
    base = api_base or None
    version = api_version or None
    if version is not None:
        effective = model if model.startswith("azure/") else f"azure/{model}"
        kwargs: dict[str, str] = {}
        if base is not None:
            kwargs["api_base"] = base
        kwargs["api_version"] = version
        return effective, kwargs
    if base is not None:
        effective = model if model.startswith("openai/") else f"openai/{model}"
        return effective, {"api_base": base}
    return model, {}


_LOOPBACK_HOSTS: Final = frozenset({"localhost", "127.0.0.1", "::1"})
"""Hosts loopback admitidos con `http` en `api_base` (F1.1: https salvo loopback)."""


def _is_valid_api_base(value: str) -> bool:
    """¿`api_base` utilizable? https/http-loopback, sin userinfo/query/fragment/sufijo.

    C1 (corrector): TODA la lectura de componentes de `urlparse` va en un solo
    `try/except ValueError` — `urlparse` lanza al parsear (IPv6 sin cerrar,
    netloc con caracteres NFKC inseguros como `／`) y `.port` lanza al leerlo
    (no numérico o fuera de rango); el loader degrada a `none`, jamás lanza.
    """
    if not value or not value.isascii() or any(ch.isspace() for ch in value):
        return False
    try:
        parsed = urlparse(value)
        hostname = parsed.hostname
        username = parsed.username
        password = parsed.password
        port = parsed.port
    except ValueError:
        return False
    if parsed.scheme not in ("https", "http") or hostname is None:
        return False
    if port is not None and not 1 <= port <= 65535:
        return False
    if parsed.scheme == "http" and hostname not in _LOOPBACK_HOSTS:
        return False
    if username is not None or password is not None:
        return False
    if parsed.query or parsed.fragment:
        return False
    return not parsed.path.rstrip("/").endswith("/embeddings")


def _is_valid_api_version(value: str) -> bool:
    """¿`api_version` utilizable? String no vacío y sin espacios (ruta Azure, F1.1)."""
    return bool(value) and not any(character.isspace() for character in value)


_DEVICE_RE: Final = re.compile(r"^(cpu|cuda|cuda:\d+|mps|auto)$")
"""Devices admitidos de `[embedding].device` — minúsculas exactas (ADR-015, como el wizard)."""


def _is_valid_device(value: str) -> bool:
    """¿`device` utilizable? Solo `cpu` | `cuda` | `cuda:N` (N≥0) | `mps` | `auto`."""
    return _DEVICE_RE.fullmatch(value) is not None


_API_KEY_ENV_RE: Final = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*$")
"""Patrón de nombre de variable de entorno para `[embedding].env_name_api_key`."""


def _is_valid_env_name_api_key(value: str) -> bool:
    """¿`env_name_api_key` es un nombre de entorno buscable? `^[A-Za-z_][A-Za-z0-9_]*$`."""
    return _API_KEY_ENV_RE.fullmatch(value) is not None


LATENCY_GATE_THRESHOLD_MS: Final = 10_000
"""Gate beta.18 D-GATE (spec-mcp-server §Enmienda beta.18): probe API >10 s aborta el refresh."""

EMBED_TIMEOUT_SECONDS: Final = 120.0
"""Timeout de inferencia de un embed (corrector beta.17): UNA constante compartida.

La usan el probe manual del wizard (`flow/__main__.cmd_embed_probe`, que la
pasa como kwarg `timeout` a la llamada pineada) y el read path del MCP
(`tepochcalli_mcp.embedder.EMBED_TIMEOUT`, mismo valor inyectable en tests).
120 s = el bound histórico del probe en proceso.
"""


def provider_cause_token(exc: BaseException) -> str | None:
    """Token cerrado de causa del proveedor por `status_code`/clase (F1.5), o `None`.

    UNA sola tabla para los dos lados del seam (corrector): la consumen
    `flow/__main__._probe_cause` (respaldo `network` si `None`) y
    `tepochcalli_mcp.embedder._provider_cause` (→ `INTERNAL` sin causa si
    `None`). Robusto entre versiones de litellm pineada: manda `status_code`
    cuando la excepción lo trae.
    """
    status = getattr(exc, "status_code", None)
    name = type(exc).__name__
    if status in (401, 403) or name in {"AuthenticationError", "PermissionDeniedError"}:
        return "auth"
    if status == 404 or name == "NotFoundError":
        return "not_found"
    if status == 400 or name == "BadRequestError":
        return "bad_request"
    if status == 429 or name == "RateLimitError":
        return "rate_limited"
    if isinstance(exc, TimeoutError) or name in {"Timeout", "APITimeoutError"}:
        return "timeout"
    if isinstance(exc, ConnectionError) or name in {"APIConnectionError", "ConnectError"}:
        return "network"
    return None


@dataclass(frozen=True)
class ChunkingConfig:
    """Sección `[chunking]` — en BYTES, no chars (F4/D11, spec-rag-engine.md §Chunking).

    Rangos admitidos (loader = spec F4 = ejemplo): `max_chunk_size` en
    [256, 32768] bytes, `overlap` en [0, 32767] bytes y la pareja exige
    `overlap < max_chunk_size` efectivos; fuera de rango o de tipo no-`int`
    ⇒ warning + default (la pareja inválida restaura AMBOS defaults).
    """

    max_chunk_size: int = DEFAULT_MAX_CHUNK_SIZE
    overlap: int = DEFAULT_CHUNK_OVERLAP


@dataclass(frozen=True)
class ExtractionConfig:
    """Sección `[extraction]`: límites por fichero de tamaño y de extracción PDF.

    Sin clave en el TOML manda el default del motor (comportamiento histórico);
    valor fuera de rango o de tipo no-`int` ⇒ warning + default de ese campo
    (nunca lanza). Rangos admitidos: `max_file_bytes` en [1 MiB, 1 GiB],
    `max_total_chars` en [1M, 200M] glifos, `max_output_chars` en [1M, 100M].
    `max_chars_per_page` (100000) es interno y NO configurable.
    """

    max_file_bytes: int = DEFAULT_MAX_FILE_BYTES
    max_total_chars: int = DEFAULT_MAX_TOTAL_CHARS
    max_output_chars: int = DEFAULT_MAX_OUTPUT_CHARS


@dataclass(frozen=True)
class Config:
    """Configuración resuelta del flow para un vault.

    La igualdad compara las secciones parseadas, no `models_dir` (dos configs con
    la misma configuración sobre raíces de vault distintas son iguales).
    """

    models_dir: Path = field(compare=False)
    embedding: EmbeddingConfig = EmbeddingConfig()
    chunking: ChunkingConfig = ChunkingConfig()
    extraction: ExtractionConfig = ExtractionConfig()
    indexer_roots: tuple[str, ...] = DEFAULT_INDEXER_ROOTS
    """Raíces indexables por omisión (`INDEXER_DIR`), relativas al vault (ADR-010)."""

    @property
    def embedding_model_path(self) -> Path:
        """Snapshot local estable del embedder: `<models>/<slug>@<sha>/` (T6/D59).

        Es la ÚNICA referencia de ambos caminos: el write path materializa/carga
        este directorio y el read path lo exige (sin descargar). `embedding.model`
        sigue siendo el ID para mostrar/`rag_status`; el SHA viene de
        `embedding.revision`.
        """
        return self.models_dir / f"{model_slug(self.embedding.model)}@{self.embedding.revision}"

    def apply_model_cache_env(self) -> None:
        """Fija el cache de modelos del vault en el entorno del proceso.

        De llamarse ANTES de construir cualquier embedder (entrypoint/lifespan,
        spec-rag-engine.md §Embeddings — E1/T3): `SENTENCE_TRANSFORMERS_HOME` y
        `HF_HOME` apuntan a `<vault>/.tepochcalli/models` para que la descarga
        ocurra una vez bajo el vault autocontenido y nunca en `~/.cache`
        (spec-embeddings.md §Cache de modelos y §Alternatives Considered).
        Crea el directorio si no existe.
        """
        self.models_dir.mkdir(parents=True, exist_ok=True)
        os.environ["SENTENCE_TRANSFORMERS_HOME"] = str(self.models_dir)
        os.environ["HF_HOME"] = str(self.models_dir)


def load_config(vault_root: Path) -> Config:
    """Resuelve la config del flow para `vault_root` (ver docstring del módulo).

    Lee `<vault_root>/.tepochcalli/tepochcalli.toml` (opcional) y lo mergea
    sobre los defaults canónicos; devuelve un `Config` inmutable listo para el
    entrypoint, que debe llamar a `config.apply_model_cache_env()` antes de
    construir el embedder.

    Migración: `[search]` ya no es una sección del contrato (`top_k` se declara
    en `opencode.json` vía `TEPOCHCALLI_TOP_K`); un toml viejo que la traiga
    solo recibe el warning de sección desconocida — el loader sigue sin lanzar.

    La excepción es `MODEL_DIR`: un valor que escapa del vault (`..`/symlink)
    ⇒ `ModelDirError` (frontera B′, ADR-023 §4.3) ANTES de cualquier escrito.
    """
    config_path = vault_root / CONFIG_RELPATH
    raw = _read_toml(config_path)
    _warn_unknown_sections(raw, config_path)
    resolved = Config(
        models_dir=resolve_models_dir(vault_root),
        embedding=_resolve_embedding(_section(raw, "embedding", config_path), config_path),
        chunking=_resolve_chunking(_section(raw, "chunking", config_path), config_path),
        extraction=_resolve_extraction(_section(raw, "extraction", config_path), config_path),
        indexer_roots=_indexer_roots_from_env(),
    )
    logger.debug(
        "Config de %s: provider=%s model=%s device=%s env_name_api_key=%s "
        "(solo se propaga el nombre de la variable, jamás su valor)",
        config_path,
        resolved.embedding.provider,
        resolved.embedding.model,
        resolved.embedding.device,
        resolved.embedding.env_name_api_key,
    )
    return resolved


def _indexer_roots_from_env() -> tuple[str, ...]:
    """Raíces de `INDEXER_DIR`: split por `,`, `strip()` y descarta vacíos.

    Ausente, vacía o solo separadores ⇒ `DEFAULT_INDEXER_ROOTS`. No se valida
    ninguna ruta aquí (el loader no hace I/O ni lanza, salvo `ModelDirError`
    de `MODEL_DIR` — B′): el borde MCP
    (`paths.validate_roots`) exige existencia y que la raíz caiga dentro del
    vault, aceptando una absoluta que resuelva dentro (B′/D47).
    """
    raw = os.environ.get(INDEXER_DIR_ENV, "")
    roots = tuple(part.strip() for part in raw.split(",") if part.strip())
    return roots or DEFAULT_INDEXER_ROOTS


def _read_toml(config_path: Path) -> dict[str, object]:
    """Devuelve el TOML parseado o `{}` si el archivo falta, es ilegible o está malformado."""
    try:
        raw: dict[str, object] = tomllib.loads(config_path.read_text(encoding="utf-8"))
    except FileNotFoundError:
        return {}
    except (UnicodeDecodeError, tomllib.TOMLDecodeError) as exc:
        logger.warning(
            "TOML malformado en %s (%s); se descartan las overrides y se usan los defaults",
            config_path,
            exc,
        )
        return {}
    except OSError as exc:
        logger.warning("No se pudo leer %s (%s); se usan los defaults", config_path, exc)
        return {}
    return raw


def _warn_unknown_sections(raw: dict[str, object], config_path: Path) -> None:
    """Advierte sobre secciones fuera del contrato canónico (spec-embeddings.md)."""
    for name in raw:
        if name not in _KNOWN_SECTIONS:
            logger.warning(
                "Sección desconocida [%s] en %s; ignorada (contrato: spec-embeddings.md)",
                name,
                config_path,
            )


def _section(raw: dict[str, object], name: str, config_path: Path) -> dict[str, object]:
    """Extrae la tabla TOML de una sección conocida; `{}` si ausente o no-tabla."""
    value = raw.get(name)
    if value is None:
        return {}
    if not isinstance(value, dict):
        logger.warning("La sección [%s] de %s no es una tabla TOML; ignorada", name, config_path)
        return {}
    return value


class _DataclassSection(Protocol):
    """Protocolo estructural de una sección de config (siempre un dataclass frozen).

    `dataclasses.fields`/`dataclasses.replace` exigen `DataclassInstance` —el
    protocolo interno de typeshed— y una `SectionT` sin cota no lo satisface
    (`--strict` lo rechaza en el borde). Se declara aquí el ÚNICO miembro que
    ese protocolo inspecciona, de modo que la cota del TypeVar de
    `_merge_section` sea real sin relajar el chequeo ni introducir `cast`.
    """

    __dataclass_fields__: ClassVar[dict[str, Field[Any]]]


def _merge_section[SectionT: _DataclassSection](
    section_name: str, defaults: SectionT, values: dict[str, object], config_path: Path
) -> SectionT:
    """Aplica las overrides válidas de una sección sobre sus defaults, warning por clave mala."""
    known_fields = {item.name for item in fields(defaults)}
    updates: dict[str, object] = {}
    for key, value in values.items():
        if key not in known_fields:
            logger.warning(
                "Clave desconocida '%s' en [%s] de %s; ignorada", key, section_name, config_path
            )
            continue
        expected = type(getattr(defaults, key))
        if expected is type(None):
            expected = str  # campo `str | None` (default None): solo acepta texto
        if not _matches_type(value, expected):
            logger.warning(
                "Valor de '%s' en [%s] de %s: se esperaba %s y llegó %s; se usa el default",
                key,
                section_name,
                config_path,
                expected.__name__,
                type(value).__name__,
            )
            continue
        updates[key] = value
    return replace(defaults, **updates)


def _matches_type(value: object, expected: type) -> bool:
    """Comprueba el tipo de una override contra el default (`bool` no cuenta como `int`)."""
    if expected is int:
        return isinstance(value, int) and not isinstance(value, bool)
    return isinstance(value, expected)


_CHUNKING_RANGES: Final[dict[str, tuple[int, int]]] = {
    "max_chunk_size": (MIN_MAX_CHUNK_SIZE, MAX_MAX_CHUNK_SIZE),
    "overlap": (MIN_CHUNK_OVERLAP, MAX_CHUNK_OVERLAP),
}
"""Rangos admitidos de `[chunking]` (loader = spec F4 = ejemplo, una sola cifra)."""


def _resolve_chunking(values: dict[str, object], config_path: Path) -> ChunkingConfig:
    """Mergea `[chunking]` por tipo + rango, con guarda de pareja (warning + default).

    Mismo patrón que `_resolve_extraction`: `_merge_section` corta el tipo
    (`bool`/`float`/`str` ⇒ default con aviso, hermanas intactas) y el rango
    corta cero/negativos/enormes. Encima, la pareja exige
    `overlap < max_chunk_size` EFECTIVOS: si no se cumple se restauran AMBOS
    defaults (1536/192), sin inventar valores intermedios — determinista.
    El loader jamás lanza por esta sección.
    """
    defaults = ChunkingConfig()
    merged = _merge_section("chunking", defaults, values, config_path)
    updates: dict[str, int] = {}
    for name, (low, high) in _CHUNKING_RANGES.items():
        value = getattr(merged, name)
        if not low <= value <= high:
            logger.warning(
                "Valor de '%s' en [chunking] de %s: %s fuera de rango [%s, %s]; "
                "se usa el default %s",
                name,
                config_path,
                value,
                low,
                high,
                getattr(defaults, name),
            )
            updates[name] = getattr(defaults, name)
    effective = replace(merged, **updates) if updates else merged
    if effective.overlap >= effective.max_chunk_size:
        logger.warning(
            "Pareja [chunking] inválida en %s: overlap=%s debe ser menor que "
            "max_chunk_size=%s; se restauran ambos defaults (%s/%s)",
            config_path,
            effective.overlap,
            effective.max_chunk_size,
            defaults.max_chunk_size,
            defaults.overlap,
        )
        return defaults
    return effective


_EXTRACTION_RANGES: Final[dict[str, tuple[int, int]]] = {
    "max_file_bytes": (MIN_MAX_FILE_BYTES, MAX_MAX_FILE_BYTES),
    "max_total_chars": (MIN_MAX_TOTAL_CHARS, MAX_MAX_TOTAL_CHARS),
    "max_output_chars": (MIN_MAX_OUTPUT_CHARS, MAX_MAX_OUTPUT_CHARS),
}
"""Rangos admitidos de `[extraction]` (loader = specs = ejemplo, una sola cifra)."""


def _resolve_extraction(values: dict[str, object], config_path: Path) -> ExtractionConfig:
    """Mergea `[extraction]` y acota cada campo a su rango (warning + default si no).

    Reusa `_merge_section` para el tipo (solo `int` positivo sin `bool`; el
    resto —negativo ya lo corta el rango, cero/float/str lo corta el tipo— ⇒
    default con aviso, hermanas intactas) y añade el chequeo de rango.
    El loader jamás lanza por esta sección.
    """
    defaults = ExtractionConfig()
    merged = _merge_section("extraction", defaults, values, config_path)
    updates: dict[str, int] = {}
    for name, (low, high) in _EXTRACTION_RANGES.items():
        value = getattr(merged, name)
        if not low <= value <= high:
            logger.warning(
                "Valor de '%s' en [extraction] de %s: %s fuera de rango [%s, %s]; "
                "se usa el default %s",
                name,
                config_path,
                value,
                low,
                high,
                getattr(defaults, name),
            )
            updates[name] = getattr(defaults, name)
    return replace(merged, **updates) if updates else merged


def _resolve_embedding(values: dict[str, object], config_path: Path) -> EmbeddingConfig:
    """Mergea `[embedding]` y valida provider/model/revisión (spec, D15, ADR-020).

    Sin modelo, SHA inválido o endpoint en el id: aviso y `provider = "none"`.
    El loader nunca inventa un modelo ni un SHA (C5.5) y sigue sin lanzar.

    `device`/`env_name_api_key` se sanitizan ANTES de las salidas tempranas, con
    warning + default de campo y SIN degradar el provider: son campos
    periféricos — un `device` inválido cae a `cpu` (el RAG sigue útil) y un
    `env_name_api_key` imposible cae al nombre por defecto, conservando `api_key`
    (cuyo valor jamás se loguea; el NOMBRE `env_name_api_key` sí es logueable).
    """
    embedding = _merge_section("embedding", EmbeddingConfig(), values, config_path)
    if not _is_valid_device(embedding.device):
        logger.warning(
            "device inválido %r en [embedding] de %s; se usa el default '%s' "
            "(valores: cpu, cuda, cuda:N, mps, auto)",
            embedding.device,
            config_path,
            DEFAULT_EMBEDDING_DEVICE,
        )
        embedding = replace(embedding, device=DEFAULT_EMBEDDING_DEVICE)
    if not _is_valid_env_name_api_key(embedding.env_name_api_key):
        logger.warning(
            "env_name_api_key inválido %r en [embedding] de %s; se usa el default '%s'",
            embedding.env_name_api_key,
            config_path,
            DEFAULT_ENV_NAME_API_KEY,
        )
        embedding = replace(embedding, env_name_api_key=DEFAULT_ENV_NAME_API_KEY)
    if not embedding.model:
        logger.warning(
            "model vacío en [embedding] de %s; sin modelo por defecto, proveedor 'none'",
            config_path,
        )
        return replace(embedding, provider="none")
    if embedding.provider not in EMBEDDING_PROVIDERS:
        logger.warning(
            "provider inválido '%s' en [embedding] de %s; se usa el default '%s' (valores: %s)",
            embedding.provider,
            config_path,
            DEFAULT_EMBEDDING_PROVIDER,
            ", ".join(EMBEDDING_PROVIDERS),
        )
        return replace(embedding, provider=DEFAULT_EMBEDDING_PROVIDER)
    if embedding.provider == "litellm" and (
        "://" in embedding.model or "http" in embedding.model or "@" in embedding.model
    ):
        # Un `model` con componente de endpoint haría que LiteLLM embediera el
        # texto del usuario hacia ESA URL — exfiltración por config; se descarta
        # el valor y se degrada, sin sustituirlo por ningún otro modelo.
        logger.warning(
            "model con componente de endpoint (://, http o @) en [embedding] de %s con "
            "provider='litellm'; proveedor 'none', modelo descartado",
            config_path,
        )
        return replace(embedding, model="", provider="none")
    # Minor corrector: estos campos solo aplican a `litellm` — fuera de ahí se
    # ignoran con aviso, sin perder el embedder local/none por una base muerta.
    if (
        embedding.provider == "litellm"
        and embedding.api_base is not None
        and not _is_valid_api_base(embedding.api_base)
    ):
        # F1.1: base malformada ⇒ aviso y degradado `none`; jamás se construye
        # una op con esa base (política del loader: nunca lanzar).
        logger.warning(
            "api_base inválido en [embedding] de %s; proveedor 'none' (base descartada)",
            config_path,
        )
        return replace(embedding, provider="none")
    if (
        embedding.provider == "litellm"
        and embedding.api_version is not None
        and not _is_valid_api_version(embedding.api_version)
    ):
        logger.warning(
            "api_version inválido en [embedding] de %s; proveedor 'none' (versión descartada)",
            config_path,
        )
        return replace(embedding, provider="none")
    if embedding.provider != "litellm":
        if embedding.api_base is not None and not _is_valid_api_base(embedding.api_base):
            logger.warning(
                "api_base inválido en [embedding] de %s ignorado (provider != 'litellm')",
                config_path,
            )
        if embedding.api_version is not None and not _is_valid_api_version(embedding.api_version):
            logger.warning(
                "api_version inválido en [embedding] de %s ignorado (provider != 'litellm')",
                config_path,
            )
    if embedding.provider != "litellm" and not is_sha40(embedding.revision):
        # `revision` vacía o branch/tag ⇒ el read path nunca resolvería un repo
        # mutable (ADR-020 §4.5). Se conserva el valor declarado, sin SHA inventado.
        logger.warning(
            "revision no-SHA en [embedding] de %s; proveedor 'none' (sin SHA por defecto)",
            config_path,
        )
        return replace(embedding, provider="none")
    return embedding
