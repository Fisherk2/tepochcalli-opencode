"""CLI mínimo del flow (T12, D24): `refresh` + `embed-check`.

Lo invoca el wizard Rust vía `CommandRunner` con el python del vault
(`<vault>/.tepochcalli/venv/bin/python -m tepochcalli_flow …`, cwd = vault) y
`HF_HOME`/`SENTENCE_TRANSFORMERS_HOME` apuntando a `.tepochcalli/models/`.
Toda la salida de contrato va a stdout como UNA línea JSON (el wizard la
parsea); los errores inesperados van a stderr con código distinto de cero.

* `refresh`: un ciclo Δ (`app.refresh_blocking`, el mismo entrypoint que el
  MCP `index_refresh`) e imprime `{scanned, indexed, skipped, elapsed_ms}`.
* `embed-check --model <id>`: descarga el modelo con la ruta del flow
  (`config.apply_model_cache_env` + `SentenceTransformer`), incrusta la frase
  de control e imprime `{ok, model, dims, rss_peak_bytes}` o `{ok: false,
  error_code}`. El RSS pico se mide EN ESTE PROCESO (D25). El flag opcional
  `--trust-remote-code` solo se activa tras consentimiento explícito del wizard;
  no hay activación automática ni en modo no-interactivo.
* `probe-custom-code --model <id> --revision <sha>`: SOLO metadata de HF (tag
  `custom_code`, `auto_map` de `config.json` y rutas `.py` del tree); nunca
  descarga pesos ni importa el modelo. Imprime una línea JSON con el veredicto.
"""

from __future__ import annotations

import argparse
import json
import os
import sys
import tempfile
from dataclasses import replace
from pathlib import Path
from typing import TYPE_CHECKING, Final

from .config import is_sha40

if TYPE_CHECKING:
    from sentence_transformers import SentenceTransformer

CONTROL_PHRASE: Final = "tepochcalli embedding check"
"""Frase de control del gate (AC T12/T11: literal congelado del contrato)."""

ERROR_MODEL_INVALID: Final = "E_MODEL_INVALID"
"""Código del portero: el repo no es un modelo de embeddings (plan §5.4)."""

ERROR_MODEL_DOWNLOAD_FAILED: Final = "E_MODEL_DOWNLOAD_FAILED"
"""Fallo de red/descarga del snapshot; el código viaja al panel del wizard."""

ERROR_MODEL_LOAD_FAILED: Final = "E_MODEL_LOAD_FAILED"
"""Fallo de carga/dispositivo; también el fallback de causa desconocida."""

SHA40_DETAIL: Final = "revision must be a 40-hex commit SHA, never a branch or tag"
"""Detalle canónico del rechazo de un `revision` que no es SHA40 (ADR-020 §4.5)."""

# Heurística acotada, no una taxonomía de HF/transformers: basta con los nombres
# de las excepciones de descarga (huggingface_hub 1.33.0, verificado en su doc)
# y marcadores estables de «repo que no es de embeddings».
_DOWNLOAD_ERROR_NAMES: Final = frozenset(
    {
        "HfHubHTTPError",
        "EntryNotFoundError",
        "LocalEntryNotFoundError",
        "RemoteEntryNotFoundError",
        "OfflineModeIsEnabled",
        "HTTPError",
        "URLError",
        "ConnectError",
        "ConnectTimeout",
        "ReadTimeout",
        "TimeoutException",
    }
)
_NOT_EMBEDDING_MARKERS: Final = (
    "not a sentence-transformers",
    "no sentence-transformers model found",
    "not an embedding model",
)


def classify_hub_error(exc: Exception) -> str:
    """Clasifica la causa (embed gate y sondeo) en un único punto (sin importar HF).

    Solo mira nombres de clase y marcadores de texto: red antes que identidad
    (un error HTTP puede nombrar el modelo), y carga como fallback seguro para
    que una causa desconocida nunca se disfrace de `E_MODEL_INVALID`.
    """
    names = {base.__name__ for base in type(exc).__mro__}
    if _DOWNLOAD_ERROR_NAMES.intersection(names):
        return ERROR_MODEL_DOWNLOAD_FAILED
    detail = str(exc).lower()
    if any(marker in detail for marker in _NOT_EMBEDDING_MARKERS):
        return ERROR_MODEL_INVALID
    return ERROR_MODEL_LOAD_FAILED


def _revision_rejection(revision: str | None) -> dict[str, str] | None:
    """Payload del rechazo si `revision` no es SHA40; `None` si se acepta.

    Guarda del borde de CLI (ADR-020 §4.5), compartida por `embed-check` y
    `probe-custom-code`: un `--revision` no-SHA se rechaza ANTES de tocar la red.
    `None` (revisión heredada) se acepta.
    """
    if revision is None or is_sha40(revision):
        return None
    return {"detail": SHA40_DETAIL}


class EmbedCheckError(Exception):
    """El embed-check no pudo medirse (plataforma sin `resource`, etc.)."""


def run_refresh() -> dict[str, int]:
    """Un ciclo Δ sobre el vault y su `RefreshReport` como dict (costura de test).

    Import perezoso de `app` (arrastra `cocoindex`): el import del CLI y su
    `--help` no pagan el arranque del motor. La raíz del vault sale de
    `TEPOCHCALLI_VAULT_ROOT` si está (tests, MCP) o del cwd (el wizard lo fija
    como cwd al invocar).
    """
    from .app import VAULT_ROOT_ENV, refresh_blocking

    os.environ.setdefault(VAULT_ROOT_ENV, str(Path.cwd()))
    report = refresh_blocking()
    return {
        "scanned": report.scanned,
        "indexed": report.indexed,
        "skipped": report.skipped,
        "elapsed_ms": report.elapsed_ms,
    }


def build_embedder_for_model(
    model: str,
    revision: str | None = None,
    *,
    trust_remote_code: bool = False,
    device: str | None = None,
) -> SentenceTransformer:
    """Materializa el snapshot de `model@revision` y lo carga desde el path estable.

    Es la MISMA materialización del write path (`model_store.ensure_local_model`):
    `<models>/<slug>@<sha>/` con `revision` pineada. El `embed-check` del wizard
    (F6) usa esta función; el read path nunca descarga. Sin `revision`, se
    hereda la del vault: debe venir declarada en el TOML como SHA de 40 hex.
    `trust_remote_code` llega SOLO del flag explícito tras consentimiento Rust.
    """
    from sentence_transformers import SentenceTransformer

    # S2: la raíz sale de `config` (sin motor), NO de `.app` — importar `app`
    # arrastra cocoindex + conector lancedb al arranque del gate en frío.
    from .config import load_config, resolve_vault_root
    from .model_store import ensure_local_model

    config = load_config(resolve_vault_root())
    config.apply_model_cache_env()
    candidate = replace(
        config,
        embedding=replace(
            config.embedding,
            model=model,
            revision=revision or config.embedding.revision,
            trust_remote_code=trust_remote_code,
        ),
    )
    # El consentimiento por corrida gobierna la descarga y la carga; el TOML
    # (`config.embedding.trust_remote_code`) NO autoriza descargar (ADR-020 §4.4).
    # `device=` es el persistido (ADR-026): si la rueda instalada no soporta
    # el device, el error de carga sube como fallo del gate — sin fallback.
    return SentenceTransformer(
        str(ensure_local_model(candidate, trust_remote_code=trust_remote_code)),
        trust_remote_code=trust_remote_code,
        device=device,
    )


def rss_peak_bytes() -> int:
    """RSS pico del proceso actual, normalizado a BYTES (OM-6).

    `resource.getrusage(RUSAGE_SELF).ru_maxrss` informa kilobytes en Linux y
    bytes en macOS: la rama de plataforma es el contrato, no un detalle.
    """
    try:
        import resource
    except ImportError as exc:
        raise EmbedCheckError(
            "medición de RSS no disponible en esta plataforma (se exige POSIX)"
        ) from exc
    peak = int(resource.getrusage(resource.RUSAGE_SELF).ru_maxrss)
    if sys.platform == "darwin":
        return peak
    return peak * 1024


def cmd_embed_check(
    model: str,
    revision: str | None = None,
    *,
    trust_remote_code: bool = False,
    device: str | None = None,
) -> dict[str, object]:
    """Ejecuta `embed-check` para `model` y devuelve el veredicto JSON.

    Materializa `<models>/<slug>@<revision>/` (una sola función,
    `model_store.ensure_local_model`) y valida con la frase de control. Un
    único seam (`classify_hub_error`) separa tres causas con heurística
    acotada: tags no-embedding (`E_MODEL_INVALID`), red/descarga
    (`E_MODEL_DOWNLOAD_FAILED`) y carga/dispositivo (`E_MODEL_LOAD_FAILED`,
    código de fallback). El `detail` real se conserva (≤300 chars).
    """
    rejection = _revision_rejection(revision)
    if rejection is not None:
        return {"ok": False, "model": model, "error_code": ERROR_MODEL_INVALID, **rejection}
    try:
        vector = build_embedder_for_model(
            model, revision, trust_remote_code=trust_remote_code, device=device
        ).encode(CONTROL_PHRASE)
        return {
            "ok": True,
            "model": model,
            "dims": len(vector),
            "rss_peak_bytes": rss_peak_bytes(),
        }
    except Exception as exc:
        return {
            "ok": False,
            "model": model,
            "error_code": classify_hub_error(exc),
            "detail": str(exc)[:300],
        }


def _probe_hub_metadata(
    repo_id: str, revision: str
) -> tuple[frozenset[str], dict[str, object], list[str]]:
    """Tag HF + `auto_map` del config.json + rutas `.py` del tree, SIN pesos.

    APIs verificadas en `huggingface_hub 1.33.0`:
    https://github.com/huggingface/huggingface_hub/blob/v1.33.0/docs/source/en/package_reference/hf_api.md
    (`HfApi.model_info`, `HfApi.list_repo_tree`) y el guide de descarga para
    `hf_hub_download` de UN solo fichero (`config.json`). Nunca se llama a
    `snapshot_download` ni se importa el modelo. La descarga del manifiesto va a
    un caché TEMPORAL fuera del vault (ADR-017: nada fuera del vault, ni en
    `~/.cache`), y el tree se lista con `model_store.hub_tree_paths`.
    """
    from huggingface_hub import HfApi, hf_hub_download

    from .model_store import hub_tree_paths

    api = HfApi()
    info = api.model_info(repo_id, revision=revision)
    tags = frozenset(info.tags or ())
    # Un único fichero de metadata, en un caché temporal: jamás los pesos.
    with tempfile.TemporaryDirectory() as hub_cache:
        config_path = hf_hub_download(
            repo_id, filename="config.json", revision=revision, cache_dir=hub_cache
        )
        raw = json.loads(Path(config_path).read_text(encoding="utf-8"))
    config: dict[str, object] = raw if isinstance(raw, dict) else {}
    py_files = hub_tree_paths(repo_id, revision, suffix=".py")
    return tags, config, py_files


def cmd_probe_custom_code(repo_id: str, revision: str) -> dict[str, object]:
    """Veredicto de código remoto del repo pineado, sin descargar pesos ni importarlo."""
    rejection = _revision_rejection(revision)
    if rejection is not None:
        return {"ok": False, "error": ERROR_MODEL_INVALID, **rejection}
    try:
        tags, config, py_files = _probe_hub_metadata(repo_id, revision)
        return {
            "ok": True,
            "custom_code": "custom_code" in tags or bool(config.get("auto_map")),
            "py_files": py_files,
            "repo": repo_id,
            "revision": revision,
        }
    except Exception as exc:  # noqa: BLE001 — el detalle viaja por el canal canónico
        return {
            "ok": False,
            "error": classify_hub_error(exc),
            "detail": str(exc)[:300],
        }


def main(argv: list[str] | None = None) -> int:
    """Entrypoint: parsea el subcomando, imprime su JSON en stdout, devuelve el exit."""
    parser = argparse.ArgumentParser(
        prog="python -m tepochcalli_flow",
        description="CLI mínimo del flow: refresh + embed-check + probe-custom-code.",
    )
    sub = parser.add_subparsers(dest="command", required=True)
    sub.add_parser("refresh", help="indexa el vault e imprime el RefreshReport en JSON")
    embed = sub.add_parser("embed-check", help="gate test-embed: frase de control + RSS pico")
    embed.add_argument("--model", required=True, help="id del modelo de HuggingFace")
    embed.add_argument(
        "--revision",
        default=None,
        help="SHA de la revisión HF (40 hex; debe venir de tepochcalli.toml)",
    )
    embed.add_argument(
        "--trust-remote-code",
        action="store_true",
        help="solo tras consentimiento informado explícito del usuario en el wizard",
    )
    embed.add_argument(
        "--device",
        default=None,
        help="device persistido a cargar (ADR-026); sin él, detección de la librería",
    )
    probe = sub.add_parser(
        "probe-custom-code", help="consulta tag/auto_map/.py del repo sin descargar pesos"
    )
    probe.add_argument("--model", required=True, help="id del modelo de HuggingFace")
    probe.add_argument("--revision", required=True, help="SHA de 40 hex del commit")
    args = parser.parse_args(argv)
    payload: object
    try:
        if args.command == "refresh":
            payload = run_refresh()
        elif args.command == "probe-custom-code":
            payload = cmd_probe_custom_code(args.model, args.revision)
        else:
            payload = cmd_embed_check(
                args.model,
                args.revision,
                trust_remote_code=args.trust_remote_code,
                device=args.device,
            )
    except Exception as exc:  # noqa: BLE001 — el traceback íntegro va a stderr, nunca al JSON
        print(f"tepochcalli_flow {args.command}: {exc!r}", file=sys.stderr)
        return 1
    json.dump(payload, sys.stdout)
    sys.stdout.write("\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
