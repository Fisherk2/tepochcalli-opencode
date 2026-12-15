"""T6/D59: un solo path local del modelo para write y read, materializado una vez.

Fuentes de verdad:

* `specs/spec-rag-engine.md` §Embeddings — un solo embedder para indexar y para
  consultar; la referencia es el snapshot local `<models>/<slug>@<sha>/`.
* `tasks/todo.md` → T6 AC (a)(b): write y read resuelven **el mismo path**, no
  solo el mismo nombre; el modelo se materializa una vez y es idempotente.
* Pin instalado: `SentenceTransformer(model, revision=, cache_folder=).save(path)`
  (`sentence_transformers/sentence_transformer/model.py:154-176`,
  `sentence_transformers/base/model.py:715-725`).

Los tests NO descargan: el loader se inyecta con un doble que escribe un
marcador en el directorio estable.
"""

from __future__ import annotations

import logging
import sys
import types
from dataclasses import replace
from pathlib import Path

import pytest
from tepochcalli_flow import app as flow_app
from tepochcalli_flow import model_store
from tepochcalli_flow.config import Config, EmbeddingConfig
from tepochcalli_mcp import embedder

MODEL = "org/custom-model"
REVISION = "abc123"


OTHER_REVISION = "0ld5ha"


def _write_snapshot(path: Path, *, weights: str = "model.safetensors") -> Path:
    """Snapshot mínimo cargable por `SentenceTransformer(path)`: manifiesto + pesos."""
    path.mkdir(parents=True, exist_ok=True)  # `save()` recibe un staging ya creado
    (path / "config.json").write_text("{}", encoding="utf-8")
    (path / weights).write_bytes(b"pesos")
    return path


class _FakeModel:
    """Doble del modelo cargado: `save` deja un snapshot cargable (config + pesos)."""

    def save(self, path: str) -> None:
        _write_snapshot(Path(path))


class _FakeOp:
    """Doble mínimo de la op async de cocoindex (no se ejecuta en este test)."""

    async def embed(self, _text: str) -> object:
        return [0.0]


def _config(tmp_path: Path) -> Config:
    """Config del vault temporal con el modelo/revisión custom del test."""
    return Config(
        models_dir=tmp_path / ".tepochcalli" / "models",
        embedding=EmbeddingConfig(provider="local", model=MODEL, revision=REVISION),
    )


def _never_api(_model: str, _key: str, _kwargs: dict[str, str]) -> _FakeOp:
    raise AssertionError("la rama local no construye la op de API")


@pytest.fixture(autouse=True)
def _no_hub(monkeypatch: pytest.MonkeyPatch) -> None:
    """Ningún test de materialización toca HuggingFace: dry-run/tree/snapshot son costuras.

    Los fakes por defecto no descargan; los tests que verifican el denominador
    los sustituyen por dobles que registran los patrones y los bytes pendientes.
    """
    monkeypatch.setattr(
        model_store, "hub_tree_paths", lambda _repo, _rev: ["config.json", "model.safetensors"]
    )
    monkeypatch.setattr(model_store, "_hub_dry_run", lambda *_args: [])
    monkeypatch.setattr(model_store, "_hub_snapshot", lambda *_args: None)


def _dry_entry(size: int | None, *, will_download: bool = True) -> object:
    """Doble mínimo de `DryRunFileInfo` (solo los dos campos que consumimos)."""
    return types.SimpleNamespace(file_size=size, will_download=will_download)


def test_stable_path_is_slug_at_sha_under_models(tmp_path: Path) -> None:
    """`<models>/<slug>@<sha>/`: el `/` del id se sustituye por `__` (T6)."""
    config = _config(tmp_path)

    assert config.embedding_model_path == (
        tmp_path / ".tepochcalli" / "models" / "org__custom-model@abc123"
    )
    assert config.embedding.model == MODEL, "`model` sigue siendo el id para mostrar"


def test_ensure_local_model_materializes_once_and_cleans_the_temporaries(
    tmp_path: Path,
) -> None:
    """La materialización es idempotente y no deja cachés temporales dentro de `models/`."""
    config = _config(tmp_path)
    calls: list[tuple[str, dict[str, str]]] = []

    def _loader(model: str, **kwargs: str) -> _FakeModel:
        calls.append((model, dict(kwargs)))
        return _FakeModel()

    written = model_store.ensure_local_model(config, loader=_loader)
    again = model_store.ensure_local_model(config, loader=_loader)

    assert written == config.embedding_model_path
    assert again == written
    assert (written / "config.json").is_file()
    assert len(calls) == 1, "la segunda llamada ve el snapshot y no vuelve a cargar"
    assert calls[0][0] == MODEL
    assert calls[0][1]["revision"] == REVISION, "el snapshot se descarga pineado"
    assert not list(config.models_dir.glob(".model-*")), "caché/staging temporales borradas"


def test_write_and_read_resolve_the_exact_same_path(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Write (`app`) y read (`embedder.build_read_cut`) reciben el MISMO path estable."""
    config = _config(tmp_path)
    written = model_store.ensure_local_model(config, loader=lambda _m, **_k: _FakeModel())

    read_paths: list[Path] = []
    cut = embedder.build_read_cut(
        config,
        local_op_factory=lambda path, _device: read_paths.append(path) or _FakeOp(),
        api_op_factory=_never_api,
    )
    assert callable(cut)

    write_paths: list[str] = []
    monkeypatch.setattr(
        flow_app,
        "SentenceTransformerEmbedder",
        lambda path, device=None, **_kwargs: write_paths.append(path) or object(),
    )
    flow_app._build_embedder(config)

    assert read_paths == [written], "el read path exige el path estable materializado"
    assert write_paths == [str(written)], "el write path carga el MISMO path"
    assert str(written) != MODEL, "no se pasa el id del modelo a la op"
    assert written.name.endswith(f"@{REVISION}")


# --- ramas de fallo de la materialización (T6, cobertura del hueco 79 %) ---------------


def test_empty_stable_directory_is_materialized_not_accepted(tmp_path: Path) -> None:
    """Un `<slug>@<sha>/` vacío NO es un snapshot válido: se materializa."""
    config = _config(tmp_path)
    config.embedding_model_path.mkdir(parents=True)  # existe, pero vacío
    calls: list[str] = []

    def _loader(model: str, **_kwargs: str) -> _FakeModel:
        calls.append(model)
        return _FakeModel()

    written = model_store.ensure_local_model(config, loader=_loader)

    assert written == config.embedding_model_path
    assert calls == [MODEL], "un directorio vacío no puede tomarse por materializado"
    assert (written / "config.json").is_file()


def test_interrupted_stable_snapshot_is_redownloaded_not_returned(tmp_path: Path) -> None:
    """P1-a: un directorio con entradas pero SIN pesos (corte) se re-descarga, no se devuelve.

    El early return del write path usaba «no vacío» y devolvía un path roto a
    `SentenceTransformer`; ahora comparte el predicado `snapshot_defect == None`
    del read path (TD-29). El defectuoso se descarta antes del rename atómico
    (un destino no vacío haría fallar `os.replace`).
    """
    config = _config(tmp_path)
    stable = config.embedding_model_path
    stable.mkdir(parents=True)
    (stable / "config.json").write_text("{}", encoding="utf-8")  # manifiesto sin pesos
    calls: list[str] = []

    def _loader(model: str, **_kwargs: str) -> _FakeModel:
        calls.append(model)
        return _FakeModel()

    written = model_store.ensure_local_model(config, loader=_loader)

    assert written == stable
    assert calls == [MODEL], "un snapshot incompleto fuerza la re-descarga"
    assert (stable / "model.safetensors").is_file(), "se publica un snapshot completo"
    assert not list(config.models_dir.glob(".model-*")), "sin staging residual"


def test_rename_failure_propagates_and_cleans_the_temporaries(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Fallo al publicar el staging ⇒ el error sube y no quedan temporales ni path parcial."""
    config = _config(tmp_path)

    def _fail_replace(_src: Path, _dst: Path) -> None:
        raise OSError("rename/publish failed")

    monkeypatch.setattr(model_store.os, "replace", _fail_replace)

    with pytest.raises(OSError, match="rename/publish failed"):
        model_store.ensure_local_model(config, loader=lambda _m, **_k: _FakeModel())

    assert not config.embedding_model_path.exists(), "no se publica un snapshot a medias"
    assert not list(config.models_dir.glob(".model-*")), "staging y caché temporales borrados"


def test_rename_race_with_a_winner_returns_the_materialized_path(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Si otro proceso publicó un snapshot COMPLETO antes del rename, se acepta.

    El ganador deja el predicado `snapshot_defect` vacío (manifiesto + pesos): solo
    entonces se devuelve; el staging perdedor no se mezcla.
    """
    config = _config(tmp_path)
    stable = config.embedding_model_path

    def _race(_src: Path, dst: Path) -> None:
        winner = Path(dst)
        winner.mkdir(parents=True)
        (winner / "config.json").write_text('{"winner": true}', encoding="utf-8")
        (winner / "model.safetensors").write_bytes(b"winner-weights")
        raise OSError("destination exists (race)")

    monkeypatch.setattr(model_store.os, "replace", _race)

    written = model_store.ensure_local_model(config, loader=lambda _m, **_k: _FakeModel())

    assert written == stable
    assert (stable / "config.json").read_text(encoding="utf-8") == '{"winner": true}'
    assert (stable / "model.safetensors").read_bytes() == b"winner-weights", (
        "se conservan los artefactos del ganador; el staging perdedor no se mezcla"
    )
    assert not list(config.models_dir.glob(".model-*"))


def test_loader_failure_cleans_only_the_staging(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Un fallo del loader borra el staging; HF ya borró su blob parcial en su `finally`."""
    config = _config(tmp_path)
    calls: list[tuple[Path, bool]] = []
    real_rmtree = model_store.shutil.rmtree

    def _tracking_rmtree(path: str | Path, *, ignore_errors: bool = False) -> None:
        calls.append((Path(path), ignore_errors))
        real_rmtree(path, ignore_errors=ignore_errors)

    monkeypatch.setattr(model_store.shutil, "rmtree", _tracking_rmtree)

    def _boom(_model: str, **kwargs: str) -> _FakeModel:
        cache = Path(kwargs["cache_folder"])
        partial = cache / "partial.incomplete"
        partial.parent.mkdir(parents=True, exist_ok=True)
        try:
            partial.write_bytes(b"x")
            raise RuntimeError("download failed")
        finally:
            # huggingface_hub 1.33.0: `tmp_path.unlink(missing_ok=True)` en el `finally`
            # de `_download_to_tmp_and_move` — el blob parcial NO sobrevive al proceso.
            partial.unlink(missing_ok=True)

    with pytest.raises(RuntimeError, match="download failed"):
        model_store.ensure_local_model(config, loader=_boom)

    assert not list(config.models_dir.glob(".model-*"))
    assert len(calls) == 1, "solo se limpia el staging; la caché no se borra entera"
    assert all(ignore_errors for _path, ignore_errors in calls), (
        "la limpieza no puede enmascarar el fallo del loader con un error de borrado"
    )
    assert not list(config.models_dir.rglob("*.incomplete")), "sin blobs parciales reutilizables"


def test_retry_uses_the_same_cache_dir_but_not_a_resumable_partial_blob(tmp_path: Path) -> None:
    """La caché es estable; el blob `.incomplete` NO se reanuda entre corridas.

    `huggingface_hub 1.33.0` descarga a `<etag>.<uuid>.incomplete` y lo borra en su
    `finally`: los reintentos con `Range` solo existen DENTRO de una corrida. El
    wizard posee la cancelación (SIGINT/rollback); aquí solo se comprueba que una
    segunda llamada no encuentra restos del intento anterior.
    """
    config = _config(tmp_path)
    cache_paths: list[Path] = []
    partial_seen_on_retry: list[bool] = []

    def _loader(model: str, **kwargs: str) -> _FakeModel:
        cache = Path(kwargs["cache_folder"])
        cache_paths.append(cache)
        blobs = cache / "models--org--custom-model" / "blobs"
        incomplete = blobs / "model.safetensors.<uuid>.incomplete"
        try:
            blobs.mkdir(parents=True, exist_ok=True)
            incomplete.write_bytes(b"parcial")
            if len(cache_paths) == 1:
                raise RuntimeError("gate killed the download")
        finally:
            incomplete.unlink(missing_ok=True)  # limpieza real de HF (v1.33.0)
        partial_seen_on_retry.append(incomplete.is_file())
        (blobs / "model.safetensors").write_bytes(b"completo")
        return _FakeModel()

    with pytest.raises(RuntimeError, match="gate killed the download"):
        model_store.ensure_local_model(config, loader=_loader)

    written = model_store.ensure_local_model(config, loader=_loader)

    expected_cache = config.models_dir / ".cache" / "org__custom-model@abc123"
    assert cache_paths == [expected_cache, expected_cache], "la caché es estable entre intentos"
    assert partial_seen_on_retry == [False], "el reintento NO reanuda el blob parcial"
    assert not expected_cache.exists(), "publicado el snapshot, la caché ya no se reutiliza"
    assert (written / "config.json").is_file()
    assert not list(config.models_dir.rglob("*.incomplete")), "sin *.incomplete al completar"
    assert not list(config.models_dir.glob(".model-*")), "solo el staging es temporal"


def test_hub_cache_is_dropped_only_after_the_snapshot_is_published(tmp_path: Path) -> None:
    """La caché hub pesa más que el modelo: se borra al publicar, no antes.

    Un `save()` fallido conserva la caché para el reintento (los blobs válidos no
    se vuelven a bajar); publicado el snapshot estable, nadie la reutiliza.
    """
    config = _config(tmp_path)
    cache = config.models_dir / ".cache" / "org__custom-model@abc123"

    def _boom(_model: str, **_kwargs: str) -> _FakeModel:
        raise RuntimeError("download failed")

    with pytest.raises(RuntimeError, match="download failed"):
        model_store.ensure_local_model(config, loader=_boom)

    assert cache.is_dir(), "un fallo deja la caché intacta para el reintento"

    model_store.ensure_local_model(config, loader=lambda _m, **_k: _FakeModel())

    assert not cache.exists(), "publicado el snapshot, la caché de descarga se descarta"


def test_default_loader_pins_the_revision_and_the_temp_cache(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """El loader real se llama con `revision=<sha>` y `cache_folder` dentro de `models/`."""
    config = _config(tmp_path)
    recorded: dict[str, object] = {}

    class _FakeSentenceTransformer:
        def __init__(self, model: str, **kwargs: object) -> None:
            recorded["model"] = model
            recorded.update(kwargs)

        def save(self, path: str) -> None:
            Path(path, "config.json").write_text("{}", encoding="utf-8")

    monkeypatch.setitem(
        sys.modules,
        "sentence_transformers",
        types.SimpleNamespace(SentenceTransformer=_FakeSentenceTransformer),
    )

    written = model_store.ensure_local_model(config)

    assert written == config.embedding_model_path
    assert recorded["model"] == MODEL
    assert recorded["revision"] == REVISION, "el snapshot se descarga pineado"
    assert str(recorded["cache_folder"]).startswith(str(config.models_dir))
    assert recorded["device"] == config.embedding.device
    assert not list(config.models_dir.glob(".model-*"))


# --- ADR-020 §4.4: el TOML NUNCA autoriza una descarga con código de terceros -------------


def _config_with_toml_consent(tmp_path: Path) -> Config:
    """Config como si el TOML trajera `[embedding] trust_remote_code = true`."""
    config = _config(tmp_path)
    return replace(config, embedding=replace(config.embedding, trust_remote_code=True))


def test_toml_trust_remote_code_never_reaches_the_download_loader(tmp_path: Path) -> None:
    """TOML `trust_remote_code = true` + snapshot incompleto ⇒ la descarga recibe False.

    La constancia del TOML solo autoriza CARGAR un snapshot ya materializado
    (ADR-020 §4.4); una descarga nueva —y por tanto la ejecución de código de
    terceros— exige el consentimiento por corrida del wizard, que llega como
    parámetro explícito y nunca desde `config.embedding.trust_remote_code`.
    """
    config = _config_with_toml_consent(tmp_path)
    recorded: list[dict[str, object]] = []

    def _loader(model: str, **kwargs: object) -> _FakeModel:
        recorded.append(dict(kwargs))
        return _FakeModel()

    model_store.ensure_local_model(config, loader=_loader)

    assert recorded[0]["trust_remote_code"] is False, "una descarga jamás honra el TOML"


def test_complete_snapshot_is_returned_without_download_even_with_toml_consent(
    tmp_path: Path,
) -> None:
    """TOML `true` + snapshot COMPLETO ⇒ no se descarga: se devuelve para cargarlo.

    Es el único caso que la constancia autoriza sin preguntar (ADR-020 §4.4):
    reutilizar lo ya materializado, sin ejecutar nada nuevo desde la red.
    """
    config = _config_with_toml_consent(tmp_path)
    stable = _write_snapshot(config.embedding_model_path)
    downloaded: list[str] = []

    def _loader(model: str, **_kwargs: object) -> _FakeModel:
        downloaded.append(model)
        return _FakeModel()

    assert model_store.ensure_local_model(config, loader=_loader) == stable
    assert downloaded == [], "un snapshot completo no se re-descarga"


def test_ensure_offline_incomplete_snapshot_raises_without_deleting_or_downloading(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Beta.13: gate offline + snapshot incompleto ⇒ error tipado SIN borrar ni descargar.

    El wizard fuerza `HF_HUB_OFFLINE=1` en el hijo del gate (el modelo ya lo
    bajó el CLI de HF una sola vez): un estable defectuoso se reporta con su
    defecto, jamás se descarta para re-descargar en silencio.
    """
    from huggingface_hub.errors import LocalEntryNotFoundError

    config = _config(tmp_path)
    stable = config.embedding_model_path
    stable.mkdir(parents=True)
    (stable / "config.json").write_text("{}", encoding="utf-8")

    monkeypatch.setenv("HF_HUB_OFFLINE", "1")

    def _boom(*_args: object, **_kwargs: object) -> object:
        raise AssertionError("offline: ninguna costura de hub puede ejecutarse")

    monkeypatch.setattr(model_store, "hub_tree_paths", _boom)
    monkeypatch.setattr(model_store, "_hub_dry_run", _boom)
    monkeypatch.setattr(model_store, "_hub_snapshot", _boom)
    loaded: list[str] = []

    def _loader(model: str, **_kwargs: object) -> _FakeModel:
        loaded.append(model)
        return _FakeModel()

    with pytest.raises(LocalEntryNotFoundError, match="offline"):
        model_store.ensure_local_model(config, loader=_loader)

    assert stable.is_dir(), "el estable defectuoso NO se borra en modo offline"
    assert (stable / "config.json").is_file(), "el contenido queda para diagnóstico"
    assert loaded == [], "el loader jamás se invoca sin snapshot completo"


def test_explicit_per_run_consent_still_reaches_the_download_loader(tmp_path: Path) -> None:
    """El consentimiento por corrida (el «Sí» del wizard) sí pasa True a la descarga."""
    config = _config(tmp_path)
    recorded: list[dict[str, object]] = []

    def _loader(model: str, **kwargs: object) -> _FakeModel:
        recorded.append(dict(kwargs))
        return _FakeModel()

    model_store.ensure_local_model(config, loader=_loader, trust_remote_code=True)

    assert recorded[0]["trust_remote_code"] is True, "el consentimiento explícito no se pierde"


# --- TD-29: el read path exige el snapshot COMPLETO, no un directorio con algo -------------


@pytest.mark.parametrize("present", [["config.json"], ["model.safetensors"]])
def test_incomplete_snapshot_raises_model_invalid(tmp_path: Path, present: list[str]) -> None:
    """Descarga interrumpida: el directorio tiene algo, pero no lo que la carga exige."""
    config = _config(tmp_path)
    stable = config.embedding_model_path
    stable.mkdir(parents=True)
    for name in present:
        (stable / name).write_bytes(b"x")

    with pytest.raises(embedder.EmbedderModelError, match="tepochcalli config embedder"):
        embedder.require_local_model(config)


def test_snapshot_of_another_revision_raises_model_invalid(tmp_path: Path) -> None:
    """Un snapshot completo de OTRA revisión (layout hub de HF) no es el pineado."""
    config = _config(tmp_path)
    snapshot = _write_snapshot(
        config.models_dir / f"models--{MODEL.replace('/', '--')}" / "snapshots" / OTHER_REVISION
    )
    config.embedding_model_path.symlink_to(snapshot, target_is_directory=True)

    with pytest.raises(embedder.EmbedderModelError, match="tepochcalli config embedder"):
        embedder.require_local_model(config)


def test_complete_snapshot_is_accepted_by_the_read_path(tmp_path: Path) -> None:
    """El caso legítimo (manifiesto + pesos) sigue pasando — es el que usa toda la suite."""
    config = _config(tmp_path)
    written = _write_snapshot(config.embedding_model_path)

    assert embedder.require_local_model(config) == written


# --- C6 W1: denominador REAL del progreso, sin porcentajes inventados --------------------


def test_pending_bytes_sums_only_files_that_will_download() -> None:
    """`dry_run=True`: la suma usa `file_size` SOLO de entradas con `will_download`."""
    entries = [
        _dry_entry(10_000, will_download=False),  # ya en caché
        _dry_entry(250),
        _dry_entry(750),
    ]

    assert model_store._pending_download_bytes(entries) == 1_000


def test_pending_bytes_is_unknown_when_a_pending_file_has_no_size() -> None:
    """Un `file_size: None` vuelve desconocido el total: inventarlo sería un `%` falso."""
    entries = [_dry_entry(250), _dry_entry(None)]

    assert model_store._pending_download_bytes(entries) is None


def test_dry_run_denominator_and_patterns_exclude_the_heavy_formats(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    """El total viene del dry-run y los patrones del tree excluyen onnx/openvino/tf.

    `pytorch_model.bin` es un peso REAL (`_WEIGHT_FILES`): NO se excluye — antes un
    marcador de substring `"pytorch"` lo tiraba y el prefetch no lo bajaba.
    """
    config = _config(tmp_path)
    tree = [
        "config.json",
        "model.safetensors",
        "onnx/model.onnx",
        "openvino/model.xml",
        "tf_model.h5",
        "pytorch_model.bin",
    ]
    recorded: dict[str, object] = {}
    monkeypatch.setattr(model_store, "hub_tree_paths", lambda _repo, _rev: list(tree))

    def _dry(_repo: str, _rev: str, _cache: str, allow: list[str]) -> list[object]:
        recorded["dry_patterns"] = list(allow)
        return [_dry_entry(300), _dry_entry(9_999, will_download=False)]

    def _snapshot(_repo: str, _rev: str, _cache: str, allow: list[str], tqdm_class: type) -> None:
        recorded["snap_patterns"] = list(allow)
        recorded["tqdm_class"] = tqdm_class

    monkeypatch.setattr(model_store, "_hub_dry_run", _dry)
    monkeypatch.setattr(model_store, "_hub_snapshot", _snapshot)
    expected = ["config.json", "model.safetensors", "pytorch_model.bin"]

    with caplog.at_level(logging.INFO):
        model_store.ensure_local_model(config, loader=lambda _m, **_k: _FakeModel())

    assert recorded["dry_patterns"] == expected
    assert "pytorch_model.bin" in recorded["dry_patterns"], "un peso real no se excluye"
    assert recorded["snap_patterns"] == expected
    assert "300 bytes" in caplog.text
    seen: dict[str, object] = {}
    real_init = model_store.hub_tqdm.__init__

    def _spy(self: object, *args: object, **kwargs: object) -> None:
        seen.update(kwargs)
        real_init(self, *args, **kwargs)  # type: ignore[arg-type, no-untyped-call]

    monkeypatch.setattr(model_store.hub_tqdm, "__init__", _spy)
    recorded["tqdm_class"](desc="x", total=1, disable=True)  # type: ignore[operator]
    assert seen["file"] is sys.stderr, "el progreso va a stderr, nunca a stdout"


def test_stderr_tqdm_keeps_writing_when_stderr_is_not_a_tty(
    capsys: pytest.CaptureFixture[str],
) -> None:
    """El wizard drena stderr por un pipe: la barra no puede auto-desactivarse.

    HF pasa `disable=None` (`_create_progress_bar`, pin v1.33.0) y `tqdm` 4.70.1
    apaga la barra cuando `file` no es una TTY (`tqdm/std.py:979-980`).
    """
    assert not sys.stderr.isatty(), "el escenario bajo prueba es stderr no-TTY"

    bar = model_store._StderrTqdm(total=4, disable=None)  # lo que inyecta HF
    # Se mira ANTES de `close()`: tqdm se auto-desactiva en `close()` (guard de
    # doble cierre), así que después siempre valdría True y el test no probaría nada.
    assert bar.disable is False, "el no-TTY no puede desactivar la barra"
    bar.update(2)
    bar.close()

    err = capsys.readouterr().err
    assert "50%" in err, "una actualización deja su línea de estado"
    assert "\r" in err, "tqdm separa actualizaciones con \\r"
    assert "\x1b" not in err, "sin ANSI: el drenaje no interpreta colores"


@pytest.mark.parametrize(
    ("tree", "expected"),
    [
        (
            [
                "config.json",
                "model.safetensors",
                "onnx/model.onnx",
                "openvino/model.onnx",
                "openvino_model.bin",
                "openvino_model.xml",
                "tokenizer.json",
            ],
            ["config.json", "model.safetensors", "tokenizer.json"],
        ),
        (
            [
                "1_Pooling/config.json",
                "config.json",
                "flax_model.msgpack",
                "pytorch_model.bin",
                "sentence_bert_config.json",
                "tf_model.h5",
            ],
            [
                "1_Pooling/config.json",
                "config.json",
                "pytorch_model.bin",
                "sentence_bert_config.json",
            ],
        ),
    ],
)
def test_allow_patterns_come_only_from_the_tree_and_the_format_globs(
    tree: list[str], expected: list[str], monkeypatch: pytest.MonkeyPatch
) -> None:
    """El filtro es de FORMATO: sin IDs ni tamaños, el mismo código sirve a todo repo.

    Dos árboles distintos (uno con `openvino_model.*` en la RAÍZ, otro sin él): lo
    descargado es exactamente `tree - globs`, y los pesos reales sobreviven.
    """
    monkeypatch.setattr(model_store, "hub_tree_paths", lambda _repo, _rev: list(tree))

    assert model_store._download_allow_patterns(MODEL, REVISION) == expected


def test_unknown_total_emits_status_text_without_a_percentage(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    """Sin total conocido: texto de estado y barra sin `{percentage}` (nunca un % falso)."""
    config = _config(tmp_path)
    recorded: dict[str, object] = {}
    monkeypatch.setattr(model_store, "_hub_dry_run", lambda *_args: [_dry_entry(None)])

    def _snapshot(_repo: str, _rev: str, _cache: str, _allow: list[str], tqdm_class: type) -> None:
        recorded["tqdm_class"] = tqdm_class

    monkeypatch.setattr(model_store, "_hub_snapshot", _snapshot)

    with caplog.at_level(logging.INFO):
        model_store.ensure_local_model(config, loader=lambda _m, **_k: _FakeModel())

    assert "tamaño desconocido" in caplog.text
    assert "%" not in caplog.text
    seen: dict[str, object] = {}
    real_init = model_store.hub_tqdm.__init__

    def _spy(self: object, *args: object, **kwargs: object) -> None:
        seen.update(kwargs)
        real_init(self, *args, **kwargs)  # type: ignore[arg-type, no-untyped-call]

    monkeypatch.setattr(model_store.hub_tqdm, "__init__", _spy)
    recorded["tqdm_class"](desc="x", total=1, disable=True)  # type: ignore[operator]
    assert "{percentage}" not in str(seen["bar_format"])
    assert seen["file"] is sys.stderr


@pytest.mark.parametrize(
    ("total", "expected"),
    [(None, "tamaño desconocido"), (0, "sin descargas pendientes")],
)
def test_status_is_text_only_without_a_known_positive_total(
    total: int | None, expected: str
) -> None:
    """Ni `None` ni cero pueden convertirse en un porcentaje."""
    message = model_store._download_status("org/model", REVISION, total)

    assert expected in message
    assert "%" not in message
