"""CLI `python -m tepochcalli_flow` (T12, D24): `refresh` + `embed-check`.

Contrato JSON (lo consume el wizard vía `CommandRunner`, stdout parseable):

* `refresh` → `{"scanned": N, "indexed": N, "skipped": N, "elapsed_ms": N}`
* `embed-check --model <id>` → `{"ok": true, "model": id, "dims": N,
  "rss_peak_bytes": N}` o `{"ok": false, "model": id,
  "error_code": "E_MODEL_INVALID" | "E_MODEL_DOWNLOAD_FAILED" |
  "E_MODEL_LOAD_FAILED", "detail": ...}`

Los tests NO descargan modelos ni tocan la red: la factoria del embedder y el
`refresh` se sustituyen por fakes. La diferencia de plataforma del RSS (OM-6:
Linux informa KB, macOS bytes) se pina con un test por rama.
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

import pytest
import tepochcalli_flow.__main__ as cli


def test_refresh_prints_report_json(
    capsys: pytest.CaptureFixture[str], monkeypatch: pytest.MonkeyPatch
) -> None:
    """`refresh` imprime el `RefreshReport` como JSON plano en stdout (D24)."""
    monkeypatch.setattr(
        cli, "run_refresh", lambda: {"scanned": 2, "indexed": 2, "skipped": 0, "elapsed_ms": 7}
    )
    assert cli.main(["refresh"]) == 0
    payload = json.loads(capsys.readouterr().out)
    assert payload == {"scanned": 2, "indexed": 2, "skipped": 0, "elapsed_ms": 7}


def test_embed_check_ok_reports_dims_and_rss(
    capsys: pytest.CaptureFixture[str], monkeypatch: pytest.MonkeyPatch
) -> None:
    """`embed-check` con modelo sano informa `dims` y el RSS pico en BYTES."""

    class _FakeEmbedder:
        def encode(self, _text: str) -> list[float]:
            return [0.1] * 384

    monkeypatch.setattr(
        cli, "build_embedder_for_model", lambda _model, _revision=None: _FakeEmbedder()
    )
    monkeypatch.setattr(cli, "rss_peak_bytes", lambda: 1_234_567)
    assert cli.main(["embed-check", "--model", "paraphrase-multilingual-MiniLM-L12-v2"]) == 0
    payload = json.loads(capsys.readouterr().out)
    assert payload == {
        "ok": True,
        "model": "paraphrase-multilingual-MiniLM-L12-v2",
        "dims": 384,
        "rss_peak_bytes": 1_234_567,
    }


def test_embed_check_bad_model_reports_e_model_invalid(
    capsys: pytest.CaptureFixture[str], monkeypatch: pytest.MonkeyPatch
) -> None:
    """Un repo que no es de embeddings ⇒ `ok: false` con `E_MODEL_INVALID`."""
    monkeypatch.setattr(cli, "CONTROL_PHRASE", "tepochcalli embedding check")

    def _boom(_model: str, _revision: str | None = None) -> object:
        raise ValueError("not a sentence-transformers repo")

    monkeypatch.setattr(cli, "build_embedder_for_model", _boom)
    assert cli.main(["embed-check", "--model", "gpt2"]) == 0
    payload = json.loads(capsys.readouterr().out)
    assert payload["ok"] is False
    assert payload["model"] == "gpt2"
    assert payload["error_code"] == "E_MODEL_INVALID"


def test_embed_check_download_failure_reports_download_code(
    capsys: pytest.CaptureFixture[str], monkeypatch: pytest.MonkeyPatch
) -> None:
    """Fallo de red/descarga de HuggingFace ⇒ `E_MODEL_DOWNLOAD_FAILED`."""

    class HfHubHTTPError(Exception):
        """Doble del error HTTP de `huggingface_hub` (v1.33.0, sin red)."""

    def _boom(_model: str, _revision: str | None = None) -> object:
        raise HfHubHTTPError("Connection to huggingface.co failed")

    monkeypatch.setattr(cli, "build_embedder_for_model", _boom)
    assert cli.main(["embed-check", "--model", "org/model"]) == 0
    payload = json.loads(capsys.readouterr().out)
    assert payload["ok"] is False
    assert payload["error_code"] == "E_MODEL_DOWNLOAD_FAILED"
    assert payload["detail"] == "Connection to huggingface.co failed"


def test_embed_check_device_load_failure_reports_load_code(
    capsys: pytest.CaptureFixture[str], monkeypatch: pytest.MonkeyPatch
) -> None:
    """Fallo de carga en el dispositivo (CUDA) ⇒ `E_MODEL_LOAD_FAILED`."""

    def _boom(_model: str, _revision: str | None = None) -> object:
        raise RuntimeError("cuda: device not ready")

    monkeypatch.setattr(cli, "build_embedder_for_model", _boom)
    assert cli.main(["embed-check", "--model", "org/model"]) == 0
    payload = json.loads(capsys.readouterr().out)
    assert payload["ok"] is False
    assert payload["error_code"] == "E_MODEL_LOAD_FAILED"
    assert payload["detail"] == "cuda: device not ready"


def test_embed_check_unknown_error_falls_back_to_load_code(
    capsys: pytest.CaptureFixture[str], monkeypatch: pytest.MonkeyPatch
) -> None:
    """Una excepción sin clasificar nunca se disfraza de `E_MODEL_INVALID`."""

    class UnexpectedError(Exception):
        """Causa fuera de la heurística acotada del seam."""

    def _boom(_model: str, _revision: str | None = None) -> object:
        raise UnexpectedError("x" * 400)

    monkeypatch.setattr(cli, "build_embedder_for_model", _boom)
    assert cli.main(["embed-check", "--model", "org/model"]) == 0
    payload = json.loads(capsys.readouterr().out)
    assert payload["ok"] is False
    assert payload["error_code"] == "E_MODEL_LOAD_FAILED"
    assert payload["detail"] == "x" * 300
    assert len(payload["detail"]) <= 300


def test_revision_no_sha_no_llega_a_red(monkeypatch: pytest.MonkeyPatch) -> None:
    """C5-T3: `--revision main` se rechaza en el CLI, sin llamar al materializador.

    El doble local sustituye `build_embedder_for_model`: si el guarda fallara,
    la lista `llamadas` dejaría constancia del primer connect (sin red real).
    """

    llamadas: list[tuple[str, str | None]] = []

    def _boom(model: str, revision: str | None = None) -> object:
        llamadas.append((model, revision))
        raise AssertionError("el materializador (primer connect) no debió llamarse")

    monkeypatch.setattr(cli, "build_embedder_for_model", _boom)

    payload = cli.cmd_embed_check("org/model", "main")

    assert llamadas == [], "la revisión no-SHA llegó al materializador"
    assert payload["ok"] is False
    assert payload["model"] == "org/model"
    assert payload["error_code"] == "E_MODEL_INVALID"


def test_embed_check_uses_control_phrase(monkeypatch: pytest.MonkeyPatch) -> None:
    """La frase de control es la del AC, no un texto cualquiera."""
    seen: list[str] = []

    class _FakeEmbedder:
        def encode(self, text: str) -> list[float]:
            seen.append(text)
            return [0.0] * 8

    monkeypatch.setattr(
        cli, "build_embedder_for_model", lambda _model, _revision=None: _FakeEmbedder()
    )
    monkeypatch.setattr(cli, "rss_peak_bytes", lambda: 0)
    assert cli.cmd_embed_check("some-model")["ok"] is True
    assert seen == ["tepochcalli embedding check"]


def test_embed_check_materializes_the_candidate_model_at_the_stable_path(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    """F6: `embed-check --model/--revision` materializa `<slug>@<sha>` con la config candidata."""
    import sys
    import types

    from tepochcalli_flow import config as flow_config
    from tepochcalli_flow import model_store

    monkeypatch.setenv("TEPOCHCALLI_VAULT_ROOT", str(tmp_path))
    # `build_embedder_for_model` llama `apply_model_cache_env` (correcto en
    # producción); en el test lo neutralizamos para no filtrar `HF_HOME` a la
    # suite (el materializador está doblado y no descarga).
    monkeypatch.setattr(flow_config.Config, "apply_model_cache_env", lambda _self: None)
    calls: list[object] = []

    def _ensure(config: object) -> Path:
        calls.append(config)
        return Path("/models/estable")

    class _FakeEmbedder:
        def encode(self, _text: str) -> list[float]:
            return [0.0] * 4

    monkeypatch.setattr(model_store, "ensure_local_model", _ensure)
    monkeypatch.setitem(
        sys.modules,
        "sentence_transformers",
        types.SimpleNamespace(SentenceTransformer=lambda _path: _FakeEmbedder()),
    )
    monkeypatch.setattr(cli, "rss_peak_bytes", lambda: 0)

    sha = "e8f8c211226b894fcb81acc59f3b34ba3efd5f42"
    payload = cli.cmd_embed_check("org/custom-model", sha)

    assert payload["ok"] is True
    candidate = calls[0]
    assert candidate.embedding.model == "org/custom-model"
    assert candidate.embedding.revision == sha
    assert candidate.embedding_model_path.name == f"org__custom-model@{sha}"


def test_rss_peak_bytes_linux_scales_kb_to_bytes(monkeypatch: pytest.MonkeyPatch) -> None:
    """OM-6: en Linux `ru_maxrss` viene en KB ⇒ se normaliza a bytes."""

    class _Usage:
        ru_maxrss = 1024

    import resource

    monkeypatch.setattr(sys, "platform", "linux")
    monkeypatch.setattr(resource, "getrusage", lambda _who: _Usage())
    assert cli.rss_peak_bytes() == 1024 * 1024


def test_rss_peak_bytes_macos_is_already_bytes(monkeypatch: pytest.MonkeyPatch) -> None:
    """OM-6: en macOS `ru_maxrss` ya viene en bytes ⇒ no se escala."""

    class _Usage:
        ru_maxrss = 1024

    import resource

    monkeypatch.setattr(sys, "platform", "darwin")
    monkeypatch.setattr(resource, "getrusage", lambda _who: _Usage())
    assert cli.rss_peak_bytes() == 1024
