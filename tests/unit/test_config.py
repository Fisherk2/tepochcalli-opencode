"""Tests del config loader del flow (Phase 1, T3) — escrito en rojo antes del módulo.

Fuentes de verdad de claves y defaults:

* specs/spec-embeddings.md §"Estructura de `tepochcalli.toml` (config/)" (D11):
  MiniLM / 1536 bytes / 192 bytes / top_k 5 y la alternativa litellm comentada.
* specs/spec-rag-engine.md §Embeddings — E1: `[embedding] device`, default "cpu".
* ADR-006: 384 dims para el modelo default (constante, no es clave TOML).
"""

from __future__ import annotations

import logging
import os
import tomllib
from pathlib import Path

import pytest
from tepochcalli_flow import config as flow_config

CONFIG_RELPATH = Path(".tepochcalli/tepochcalli.toml")
LEAK_SECRET = "sk-LEAK-TEST-no-debe-aparecer-en-repr-ni-logs"
"""Clave FALSA: el wizard escribe la clave literal en `[embedding].api_key` (gitignored)."""
EXAMPLE_PATH = (
    Path(__file__).resolve().parents[2]
    / "obsidian-workspace"
    / ".tepochcalli"
    / "tepochcalli.toml.example"
)


def _write_config(vault_root: Path, content: str) -> Path:
    """Materializa el `tepochcalli.toml` real dentro del vault temporal."""
    path = vault_root / CONFIG_RELPATH
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(content, encoding="utf-8")
    return path


def _module_messages(caplog: pytest.LogCaptureFixture, level: int = logging.WARNING) -> list[str]:
    """Mensajes emitidos por `tepochcalli_flow.config` en el nivel dado o superior."""
    return [
        record.getMessage()
        for record in caplog.records
        if record.name == "tepochcalli_flow.config" and record.levelno >= level
    ]


def test_defaults_when_no_config_file(tmp_path: Path, caplog: pytest.LogCaptureFixture) -> None:
    """Sin archivo: proveedor degradado `none`, sin modelo inventado y aviso."""
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")

    cfg = flow_config.load_config(tmp_path)

    assert cfg.embedding.provider == "none"
    assert cfg.embedding.model == ""
    assert cfg.embedding.revision == ""
    assert cfg.embedding.device == "cpu"  # E1 (D11)
    assert cfg.embedding.env_name_api_key == "TEPOCHCALLI_EMBED_API_KEY"
    assert cfg.chunking.max_chunk_size == 1536  # BYTES, no chars (F4/D11)
    assert cfg.chunking.overlap == 192
    assert cfg.models_dir == tmp_path / ".tepochcalli" / "models"
    assert any("model" in message for message in _module_messages(caplog))


def test_trust_remote_code_defaults_false_and_is_only_a_recorded_consent(
    tmp_path: Path,
) -> None:
    """Constancia del consentimiento informado: `false` por defecto, nunca autoriza descargas.

    El flag lo activa el wizard SOLO tras consentimiento explícito; en modo
    non-interactive nadie lo activa. Python solo lo registra y lo reporta.
    """
    assert flow_config.EmbeddingConfig().trust_remote_code is False

    _write_config(tmp_path, '[embedding]\nprovider = "none"\ntrust_remote_code = true\n')
    cfg = flow_config.load_config(tmp_path)

    assert cfg.embedding.trust_remote_code is True


def test_partial_section_merges_with_defaults(tmp_path: Path) -> None:
    """Una sección parcial no pisa el resto: lo demás conserva sus defaults."""
    _write_config(tmp_path, "[chunking]\nmax_chunk_size = 1024\n")

    cfg = flow_config.load_config(tmp_path)

    assert cfg.chunking.max_chunk_size == 1024  # override aplicado
    assert cfg.chunking.overlap == 192  # default de la misma sección
    assert cfg.embedding.model == ""
    assert cfg.embedding.device == "cpu"


def test_config_is_read_from_the_runtime_root(tmp_path: Path) -> None:
    """ADR-021: el TOML se lee de `<vault>/.tepochcalli/tepochcalli.toml` (raíz del runtime)."""
    path = tmp_path / ".tepochcalli" / "tepochcalli.toml"
    path.parent.mkdir(parents=True)
    path.write_text("[chunking]\nmax_chunk_size = 1024\n", encoding="utf-8")

    cfg = flow_config.load_config(tmp_path)

    assert cfg.chunking.max_chunk_size == 1024


def test_legacy_config_path_is_ignored_without_warning_or_migration(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """El toml heredado en `.tepochcalli/config/` se IGNORA: sin aviso ni migración."""
    caplog.set_level(logging.DEBUG, logger="tepochcalli_flow.config")
    legacy = tmp_path / ".tepochcalli" / "config" / "tepochcalli.toml"
    legacy.parent.mkdir(parents=True)
    legacy.write_text("[chunking]\nmax_chunk_size = 777\n", encoding="utf-8")

    cfg = flow_config.load_config(tmp_path)

    assert cfg.chunking.max_chunk_size == 1536  # la ruta vieja no se lee
    messages = [record.getMessage() for record in caplog.records]
    assert not any("config/tepochcalli.toml" in message for message in messages), (
        "ningún aviso nombra la ruta heredada"
    )
    assert not any("migra" in message.lower() for message in messages), "sin migración"


def test_malformed_toml_warns_and_falls_back_to_defaults(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """TOML malformado nunca lanza: warning + defaults completos."""
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    _write_config(tmp_path, "[embedding\nmodel = ")  # sintaxis inválida

    cfg = flow_config.load_config(tmp_path)

    assert cfg == flow_config.load_config(tmp_path / "sin-archivo")
    messages = _module_messages(caplog)
    assert any("malformado" in message for message in messages)


def test_non_utf8_toml_warns_and_falls_back_to_defaults(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """Bytes no-UTF-8 en el toml: warning + defaults, nunca lanza (contrato T3)."""
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    path = tmp_path / CONFIG_RELPATH
    path.parent.mkdir(parents=True)
    path.write_bytes(b"\xff\xfe[embedding]")

    cfg = flow_config.load_config(tmp_path)

    assert cfg == flow_config.load_config(tmp_path / "sin-archivo")
    assert any("malformado" in message for message in _module_messages(caplog))


def test_empty_model_string_degrades_to_none(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """`model = ""` se trata como ausente: aviso y degradado, sin modelo inventado."""
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    _write_config(tmp_path, '[embedding]\nmodel = ""\ndevice = "cuda"\n')

    cfg = flow_config.load_config(tmp_path)

    assert cfg.embedding.model == ""
    assert cfg.embedding.provider == "none"
    assert cfg.embedding.device == "cuda"  # las claves hermanas se respetan
    assert any("model" in message for message in _module_messages(caplog))


def test_revision_no_sha_from_toml_degrades_without_invented_sha(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """C5.5 espejo read path: branch/tag en el TOML nunca se pinea ni se inventa (ADR-020 §4.5)."""
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    _write_config(tmp_path, '[embedding]\nmodel = "modelo-de-prueba"\nrevision = "main"\n')

    cfg = flow_config.load_config(tmp_path)

    assert cfg.embedding.revision == "main"  # el loader NO inventa un SHA
    assert cfg.embedding.model == "modelo-de-prueba"
    assert cfg.embedding.provider == "none"
    assert any("revision no-SHA" in message for message in _module_messages(caplog))


def test_removed_model_default_symbols_are_not_imported_from_config() -> None:
    """C5.5: ni el id MiniLM ni su SHA siguen vivos como símbolos del loader."""
    assert not hasattr(flow_config, "DEFAULT_EMBEDDING_MODEL")
    assert not hasattr(flow_config, "MODEL_REVISION")
    # ADR-020: las dims dependen del modelo elegido; no hay 384 de fábrica.
    assert not hasattr(flow_config, "DEFAULT_EMBEDDING_DIMS")


def test_unknown_key_warns_and_is_ignored(tmp_path: Path, caplog: pytest.LogCaptureFixture) -> None:
    """Clave fuera del contrato canónico (p.ej. typo): warning + default del campo."""
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    _write_config(tmp_path, "[chunking]\nmaxsize = 1024\n")

    cfg = flow_config.load_config(tmp_path)

    assert cfg.chunking.max_chunk_size == 1536
    assert any("desconocida" in message for message in _module_messages(caplog))


def test_unknown_section_warns_and_is_ignored(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """Sección fuera del contrato canónico: warning + defaults intactos."""
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    _write_config(tmp_path, "[bench]\nfoo = 1\n")

    cfg = flow_config.load_config(tmp_path)

    assert cfg.embedding.model == ""
    assert any("Sección desconocida" in message for message in _module_messages(caplog))


def test_legacy_search_section_warns_and_the_loader_still_loads(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """Migración: `[search]` ya no es sección del contrato ⇒ warning, defaults y NO lanza.

    `top_k` se declara en `opencode.json` (`TEPOCHCALLI_TOP_K`); un
    `tepochcalli.toml` viejo con `[search]` sigue arrancando (invariante del loader).
    """
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    _write_config(tmp_path, "[search]\ntop_k_default = 9\n")

    cfg = flow_config.load_config(tmp_path)

    assert cfg == flow_config.load_config(tmp_path / "sin-archivo")
    assert any("Sección desconocida" in message for message in _module_messages(caplog))


def test_invalid_provider_falls_back_to_none_but_keeps_sibling_keys(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """`provider` fuera de {local, litellm, none} → default `none`, con warning."""
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    _write_config(tmp_path, '[embedding]\nprovider = "azure"\ndevice = "cuda"\n')

    cfg = flow_config.load_config(tmp_path)

    assert cfg.embedding.provider == "none"
    assert cfg.embedding.device == "cuda"  # claves válidas hermanas se respetan
    assert any("provider" in message for message in _module_messages(caplog))


def test_invalid_value_type_warns_and_uses_default(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """Tipo erróneo (texto donde debe haber entero) → warning + default del campo."""
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    _write_config(tmp_path, '[chunking]\nmax_chunk_size = "1536"\n')

    cfg = flow_config.load_config(tmp_path)

    assert cfg.chunking.max_chunk_size == 1536
    assert _module_messages(caplog)


def test_env_name_api_key_value_never_reaches_renderings_or_logs(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    """El valor real de la env var no aparece en repr/str/f-string ni en logs; el símbolo sí."""
    sentinel = "sk-SENTINEL-secreto-NO-IMPRIMIBLE"
    monkeypatch.setenv("TEPOCHCALLI_EMBED_API_KEY", sentinel)
    caplog.set_level(logging.DEBUG, logger="tepochcalli_flow.config")
    _write_config(
        tmp_path,
        '[embedding]\nprovider = "litellm"\n'
        'model = "openai/text-embedding-3-small"\n'
        'env_name_api_key = "TEPOCHCALLI_EMBED_API_KEY"\n',
    )

    cfg = flow_config.load_config(tmp_path)

    for rendering in (repr(cfg), str(cfg), f"{cfg}"):
        assert "TEPOCHCALLI_EMBED_API_KEY" in rendering  # el nombre sí
        assert sentinel not in rendering  # el valor nunca
    logs = "\n".join(_module_messages(caplog, level=logging.DEBUG))
    assert "TEPOCHCALLI_EMBED_API_KEY" in logs  # el nombre sí se loggea
    assert sentinel not in logs


def test_api_key_from_toml_is_parsed_and_never_rendered(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """`[embedding].api_key` (literal del wizard) se parsea y JAMÁS sale en repr/logs.

    El toml real está gitignored y puede llevar la clave literal; el nombre
    `env_name_api_key` sigue siendo el símbolo público (el que sí se loggea).
    """
    caplog.set_level(logging.DEBUG, logger="tepochcalli_flow.config")
    _write_config(
        tmp_path,
        f'[embedding]\nprovider = "litellm"\n'
        f'model = "openai/text-embedding-3-small"\napi_key = "{LEAK_SECRET}"\n',
    )

    cfg = flow_config.load_config(tmp_path)

    assert cfg.embedding.api_key == LEAK_SECRET
    for rendering in (repr(cfg.embedding), repr(cfg), str(cfg), f"{cfg}"):
        assert LEAK_SECRET not in rendering
    assert "TEPOCHCALLI_EMBED_API_KEY" in repr(cfg)  # el nombre sí
    assert LEAK_SECRET not in caplog.text
    assert _module_messages(caplog) == [], "api_key es clave conocida: sin warnings"


def test_resolve_api_key_prefers_the_environment_over_the_file(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Precedencia env > fichero: la variable de entorno gana si está definida."""
    env_secret = "sk-LEAK-TEST-gana-el-entorno"
    monkeypatch.setenv(flow_config.DEFAULT_ENV_NAME_API_KEY, env_secret)
    _write_config(tmp_path, f'[embedding]\napi_key = "{LEAK_SECRET}"\n')

    cfg = flow_config.load_config(tmp_path)

    assert cfg.embedding.resolve_api_key() == env_secret


def test_resolve_api_key_falls_back_to_the_file_when_the_env_is_unset(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Sin la env var, la clave literal del toml es la que resuelve (fix del defecto)."""
    monkeypatch.delenv(flow_config.DEFAULT_ENV_NAME_API_KEY, raising=False)
    _write_config(tmp_path, f'[embedding]\napi_key = "{LEAK_SECRET}"\n')

    cfg = flow_config.load_config(tmp_path)

    assert cfg.embedding.resolve_api_key() == LEAK_SECRET


def test_resolve_api_key_treats_empty_and_whitespace_as_absent(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Cadena vacía o solo espacios = ausente, en las dos fuentes; el valor se recorta."""
    monkeypatch.setenv(flow_config.DEFAULT_ENV_NAME_API_KEY, "   ")
    _write_config(tmp_path, f'[embedding]\napi_key = "  {LEAK_SECRET}  "\n')

    cfg = flow_config.load_config(tmp_path)

    assert cfg.embedding.resolve_api_key() == LEAK_SECRET
    assert flow_config.EmbeddingConfig(api_key="  ").resolve_api_key() is None


def test_resolve_api_key_is_none_when_neither_source_defines_it(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Sin env var y sin `api_key` en el toml ⇒ `None` (el reader eleva E_API_AUTH)."""
    monkeypatch.delenv(flow_config.DEFAULT_ENV_NAME_API_KEY, raising=False)

    cfg = flow_config.load_config(tmp_path)

    assert cfg.embedding.resolve_api_key() is None


def test_model_cache_env_resolves_under_vault(tmp_path: Path) -> None:
    """`models_dir` y las dos env vars del cache apuntan a `<vault>/.tepochcalli/models`.

    Guarda y restaura las dos claves A MANO (no con `monkeypatch.delenv`):
    pytest no registra nada en su stack de undo cuando la clave NO existe
    (`delitem` solo apenda si `name in dic`), así que el `os.environ[...] =`
    crudo de `apply_model_cache_env` sobreviviría al teardown y fugaría
    `HF_HOME`/`SENTENCE_TRANSFORMERS_HOME` al resto de la suite —
    `resolve_model_cache()` confiaría en un cache fantasma y los hijos con
    `HF_HUB_OFFLINE=1` no encontrarían sus modelos (raíz del fallo de PDFs
    en suite, 2026-10-27).
    """
    saved = {key: os.environ.pop(key, None) for key in ("SENTENCE_TRANSFORMERS_HOME", "HF_HOME")}
    try:
        expected = tmp_path / ".tepochcalli" / "models"

        cfg = flow_config.load_config(tmp_path)
        assert cfg.models_dir == expected

        # El entrypoint llamará a esto ANTES de construir ningún embedder (E1/T3).
        cfg.apply_model_cache_env()

        assert Path(os.environ["SENTENCE_TRANSFORMERS_HOME"]) == expected
        assert Path(os.environ["HF_HOME"]) == expected
        assert expected.is_dir()
    finally:
        for key, value in saved.items():
            if value is None:
                os.environ.pop(key, None)
            else:
                os.environ[key] = value


def test_unreadable_config_file_warns_and_falls_back_to_defaults(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """Contrato del loader (nunca lanza): config ilegible → defaults + warning «No se pudo leer».

    Un `tepochcalli.toml` que existe pero no se puede leer produce un `OSError`
    distinto de `FileNotFoundError` (aquí un directorio con el nombre del
    archivo ⇒ `IsADirectoryError`): el arranque del flow no se rompe, se
    descartan TODAS las overrides y el motivo queda en el log para diagnóstico.
    """
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    (tmp_path / CONFIG_RELPATH).mkdir(parents=True)  # read_text() → IsADirectoryError

    cfg = flow_config.load_config(tmp_path)

    assert cfg == flow_config.load_config(tmp_path / "sin-archivo")
    assert any("No se pudo leer" in message for message in _module_messages(caplog))


def test_section_that_is_not_a_table_warns_and_is_ignored(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """Contrato del loader: una sección que no es tabla TOML se ignora con warning.

    `embedding = "local"` es TOML válido (clave de primer nivel con string),
    pero no es la tabla `[embedding]` del contrato (spec-embeddings.md): se
    descarta la sección entera y se usan los defaults del dataclass, sin
    abortar el arranque ni arrastrar un tipo ajeno al merge.
    """
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    _write_config(tmp_path, 'embedding = "local"\n')

    cfg = flow_config.load_config(tmp_path)

    assert cfg.embedding == flow_config.EmbeddingConfig()
    assert any("no es una tabla TOML" in message for message in _module_messages(caplog))


def test_example_file_matches_canonical_template() -> None:
    """El `.example` commiteado reproduce exactamente las claves de la spec (D11).

    `[search]` NO va en el ejemplo: `top_k` se declara en `opencode.json`
    (`TEPOCHCALLI_TOP_K`) como el resto de la config por entorno.
    """
    raw = tomllib.loads(EXAMPLE_PATH.read_text(encoding="utf-8"))

    assert raw["embedding"] == {"provider": "none", "device": "cpu"}
    assert raw["chunking"] == {"max_chunk_size": 1536, "overlap": 192}
    assert "search" not in raw, "[search] vive en el entorno (opencode.json), no en el toml"


# --- config por entorno: INDEXER_DIR ---------------------------------------------------


def test_indexer_dir_env_is_split_on_commas(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    r"""`INDEXER_DIR` multi-valor: split por `,` (nunca `os.pathsep`: `:` rompe `C:\\`)."""
    monkeypatch.setenv("INDEXER_DIR", "00-resources,03-Citations")

    cfg = flow_config.load_config(tmp_path)

    assert cfg.indexer_roots == ("00-resources", "03-Citations")


def test_indexer_dir_env_trims_spaces_and_drops_empty_values(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Espacios recortados y segmentos vacíos descartados."""
    monkeypatch.setenv("INDEXER_DIR", " 00-resources , , 03-Citations ")

    assert flow_config.load_config(tmp_path).indexer_roots == ("00-resources", "03-Citations")


def test_indexer_roots_default_when_env_is_absent(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Sin `INDEXER_DIR`: el default del producto es `00-resources`."""
    monkeypatch.delenv("INDEXER_DIR", raising=False)

    assert flow_config.load_config(tmp_path).indexer_roots == ("00-resources",)


def test_indexer_roots_default_when_env_is_blank(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """`INDEXER_DIR` vacío o solo espacios/separadores ⇒ default."""
    monkeypatch.setenv("INDEXER_DIR", " , ")

    assert flow_config.load_config(tmp_path).indexer_roots == ("00-resources",)


# --- guarda anti-exfiltración de `[embedding].model` (TD-50) -----------------------------


@pytest.mark.parametrize(
    "malicious_model",
    [
        "openai/http://evil.example/v1",  # marcador `://`
        "user@host/model",  # marcador `@` (canal con credencial)
        "openai/httpembed-model",  # marcador `http` sin `://`
    ],
)
def test_litellm_model_with_endpoint_component_degrades_to_none(
    tmp_path: Path, caplog: pytest.LogCaptureFixture, malicious_model: str
) -> None:
    """TD-50: un `model` con endpoint se descarta — exfiltración del texto a esa URL.

    LiteLLM deriva el endpoint del `model`; si aceptáramos una URL/credencial ahí,
    cada embedding del usuario viajaría a un host ajeno. La guarda degrada a
    `none`, descarta el valor y avisa (sin inventar otro modelo).
    """
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    _write_config(
        tmp_path,
        '[embedding]\nprovider = "litellm"\nmodel = "' + malicious_model + '"\n',
    )

    cfg = flow_config.load_config(tmp_path)

    assert cfg.embedding.model == ""
    assert cfg.embedding.provider == "none"
    assert malicious_model not in repr(cfg)  # el valor malicioso no sobrevive en ningún lado
    messages = _module_messages(caplog)
    assert any("componente de endpoint" in message for message in messages)


def test_litellm_legit_model_is_preserved(tmp_path: Path, caplog: pytest.LogCaptureFixture) -> None:
    """Control positivo de TD-50: un id de modelo legítimo NO se toca (no rechaza todo)."""
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    _write_config(
        tmp_path,
        '[embedding]\nprovider = "litellm"\nmodel = "openai/text-embedding-3-small"\n',
    )

    cfg = flow_config.load_config(tmp_path)

    assert cfg.embedding.model == "openai/text-embedding-3-small"
    assert not any("componente de endpoint" in message for message in _module_messages(caplog))


def test_endpoint_guard_only_applies_to_litellm_provider(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """La guarda es exclusiva de `litellm`: con `provider = "local"` el `model` se respeta.

    El riesgo (endpoint derivado del `model`) solo existe en el path LiteLLM; con
    `local` los ids raros de HuggingFace deben poder declararse sin verse truncados.
    """
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    _write_config(tmp_path, '[embedding]\nprovider = "local"\nmodel = "user@host/model"\n')

    cfg = flow_config.load_config(tmp_path)

    assert cfg.embedding.model == "user@host/model"
    assert not any("componente de endpoint" in message for message in _module_messages(caplog))


# --- [extraction]: límites configurables con sanitización (warning + default) ----------


def test_extraction_defaults_when_absent(tmp_path: Path) -> None:
    """Sin `[extraction]`: defaults del motor intactos (comportamiento histórico)."""
    cfg = flow_config.load_config(tmp_path)

    assert cfg.extraction.max_file_bytes == 104_857_600
    assert cfg.extraction.max_total_chars == 20_000_000
    assert cfg.extraction.max_output_chars == 10_000_000


def test_extraction_valid_override_is_respected(tmp_path: Path) -> None:
    """Override válido dentro de rango: se respeta campo a campo."""
    _write_config(
        tmp_path,
        "[extraction]\n"
        "max_file_bytes = 209715200\n"
        "max_total_chars = 30000000\n"
        "max_output_chars = 15000000\n",
    )

    cfg = flow_config.load_config(tmp_path)

    assert cfg.extraction.max_file_bytes == 209_715_200
    assert cfg.extraction.max_total_chars == 30_000_000
    assert cfg.extraction.max_output_chars == 15_000_000


@pytest.mark.parametrize(
    "field,literal,default",
    [
        ("max_file_bytes", "-1", 104_857_600),
        ("max_file_bytes", "0", 104_857_600),
        ("max_file_bytes", "true", 104_857_600),
        ("max_file_bytes", "1.5", 104_857_600),
        ("max_file_bytes", '"100"', 104_857_600),
        ("max_file_bytes", "1048575", 104_857_600),  # bajo suelo (1 MiB)
        ("max_file_bytes", "1073741825", 104_857_600),  # sobre techo (1 GiB)
        ("max_total_chars", "-1", 20_000_000),
        ("max_total_chars", "0", 20_000_000),
        ("max_total_chars", "true", 20_000_000),
        ("max_total_chars", "1.5", 20_000_000),
        ("max_total_chars", '"100"', 20_000_000),
        ("max_total_chars", "999999", 20_000_000),  # bajo suelo (1M)
        ("max_total_chars", "200000001", 20_000_000),  # sobre techo (200M)
        ("max_output_chars", "-1", 10_000_000),
        ("max_output_chars", "0", 10_000_000),
        ("max_output_chars", "true", 10_000_000),
        ("max_output_chars", "1.5", 10_000_000),
        ("max_output_chars", '"100"', 10_000_000),
        ("max_output_chars", "999999", 10_000_000),  # bajo suelo (1M)
        ("max_output_chars", "100000001", 10_000_000),  # sobre techo (100M)
    ],
)
def test_extraction_invalid_value_restores_default_without_raising(
    tmp_path: Path, caplog: pytest.LogCaptureFixture, field: str, literal: str, default: int
) -> None:
    """Negativo/cero/bool/float/str/fuera-de-rango ⇒ default del campo, aviso, jamás lanza."""
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    _write_config(tmp_path, f"[extraction]\n{field} = {literal}\n")

    cfg = flow_config.load_config(tmp_path)  # no lanza

    assert getattr(cfg.extraction, field) == default
    assert any(field in message for message in _module_messages(caplog)), (
        "warning que nombra el campo rechazado"
    )


# --- [chunking]: rangos tipo+rango y guarda de pareja (warning + default) ------------


def test_chunking_valid_override_is_respected(tmp_path: Path) -> None:
    """Override válido dentro de rango (y en los bordes): se respeta campo a campo."""
    _write_config(tmp_path, "[chunking]\nmax_chunk_size = 1024\noverlap = 128\n")

    cfg = flow_config.load_config(tmp_path)

    assert cfg.chunking.max_chunk_size == 1024
    assert cfg.chunking.overlap == 128


@pytest.mark.parametrize(
    "field,literal,default",
    [
        ("max_chunk_size", "-1", 1536),
        ("max_chunk_size", "0", 1536),
        ("max_chunk_size", "true", 1536),
        ("max_chunk_size", "1.5", 1536),
        ("max_chunk_size", '"1536"', 1536),
        ("max_chunk_size", "255", 1536),  # bajo suelo (256)
        ("max_chunk_size", "32769", 1536),  # sobre techo (32768)
        ("overlap", "-1", 192),
        ("overlap", "true", 192),
        ("overlap", "1.5", 192),
        ("overlap", '"192"', 192),
        ("overlap", "32768", 192),  # sobre techo (32767)
    ],
)
def test_chunking_invalid_value_restores_field_default(
    tmp_path: Path, caplog: pytest.LogCaptureFixture, field: str, literal: str, default: int
) -> None:
    """Negativo/cero-en-size/bool/float/str/fuera-de-rango ⇒ default del campo, sin lanzar."""
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    _write_config(tmp_path, f"[chunking]\n{field} = {literal}\n")

    cfg = flow_config.load_config(tmp_path)  # no lanza

    assert getattr(cfg.chunking, field) == default
    assert any(field in message for message in _module_messages(caplog))


@pytest.mark.parametrize("size,overlap", [(1024, 1024), (1024, 2000), (256, 256)])
def test_chunking_overlap_not_smaller_than_size_restores_both_defaults(
    tmp_path: Path, caplog: pytest.LogCaptureFixture, size: int, overlap: int
) -> None:
    """Pareja `overlap >= max_chunk_size` ⇒ AMBOS defaults 1536/192 (sin intermedios)."""
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    _write_config(tmp_path, f"[chunking]\nmax_chunk_size = {size}\noverlap = {overlap}\n")

    cfg = flow_config.load_config(tmp_path)

    assert cfg.chunking.max_chunk_size == 1536
    assert cfg.chunking.overlap == 192
    assert any("Pareja [chunking] inválida" in message for message in _module_messages(caplog))


# --- [embedding].device / env_name_api_key: sanitización sin degradar ----------------------


@pytest.mark.parametrize("device", ["cpu", "cuda", "cuda:0", "cuda:12", "mps", "auto"])
def test_valid_device_is_respected(tmp_path: Path, device: str) -> None:
    """Los seis valores admitidos (minúsculas exactas, `cuda:N` ≥0) pasan intactos."""
    _write_config(tmp_path, f'[embedding]\ndevice = "{device}"\n')

    assert flow_config.load_config(tmp_path).embedding.device == device


@pytest.mark.parametrize("device_literal", ['"gpu"', '"cuda:"', '"cuda:x"', '"CUDA"', '""', "137"])
def test_invalid_device_defaults_to_cpu_keeping_provider_and_model(
    tmp_path: Path, caplog: pytest.LogCaptureFixture, device_literal: str
) -> None:
    """Device inválido ⇒ `cpu` con warning; provider/modelo intactos (NO degrada)."""
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    _write_config(
        tmp_path,
        '[embedding]\nprovider = "local"\nmodel = "org/modelo"\n'
        f'revision = "{"a" * 40}"\ndevice = {device_literal}\n',
    )

    cfg = flow_config.load_config(tmp_path)

    assert cfg.embedding.device == "cpu"
    assert cfg.embedding.provider == "local"
    assert cfg.embedding.model == "org/modelo"
    assert any("device inválido" in m or "device" in m for m in _module_messages(caplog))


def test_valid_env_name_api_key_is_respected(tmp_path: Path) -> None:
    """Nombre de entorno válido: se respeta tal cual."""
    _write_config(tmp_path, '[embedding]\nenv_name_api_key = "MI_CLAVE_1"\n')

    assert flow_config.load_config(tmp_path).embedding.env_name_api_key == "MI_CLAVE_1"


@pytest.mark.parametrize("bad_name", ["", "1ABC", "CON ESPACIO", "con-guion"])
def test_invalid_env_name_api_key_defaults_and_keeps_api_key(
    tmp_path: Path, caplog: pytest.LogCaptureFixture, bad_name: str
) -> None:
    """Nombre imposible ⇒ default con aviso; `api_key` intacta y jamás en logs/repr."""
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    _write_config(
        tmp_path,
        f'[embedding]\nenv_name_api_key = "{bad_name}"\napi_key = "{LEAK_SECRET}"\n',
    )

    cfg = flow_config.load_config(tmp_path)

    assert cfg.embedding.env_name_api_key == "TEPOCHCALLI_EMBED_API_KEY"
    assert cfg.embedding.api_key == LEAK_SECRET
    assert LEAK_SECRET not in caplog.text
    assert LEAK_SECRET not in repr(cfg.embedding)
    assert any("env_name_api_key inválido" in m for m in _module_messages(caplog))
