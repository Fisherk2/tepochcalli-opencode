"""T4: handler `rag_status` — 4 bloques congelados, health accionable y <250 tokens (plan §6).

Fuentes de verdad:

* tasks/plan.md §6 T4 AC + tasks/todo.md T4.
* specs/spec-mcp-server.md §Tool `rag_status` — los DOS ejemplos JSON son la
  referencia literal del shape; §Presupuesto de tokens (<250 por construcción
  desde [ADR-030](../../../../docs/adr/adr-030-techo-rag-status-extraction.md),
  Accepted 2026-12-17: `config.extraction` añade 26 tokens medidos; el techo
  220 de [ADR-025](../../../../docs/adr/adr-025-techo-rag-status-220.md) queda
  sustituido en ese punto).
* ADR-007/D7.3 — `reason` exclusivamente de la taxonomía `E_*`; ante cualquier
  `E_*` el agente llama esta tool y reporta el `fix_hint` exacto.

Decisiones de contrato (iguales en el docstring del handler y en la
descripción de la tool, que es lo que el agente lee):

* `mode`: `litellm` ⇒ `api`, `local` ⇒ `local`; `none` solo con un `Config`
  construido a mano — el loader real no lo admite hasta T6/D15. La fuente es
  `embedder.mode`, la MISMA de la que deriva `is_available` (costura de T3).
* `provider`: `null` en `local` y `none` (ejemplos LITERALES de la spec); en
  `api` = `config.embedding.provider` (hoy solo puede ser `litellm`: lo único
  que la config D11 puede nombrar).
* `dims`: `null` — sin modelo default (ADR-020/C5.5) la tool no conoce dims
  de ningún embedder sin cargarlo ni preguntar a la red; el shape se conserva.
* `model_matches_config` = `models ⊆ {config.model}`: ÍNDICE VACÍO ⇒ true
  (ejemplo literal de la spec: `rows: 0` con `matches: true`); con filas ⇒
  todas del modelo esperado — equivalente al `==` del AC en el único caso no
  vacío.
* `config.valid` = **el toml se pudo leer y parsear**; `false` SOLO si existe
  y está malformado/ilegible; AUSENTE ⇒ `true` (fichero opcional, defaults
  canónicos — «existe» por sí solo no significa nada, por eso no es un
  chequeo de existencia: el loader nunca falla).
* `health`: `none` ⇒ `degraded`+`E_NO_EMBEDDER` (precedencia) ⇒ mismatch ⇒
  `degraded`+`E_MODEL_MISMATCH` ⇒ si no `ok`/`null`/`null`. `reason` solo
  admite `E_*`, así que un índice VACÍO con embedder sano es `ok` (ningún
  `E_*` aplica). `config.valid` no degrada la salud: es informativo.
"""

from __future__ import annotations

import asyncio
import json
import logging
from pathlib import Path

import pytest
from tepochcalli_flow.config import (
    CONFIG_RELPATH,
    Config,
    EmbeddingConfig,
    ExtractionConfig,
    load_config,
)
from tepochcalli_mcp import budget, embedder, errors
from tepochcalli_mcp.diagnostics import Problem
from tepochcalli_mcp.tools import json_result
from tepochcalli_mcp.tools import rag_status as status_handler

SAMPLE_MODEL = "paraphrase-multilingual-MiniLM-L12-v2"
"""Modelo de muestra declarado por la fixture, NO un default del producto."""

SANE_META: status_handler.IndexMeta = {
    "rows": 5,
    "models": {SAMPLE_MODEL},
    "last_refresh": "2026-10-21T14:32:10+00:00",
    "db_size_bytes": 18_400_000,
}


def _config(
    *,
    provider: str = "local",
    model: str = SAMPLE_MODEL,
    trust_remote_code: bool = False,
    extraction: ExtractionConfig | None = None,
    api_base: str | None = None,
    last_probe_dims: int = 0,
    last_probe_latency_ms: int = 0,
) -> Config:
    """Config construida a mano — el loader real no puede expresar `none` (D15/T6)."""
    return Config(
        models_dir=Path("/vault/.tepochcalli/models"),
        embedding=EmbeddingConfig(
            provider=provider,
            model=model,
            trust_remote_code=trust_remote_code,
            api_base=api_base,
            last_probe_dims=last_probe_dims,
            last_probe_latency_ms=last_probe_latency_ms,
        ),
        extraction=extraction if extraction is not None else ExtractionConfig(),
    )


def _call(
    *,
    config: Config | None = None,
    meta: status_handler.IndexMeta | None = None,
    config_valid: bool = True,
    meta_error: Exception | None = None,
    last_refresh_roots: tuple[str, ...] = (),
    available_roots: tuple[str, ...] = ("00-resources",),
    configured_roots: tuple[str, ...] = ("00-resources",),
    problems: tuple[Problem, ...] = (),
    unknown_env: tuple[str, ...] = (),
    conversion_in_progress: bool = False,
) -> dict[str, object]:
    """Invoca el handler en su propio loop con seams de doble (cada test, aislado)."""
    resolved = config if config is not None else _config()
    resolved_meta = meta if meta is not None else SANE_META

    async def _meta_seam() -> status_handler.IndexMeta:
        if meta_error is not None:
            raise meta_error
        return resolved_meta

    return asyncio.run(
        status_handler.rag_status(
            config_factory=lambda: resolved,
            vault_root=lambda: Path("/vault"),
            index_meta=_meta_seam,
            config_valid=lambda: config_valid,
            last_refresh_roots=lambda: last_refresh_roots,
            available_roots=lambda: available_roots,
            configured_roots=lambda: configured_roots,
            problems=lambda: problems,
            unknown_env=lambda: unknown_env,
            conversion_in_progress=lambda: conversion_in_progress,
        )
    )


# --- shape congelado: 4 bloques, orden exacto --------------------------------------


def test_four_blocks_with_exact_key_order_inside_each_block() -> None:
    """Shape literal de spec §rag_status: 4 bloques y orden de claves por bloque."""
    payload = _call()

    assert list(payload) == ["embedder", "index", "config", "health"]
    assert list(payload["embedder"]) == [  # type: ignore[arg-type]
        "mode",
        "model",
        "dims",
        "provider",
        "trust_remote_code",
    ]
    assert list(payload["index"]) == [
        "rows",
        "model_matches_config",
        "last_refresh",
        "db_size_bytes",
        "last_refresh_roots",
        "available_roots",
        "configured_roots",
    ]
    assert list(payload["config"]) == [
        "path",
        "model_dir",
        "valid",
        "problems",
        "unknown_env",
        "extraction",
    ]
    assert list(payload["health"]) == ["state", "reason", "fix_hint"]


def test_sane_install_reports_ok_with_the_spec_values() -> None:
    """Instalación sana (ejemplo 1 de la spec): ok/null/null + bloque index derivado."""
    payload = _call()

    embedder = payload["embedder"]
    assert embedder["mode"] == "local"  # type: ignore[index]
    assert embedder["model"] == SAMPLE_MODEL
    assert embedder["dims"] is None  # sin default, la tool no conoce dims
    assert embedder["provider"] is None  # ej. literal: local ⇒ provider null
    assert embedder["trust_remote_code"] is False  # constancia, no autorización
    index = payload["index"]
    assert index["rows"] == 5
    assert index["model_matches_config"] is True
    assert index["last_refresh"] == SANE_META["last_refresh"]  # derivado, passthrough
    assert index["db_size_bytes"] == 18_400_000
    health = payload["health"]
    assert health == {"state": "ok", "reason": None, "fix_hint": None}


def test_index_reports_the_session_roots_and_the_available_roots() -> None:
    """AC (e)/(j): `last_refresh_roots` de la sesión y `available_roots` del vault (D67).

    Beta.15: `configured_roots` (aditivo) ecoa el conjunto de `INDEXER_DIR`
    aunque difiera del inventario `available_roots` — ambos conviven.
    """
    payload = _call(
        last_refresh_roots=("materiales", "documentos"),
        available_roots=("00-resources", "documentos", "materiales"),
        configured_roots=("materiales", "documentos"),
    )

    index = payload["index"]
    assert index["last_refresh_roots"] == ["materiales", "documentos"]  # type: ignore[index]
    assert index["available_roots"] == ["00-resources", "documentos", "materiales"]  # type: ignore[index]
    assert index["configured_roots"] == ["materiales", "documentos"]  # type: ignore[index]


def test_index_roots_are_empty_before_any_refresh() -> None:
    """Sin refresh en la sesión ⇒ `last_refresh_roots: []` (en memoria, no persistido)."""
    payload = _call(last_refresh_roots=())

    assert payload["index"]["last_refresh_roots"] == []  # type: ignore[index]


def test_config_path_is_the_relative_toml_literal() -> None:
    """`config.path` relativo POR CONSTRUCCIÓN — el literal exacto de la spec."""
    payload = _call()

    config_block = payload["config"]
    assert config_block == {
        "path": ".tepochcalli/tepochcalli.toml",
        "model_dir": ".tepochcalli/models",
        "valid": True,
        "problems": [],
        "unknown_env": [],
        "extraction": {
            "max_file_bytes": 104_857_600,
            "max_total_chars": 20_000_000,
            "max_output_chars": 10_000_000,
        },
    }


def _write_toml(tmp_path: Path, text: str) -> None:
    """Escribe el `tepochcalli.toml` de la fixture bajo el vault temporal."""
    path = tmp_path / CONFIG_RELPATH
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


def test_extraction_reports_engine_defaults_when_section_absent(tmp_path: Path) -> None:
    """Sin `[extraction]`: el wire lleva los defaults efectivos del motor, último en `config`."""
    payload = _call(config=load_config(tmp_path))

    config_block = payload["config"]
    assert config_block["extraction"] == {  # type: ignore[index]
        "max_file_bytes": 104_857_600,
        "max_total_chars": 20_000_000,
        "max_output_chars": 10_000_000,
    }
    assert list(config_block)[-1] == "extraction"  # type: ignore[arg-type]


def test_extraction_valid_override_via_load_config_is_echoed_exactly(tmp_path: Path) -> None:
    """Override válido en el TOML ⇒ el wire ecoa los enteros efectivos (post-sanitización)."""
    _write_toml(
        tmp_path,
        "[extraction]\n"
        "max_file_bytes = 209715200\n"
        "max_total_chars = 30000000\n"
        "max_output_chars = 15000000\n",
    )

    payload = _call(config=load_config(tmp_path))

    assert payload["config"]["extraction"] == {  # type: ignore[index]
        "max_file_bytes": 209_715_200,
        "max_total_chars": 30_000_000,
        "max_output_chars": 15_000_000,
    }


def test_extraction_invalid_override_falls_back_in_log_only(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """`max_total_chars = -1` ⇒ default del campo + warning en LOG; `problems` sigue `[]`.

    Limitación vigente y declarada (ADR-030): los warnings del loader de
    `[extraction]` NO se superficializan en `config.problems[]` — solo viven
    en el log — así que `valid` permanece `true` y `problems` vacío.
    """
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    _write_toml(tmp_path, "[extraction]\nmax_total_chars = -1\n")

    config = load_config(tmp_path)  # el loader jamás lanza por esta sección
    payload = _call(config=config)

    assert payload["config"]["extraction"]["max_total_chars"] == 20_000_000  # type: ignore[index]
    assert payload["config"]["valid"] is True  # type: ignore[index]
    assert payload["config"]["problems"] == []  # type: ignore[index]
    assert any("max_total_chars" in record.message for record in caplog.records), (
        "warning en log que nombra el campo rechazado"
    )


def test_config_problems_flip_valid_false_and_are_listed_verbatim() -> None:
    """Un `INDEXER_DIR` malo ⇒ `valid: false` y el mensaje en `problems` (diagnóstico)."""
    message = "INDEXER_DIR: 'documentos' no existe (¿'documentos'?)"
    payload = _call(problems=(Problem(message, blocking=True),), unknown_env=("INDEXER_DRI",))

    config_block = payload["config"]
    assert config_block["valid"] is False  # type: ignore[index]
    assert config_block["problems"] == [message]  # type: ignore[index]
    assert config_block["unknown_env"] == ["INDEXER_DRI"]  # type: ignore[index]
    assert payload["health"]["state"] == "ok"  # type: ignore[index]


def test_accepted_model_dir_warning_keeps_valid_true() -> None:
    """Un AVISO de ruta aceptada no invalida: `valid: true` con el mensaje en `problems`."""
    message = "MODEL_DIR: 'mis-modelos' fuera de .tepochcalli/ (se usa igual)"
    payload = _call(problems=(Problem(message, blocking=False),))

    assert payload["config"]["valid"] is True  # type: ignore[index]
    assert payload["config"]["problems"] == [message]  # type: ignore[index]


def test_advisory_severity_is_structural_not_a_text_suffix() -> None:
    """`valid` depende de `Problem.blocking`, no del texto: reescribirlo no lo cambia."""
    message = "cualquier texto nuevo sin el sufijo histórico"
    payload = _call(problems=(Problem(message, blocking=False),))

    assert payload["config"]["valid"] is True  # type: ignore[index]
    assert payload["config"]["problems"] == [message]  # type: ignore[index]


def test_empty_index_is_ok_with_null_last_refresh() -> None:
    """Índice vacío + embedder sano ⇒ `ok` (ningún `E_*` aplica) y `last_refresh: null`."""
    payload = _call(meta={"rows": 0, "models": set(), "last_refresh": None, "db_size_bytes": 0})

    index = payload["index"]
    assert index["rows"] == 0
    assert index["model_matches_config"] is True, "vacío ⇒ true (ej. literal de la spec)"
    assert index["last_refresh"] is None
    assert index["db_size_bytes"] == 0
    assert payload["health"] == {"state": "ok", "reason": None, "fix_hint": None}


# --- los 3 estados del AC (sano / sin embedder / modelo distinto) ---------------------


def test_no_embedder_state_is_degraded_with_the_exact_fix_hint() -> None:
    """Modo `none` ⇒ `degraded` + `E_NO_EMBEDDER` + fix_hint literal de la spec.

    Se demuestra con un `Config` construido a mano (la costura): el loader de
    `flow/config.py` — VEDADO hasta T6/D15 — aún no puede expresar `none`.
    """
    payload = _call(config=_config(provider="none"))

    assert payload["embedder"] == {
        "mode": "none",
        "model": None,
        "dims": None,
        "provider": None,
        "trust_remote_code": False,
    }  # ej. literal 2 de la spec + campo aditivo
    assert payload["health"] == {
        "state": "degraded",
        "reason": "E_NO_EMBEDDER",
        "fix_hint": "Ejecuta `uvx tepochcalli config embedder` y luego `index_refresh()`",
    }


def test_model_mismatch_state_is_degraded_with_legacy_fix_hint() -> None:
    """Filas de OTRO modelo ⇒ `degraded` + `E_MODEL_MISMATCH`, sin cruzar dims."""
    meta: status_handler.IndexMeta = {
        "rows": 3,
        "models": {"modelo-viejo"},
        "last_refresh": "2026-10-21T14:32:10+00:00",
        "db_size_bytes": 4096,
    }

    payload = _call(meta=meta)

    assert payload["index"]["model_matches_config"] is False  # type: ignore[index]
    health = payload["health"]
    assert health["state"] == "degraded"  # type: ignore[index]
    assert health["reason"] == "E_MODEL_MISMATCH"  # type: ignore[index]
    assert health["fix_hint"] == errors.FIX_MODEL_MISMATCH  # type: ignore[index]


def test_no_embedder_takes_precedence_over_model_mismatch() -> None:
    """Precedencia: sin embedder, el `E_*` del provider gana aunque el índice esté stale."""
    meta: status_handler.IndexMeta = {
        "rows": 3,
        "models": {"modelo-viejo"},
        "last_refresh": None,
        "db_size_bytes": 0,
    }

    payload = _call(config=_config(provider="none"), meta=meta)

    assert payload["health"]["reason"] == "E_NO_EMBEDDER"  # type: ignore[index]


def test_config_valid_false_is_informational_and_never_degrades_health() -> None:
    """`valid: false` (toml malformado) NO degrada la salud: ningún `E_*` lo cubre."""
    payload = _call(config_valid=False)

    assert payload["config"]["valid"] is False
    assert payload["health"]["state"] == "ok"  # type: ignore[index]


# --- mapeo mode/provider/dims (la fuente de T3 y de esta tool) -------------------------


def test_mode_maps_loader_values_to_the_d7_3_vocabulary() -> None:
    """`litellm` ⇒ `api`; `local` ⇒ `local`; `none` (Config a mano) ⇒ `none`.

    La fuente ÚNICA es `embedder.mode` — de ella deriva `is_available` (la
    costura de precedencia de T3), así que ambas tools leen el mismo hecho.
    """
    assert embedder.mode(_config()) == "local"
    assert embedder.mode(_config(provider="litellm")) == "api"
    assert embedder.mode(_config(provider="none")) == "none"


def test_provider_is_null_except_in_api_mode_where_it_names_the_config_key() -> None:
    """spec: `null` en local/none; en api, la clave que la config puede nombrar."""
    assert status_handler._provider_of("local", _config()) is None
    assert status_handler._provider_of("none", _config(provider="none")) is None
    assert status_handler._provider_of("api", _config(provider="litellm")) == "litellm"


def test_dims_are_never_invented() -> None:
    """C5.5: sin modelo default, el bloque `embedder` reporta `dims: null` en todo modo."""
    for provider in ("local", "litellm", "none"):
        embedder_block = _call(config=_config(provider=provider))["embedder"]
        assert embedder_block["dims"] is None  # type: ignore[index]


def test_trust_remote_code_is_additive_and_read_from_config() -> None:
    """El campo es aditivo: `dims` sigue null y ninguna clave anterior se mueve."""
    payload = _call(config=_config(trust_remote_code=True))

    embedder_block = payload["embedder"]
    assert embedder_block["trust_remote_code"] is True
    assert embedder_block["dims"] is None
    assert list(embedder_block) == ["mode", "model", "dims", "provider", "trust_remote_code"]  # type: ignore[arg-type]


# --- presupuesto: <250 tokens (D7.3: barata por diseño; ADR-030) -----------------------


def test_payload_stays_under_250_tokens_in_every_state() -> None:
    """Los estados por debajo del techo de §Presupuesto (alias: `..._220_...`, `..._200_...`).

    [ADR-030](../../../../docs/adr/adr-030-techo-rag-status-extraction.md) (Accepted
    2026-12-17): `config.extraction` añade 26 tokens medidos y el estado
    diagnóstico corregido (con `Problem` reales) mide 240 con el fragmento —
    el techo 220 de ADR-025 ya no cabe. Medición Paso 0 (estimador real):
    sano 192 · none 203 · mismatch 215 · 3 raíces 217 · diagnóstico 240.
    """
    for payload in (
        _call(),
        _call(config=_config(provider="none")),
        _call(
            meta={"rows": 3, "models": {"modelo-viejo"}, "last_refresh": None, "db_size_bytes": 0}
        ),
        # T8: tres raíces en ambos arrays siguen bajo el techo (sin recorte).
        # Beta.15: `configured_roots` con tres raíces también cabe (<250).
        _call(
            last_refresh_roots=("00-resources", "documentos", "materiales"),
            available_roots=("00-resources", "documentos", "materiales"),
            configured_roots=("00-resources", "documentos", "materiales"),
        ),
        # Diagnóstico: 3 problemas (el tope) + 3 variables desconocidas siguen bajo el techo.
        # `Problem` REALES: pasar `str` hacía `AttributeError` → INTERNAL y el
        # pin medía el error (57 tokens), no el diagnóstico (214 sin fragmento).
        _call(
            problems=(
                Problem("INDEXER_DIR: 'documentos' no existe (¿'documentos'?)"),
                Problem("INDEXER_DIR: fuera del vault: '/etc'"),
                Problem("TEPOCHCALLI_TOP_K: 'cinco' fuera de [1,20]"),
            ),
            unknown_env=("INDEXER_DRI", "TEPOCHALLI_ROOT", "TEPOCHALLI_TOPX"),
        ),
        # Override de `[extraction]` (9/8/8 dígitos): mismo coste que los defaults.
        _call(
            config=_config(
                extraction=ExtractionConfig(
                    max_file_bytes=209_715_200,
                    max_total_chars=30_000_000,
                    max_output_chars=15_000_000,
                )
            )
        ),
        # Beta.17 con extraction: host + último probe + conversión en curso, todo presente.
        _call(
            config=_config(
                provider="litellm",
                model="modelo-api",
                api_base="https://opencode.ai/inference/go/openai/v1",
                last_probe_dims=1024,
                last_probe_latency_ms=250,
            ),
            meta={
                "rows": 5,
                "models": {"modelo-api"},
                "last_refresh": "2026-10-21T14:32:10+00:00",
                "db_size_bytes": 18_400_000,
            },
            conversion_in_progress=True,
        ),
    ):
        cost = budget.estimate_tokens(json.dumps(payload, ensure_ascii=False))
        assert cost < budget.RAG_STATUS_TOKEN_CEILING, cost


# --- la guarda compartida (G1) cubre también este handler --------------------------------


def test_unexpected_index_failure_is_canonical_internal() -> None:
    """Un fallo ≠ ValueError del seam de índice ⇒ `INTERNAL` canónico con `is_error`."""
    payload = _call(meta_error=OSError("tabla corrupta con detalle privado"))

    result = json_result(payload)
    assert result.is_error is True
    error = json.loads(result.content[0].text)["error"]
    assert list(error) == ["code", "message", "details"]
    assert error["code"] == "INTERNAL"
    assert "detalle privado" not in error["message"]
