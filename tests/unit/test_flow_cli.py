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
import os
import subprocess
import sys
import tempfile
import types
from pathlib import Path

import pytest
import tepochcalli_flow.__main__ as cli
from huggingface_hub.errors import IncompleteSnapshotError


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

    flags: list[bool] = []
    devices: list[str | None] = []

    def _build(
        _model: str,
        _revision: str | None = None,
        *,
        trust_remote_code: bool = False,
        device: str | None = None,
    ) -> _FakeEmbedder:
        flags.append(trust_remote_code)
        devices.append(device)
        return _FakeEmbedder()

    monkeypatch.setattr(cli, "build_embedder_for_model", _build)
    monkeypatch.setattr(cli, "rss_peak_bytes", lambda: 1_234_567)
    assert cli.main(["embed-check", "--model", "paraphrase-multilingual-MiniLM-L12-v2"]) == 0
    payload = json.loads(capsys.readouterr().out)
    assert payload == {
        "ok": True,
        "model": "paraphrase-multilingual-MiniLM-L12-v2",
        "dims": 384,
        "rss_peak_bytes": 1_234_567,
    }
    assert flags == [False], "sin el flag, remote code sigue desautorizado"
    assert devices == [None], "sin --device no se inventa ningún device"


def test_embed_check_bad_model_reports_e_model_invalid(
    capsys: pytest.CaptureFixture[str], monkeypatch: pytest.MonkeyPatch
) -> None:
    """Un repo que no es de embeddings ⇒ `ok: false` con `E_MODEL_INVALID`."""
    monkeypatch.setattr(cli, "CONTROL_PHRASE", "tepochcalli embedding check")

    def _boom(
        _model: str,
        _revision: str | None = None,
        *,
        trust_remote_code: bool = False,
        device: str | None = None,
    ) -> object:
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

    def _boom(
        _model: str,
        _revision: str | None = None,
        *,
        trust_remote_code: bool = False,
        device: str | None = None,
    ) -> object:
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

    def _boom(
        _model: str,
        _revision: str | None = None,
        *,
        trust_remote_code: bool = False,
        device: str | None = None,
    ) -> object:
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

    def _boom(
        _model: str,
        _revision: str | None = None,
        *,
        trust_remote_code: bool = False,
        device: str | None = None,
    ) -> object:
        raise UnexpectedError("x" * 400)

    monkeypatch.setattr(cli, "build_embedder_for_model", _boom)
    assert cli.main(["embed-check", "--model", "org/model"]) == 0
    payload = json.loads(capsys.readouterr().out)
    assert payload["ok"] is False
    assert payload["error_code"] == "E_MODEL_LOAD_FAILED"
    assert payload["detail"] == "x" * 300
    assert len(payload["detail"]) <= 300


def _fake_torch_cuda(
    monkeypatch: pytest.MonkeyPatch,
    *,
    available: bool = True,
    capability: tuple[int, int] = (6, 1),
    archs: list[str] | None = None,
    seen: list[int] | None = None,
    hip: str | None = None,
    gcn_arch: str | None = None,
) -> None:
    """Fake de `torch` (solo `torch.cuda`) para el precheck ADR-027/028."""

    def _capability(index: int) -> tuple[int, int]:
        if seen is not None:
            seen.append(index)
        return capability

    cuda = types.SimpleNamespace(
        is_available=lambda: available,
        get_device_capability=_capability,
        get_arch_list=lambda: list(archs or []),
        get_device_properties=lambda _index: types.SimpleNamespace(gcnArchName=gcn_arch),
        current_device=lambda: 0,
    )
    fake_torch = types.SimpleNamespace(cuda=cuda, version=types.SimpleNamespace(hip=hip))
    monkeypatch.setitem(sys.modules, "torch", fake_torch)


def _embedder_builder(calls: list[str | None]) -> object:
    """Doble de `build_embedder_for_model` que registra el device pedido."""

    class _FakeEmbedder:
        def encode(self, _text: str) -> list[float]:
            return [0.0] * 4

    def _build(
        _model: str,
        _revision: str | None = None,
        *,
        trust_remote_code: bool = False,
        device: str | None = None,
    ) -> _FakeEmbedder:
        calls.append(device)
        return _FakeEmbedder()

    return _build


_CU130_ARCHS = [
    "sm_75",
    "sm_80",
    "sm_86",
    "sm_89",
    "sm_90",
    "sm_100",
    "sm_120",
]


def test_cuda_arch_supported_mirrors_torch_interval_rule() -> None:
    """La regla es la de `DEVICE_REQUIREMENT` de torch 2.14.1 (intervalos+exclusiones)."""
    supported = cli._cuda_arch_supported
    assert supported(6, 1, _CU130_ARCHS) is False  # el fallo beta.13: cu130 sin sm_61
    assert supported(6, 1, _CU130_ARCHS + ["sm_60"]) is True  # intervalo 60 cubre 6.1
    assert supported(6, 2, ["sm_61"]) is False  # 6.2 excluido del intervalo 61
    assert supported(6, 2, ["sm_62"]) is True  # set exacto {62}
    assert supported(8, 9, ["sm_86"]) is True  # intervalo 86 cubre 8.9
    assert supported(8, 7, ["sm_86"]) is False  # 8.7 excluido
    assert supported(8, 7, ["sm_87"]) is True  # set exacto {87}
    assert supported(10, 1, ["sm_100"]) is False  # 10.1 excluido del intervalo 100
    assert supported(5, 3, ["sm_50"]) is False  # 5.3 excluido del intervalo 50
    assert supported(5, 3, ["sm_53"]) is True  # set exacto {53}
    assert supported(7, 5, ["sm_75"]) is True
    assert supported(12, 0, ["sm_120"]) is True
    assert supported(6, 1, []) is False  # build CPU: sin kernels
    assert supported(6, 1, ["sm_61a"]) is True  # sufijo `a` como en torch


def test_embed_check_cuda_without_kernels_is_device_unsupported(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """ADR-027: CC 6.1 con rueda cu130 ⇒ E_DEVICE_UNSUPPORTED y ni se construye."""
    calls: list[str | None] = []
    _fake_torch_cuda(monkeypatch, capability=(6, 1), archs=list(_CU130_ARCHS))
    monkeypatch.setattr(cli, "build_embedder_for_model", _embedder_builder(calls))

    payload = cli.cmd_embed_check("org/model", None, device="cuda")

    assert payload["ok"] is False
    assert payload["error_code"] == "E_DEVICE_UNSUPPORTED"
    assert calls == [], "el builder no debió construirse (SentenceTransformer intacto)"
    detail = str(payload["detail"])
    assert "6.1" in detail and "cu126" in detail and "device=cpu" in detail
    assert len(detail) <= 300


def test_embed_check_cuda_with_kernels_attempts_construction(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """CC 6.1 con sm_60 en la rueda (cu126) ⇒ se construye el embedder."""
    calls: list[str | None] = []
    _fake_torch_cuda(monkeypatch, capability=(6, 1), archs=_CU130_ARCHS + ["sm_60"])
    monkeypatch.setattr(cli, "build_embedder_for_model", _embedder_builder(calls))
    monkeypatch.setattr(cli, "rss_peak_bytes", lambda: 0)

    payload = cli.cmd_embed_check("org/model", None, device="cuda")

    assert payload["ok"] is True
    assert calls == ["cuda"]


def test_embed_check_cuda89_on_sm86_is_supported(monkeypatch: pytest.MonkeyPatch) -> None:
    """El intervalo sm_86 cubre el CC 8.9 (Ada) aunque no haya sm_89 pineado."""
    calls: list[str | None] = []
    _fake_torch_cuda(monkeypatch, capability=(8, 9), archs=["sm_86"])
    monkeypatch.setattr(cli, "build_embedder_for_model", _embedder_builder(calls))
    monkeypatch.setattr(cli, "rss_peak_bytes", lambda: 0)

    payload = cli.cmd_embed_check("org/model", None, device="cuda:2")

    assert payload["ok"] is True
    assert calls == ["cuda:2"]


def test_embed_check_cpu_device_skips_precheck(monkeypatch: pytest.MonkeyPatch) -> None:
    """Con device=cpu el precheck ni toca CUDA (aunque el fake diga disponible)."""
    calls: list[str | None] = []
    seen: list[int] = []
    _fake_torch_cuda(monkeypatch, capability=(6, 1), archs=[], seen=seen)
    monkeypatch.setattr(cli, "build_embedder_for_model", _embedder_builder(calls))
    monkeypatch.setattr(cli, "rss_peak_bytes", lambda: 0)

    payload = cli.cmd_embed_check("org/model", None, device="cpu")

    assert payload["ok"] is True
    assert calls == ["cpu"]
    assert seen == [], "sin device CUDA no se consulta la capability"


def test_embed_check_cuda_unavailable_is_device_unsupported(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Rueda CPU (`is_available()` False) + device cuda ⇒ tipado, sin construir.

    Beta.23: antes el precheck saltaba en silencio y la construcción moría
    aguas abajo como `E_MODEL_LOAD_FAILED` genérico (o `AssertionError` en
    el flow); ahora es `E_DEVICE_UNSUPPORTED` antes de construir.
    """
    calls: list[str | None] = []
    _fake_torch_cuda(monkeypatch, available=False, capability=(6, 1), archs=[])
    monkeypatch.setattr(cli, "build_embedder_for_model", _embedder_builder(calls))
    monkeypatch.setattr(cli, "rss_peak_bytes", lambda: 0)

    payload = cli.cmd_embed_check("org/model", None, device="cuda")

    assert payload["ok"] is False
    assert payload["error_code"] == "E_DEVICE_UNSUPPORTED"
    assert calls == [], "el builder no debió construirse (build sin CUDA)"
    assert "device=cpu" in str(payload["detail"])


def test_hip_arch_supported_membership_by_normalized_gfx() -> None:
    """ADR-028: la regla HIP es pertenencia gfx normalizada por `:` en minúsculas."""
    supported = cli._hip_arch_supported
    assert supported("gfx1100", ["gfx1100", "gfx942"]) is True
    assert supported("gfx1100:sramecc+", ["gfx1100"]) is True  # device con sufijo
    assert supported("gfx1100", ["gfx1100:sramecc+"]) is True  # arch list con sufijo
    assert supported("GFX1100", ["gfx1100"]) is True  # mayúsculas
    assert supported("gfx1012", ["gfx1100", "gfx942"]) is False
    assert supported("gfx1100", []) is False  # sin kernels HIP
    assert supported("", ["gfx1100"]) is False


def test_embed_check_hip_supported_gfx_proceeds(monkeypatch: pytest.MonkeyPatch) -> None:
    """HIP gfx1100 ∈ archs: se construye (la regla sm_ no debe bloquear ROCm)."""
    calls: list[str | None] = []
    _fake_torch_cuda(
        monkeypatch,
        hip="7.14.0",
        gcn_arch="gfx1100:sramecc+",
        archs=["gfx1100", "gfx942"],
    )
    monkeypatch.setattr(cli, "build_embedder_for_model", _embedder_builder(calls))
    monkeypatch.setattr(cli, "rss_peak_bytes", lambda: 0)

    payload = cli.cmd_embed_check("org/model", None, device="cuda")

    assert payload["ok"] is True
    assert calls == ["cuda"]


def test_embed_check_hip_unsupported_gfx_is_device_unsupported(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """HIP gfx1012 ∉ archs ⇒ E_DEVICE_UNSUPPORTED y builder intacto (ADR-028)."""
    calls: list[str | None] = []
    _fake_torch_cuda(
        monkeypatch,
        hip="7.14.0",
        gcn_arch="gfx1012",
        archs=[
            "gfx1100",
            "gfx942",
            "gfx90a",
            "gfx908",
            "gfx1030",
            "gfx1031",
            "gfx1032",
            "gfx1033",
            "gfx1034",
        ],
    )
    monkeypatch.setattr(cli, "build_embedder_for_model", _embedder_builder(calls))

    payload = cli.cmd_embed_check("org/model", None, device="cuda")

    assert payload["ok"] is False
    assert payload["error_code"] == "E_DEVICE_UNSUPPORTED"
    assert calls == [], "el builder no debió construirse"
    detail = str(payload["detail"])
    assert "gfx1012" in detail and "device=cpu" in detail
    assert len(detail) <= 300


def test_embed_check_hip_cpu_device_skips_precheck(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """HIP + device=cpu: precheck saltado aunque la gfx no esté en la rueda."""
    calls: list[str | None] = []
    _fake_torch_cuda(monkeypatch, hip="7.14.0", gcn_arch="gfx1012", archs=[])
    monkeypatch.setattr(cli, "build_embedder_for_model", _embedder_builder(calls))
    monkeypatch.setattr(cli, "rss_peak_bytes", lambda: 0)

    payload = cli.cmd_embed_check("org/model", None, device="cpu")

    assert payload["ok"] is True
    assert calls == ["cpu"]


def test_revision_no_sha_no_llega_a_red(monkeypatch: pytest.MonkeyPatch) -> None:
    """C5-T3: `--revision main` se rechaza en el CLI, sin llamar al materializador.

    El doble local sustituye `build_embedder_for_model`: si el guarda fallara,
    la lista `llamadas` dejaría constancia del primer connect (sin red real).
    """
    llamadas: list[tuple[str, str | None]] = []

    def _boom(
        model: str,
        revision: str | None = None,
        *,
        trust_remote_code: bool = False,
        device: str | None = None,
    ) -> object:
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
        cli,
        "build_embedder_for_model",
        lambda _model, _revision=None, **_kwargs: _FakeEmbedder(),
    )
    monkeypatch.setattr(cli, "rss_peak_bytes", lambda: 0)
    assert cli.cmd_embed_check("some-model")["ok"] is True
    assert seen == ["tepochcalli embedding check"]


def test_embed_check_import_does_not_pull_cocoindex_or_app() -> None:
    """S2: importar el CLI no arrastra el motor (arranque frío del gate).

    En subproceso limpio (esta sesión ya puede tener `app` importado por
    otros tests): ni `cocoindex` ni `tepochcalli_flow.app` en `sys.modules`
    tras importar `tepochcalli_flow.__main__`.
    """
    flow_dir = str(Path(cli.__file__).resolve().parents[1])
    env = {
        **os.environ,
        "PYTHONPATH": flow_dir + os.pathsep + os.environ.get("PYTHONPATH", ""),
    }
    code = (
        "import sys, tepochcalli_flow.__main__; "
        "print('cocoindex' in sys.modules, 'tepochcalli_flow.app' in sys.modules)"
    )
    out = subprocess.run(
        [sys.executable, "-c", code], capture_output=True, text=True, check=True, env=env
    ).stdout.strip()
    assert out == "False False"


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

    def _ensure(config: object, *, trust_remote_code: bool = False) -> Path:
        calls.append(config)
        return Path("/models/estable")

    class _FakeEmbedder:
        def encode(self, _text: str) -> list[float]:
            return [0.0] * 4

    monkeypatch.setattr(model_store, "ensure_local_model", _ensure)
    monkeypatch.setitem(
        sys.modules,
        "sentence_transformers",
        types.SimpleNamespace(SentenceTransformer=lambda _path, **_kwargs: _FakeEmbedder()),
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


# --- C6 W1: subclass de error de HF y sondeo de custom_code sin pesos --------------------


def test_incomplete_snapshot_error_classifies_as_download_by_mro() -> None:
    """`IncompleteSnapshotError` se clasifica por su base, sin añadir su nombre al frozenset.

    `huggingface_hub 1.33.0`: `IncompleteSnapshotError(LocalEntryNotFoundError)`.
    """
    assert "IncompleteSnapshotError" not in cli._DOWNLOAD_ERROR_NAMES
    assert issubclass(IncompleteSnapshotError, FileNotFoundError)
    exc = IncompleteSnapshotError("snapshot incompleto", "/tmp/snapshot")
    assert "LocalEntryNotFoundError" in {base.__name__ for base in type(exc).__mro__}
    assert cli.classify_hub_error(exc) == cli.ERROR_MODEL_DOWNLOAD_FAILED


SHA = "e8f8c211226b894fcb81acc59f3b34ba3efd5f42"


def test_probe_reports_custom_code_without_downloading_weights(
    capsys: pytest.CaptureFixture[str], monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    """Solo metadata: tag + `auto_map` + paths `.py`; `snapshot_download` NUNCA se llama."""
    from huggingface_hub import RepoFile

    config_file = tmp_path / "config.json"
    config_file.write_text('{"auto_map": {"AutoModel": "custom_model.MyModel"}}', encoding="utf-8")
    calls: list[str] = []

    class _FakeApi:
        def model_info(self, repo_id: str, revision: str) -> object:
            calls.append("model_info")
            return types.SimpleNamespace(tags=["custom_code"])

        def list_repo_tree(self, repo_id: str, **_kwargs: object) -> object:
            calls.append("list_repo_tree")
            return iter(
                [
                    RepoFile(path="config.json", size=10, oid="a"),
                    RepoFile(path="custom_model.py", size=20, oid="b"),
                    RepoFile(path="model.safetensors", size=999, oid="c"),
                    types.SimpleNamespace(path="subfolder"),  # no es RepoFile
                ]
            )

    def _download(repo_id: str, filename: str, **_kwargs: object) -> str:
        calls.append(f"file:{filename}")
        assert filename == "config.json", "solo el manifiesto, jamás los pesos"
        return str(config_file)

    def _forbidden(**_kwargs: object) -> None:
        raise AssertionError("snapshot_download descargaría pesos: prohibido en el sondeo")

    fake_hub = types.ModuleType("huggingface_hub")
    fake_hub.HfApi = _FakeApi  # type: ignore[attr-defined]
    fake_hub.RepoFile = RepoFile  # type: ignore[attr-defined]
    fake_hub.hf_hub_download = _download  # type: ignore[attr-defined]
    fake_hub.snapshot_download = _forbidden  # type: ignore[attr-defined]
    monkeypatch.setitem(sys.modules, "huggingface_hub", fake_hub)

    assert cli.main(["probe-custom-code", "--model", "org/custom", "--revision", SHA]) == 0
    out = capsys.readouterr().out
    assert out.count("\n") == 1, "una sola línea JSON para el wizard"
    assert json.loads(out) == {
        "ok": True,
        "custom_code": True,
        "py_files": ["custom_model.py"],
        "repo": "org/custom",
        "revision": SHA,
    }
    assert calls == ["model_info", "file:config.json", "list_repo_tree"]


def test_probe_downloads_config_into_a_temp_cache_not_the_global_one(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    """P1-c/ADR-017: el manifiesto baja a un caché TEMPORAL; `~/.cache` no se toca."""
    from huggingface_hub import RepoFile

    home = tmp_path / "home"
    home.mkdir()
    monkeypatch.setenv("HF_HOME", str(home))
    monkeypatch.setenv("HOME", str(home))
    config_file = tmp_path / "config.json"
    config_file.write_text("{}", encoding="utf-8")
    seen: dict[str, object] = {}

    class _FakeApi:
        def model_info(self, *_args: object, **_kwargs: object) -> object:
            return types.SimpleNamespace(tags=[])

        def list_repo_tree(self, *_args: object, **_kwargs: object) -> object:
            return iter([RepoFile(path="model.safetensors", size=1, oid="x")])

    def _download(_repo: str, filename: str, **kwargs: object) -> str:
        assert filename == "config.json"
        seen.update(kwargs)
        return str(config_file)

    fake_hub = types.ModuleType("huggingface_hub")
    fake_hub.HfApi = _FakeApi  # type: ignore[attr-defined]
    fake_hub.RepoFile = RepoFile  # type: ignore[attr-defined]
    fake_hub.hf_hub_download = _download  # type: ignore[attr-defined]
    monkeypatch.setitem(sys.modules, "huggingface_hub", fake_hub)

    cli._probe_hub_metadata("org/model", SHA)

    assert "cache_dir" in seen, "el probe debe pasar cache_dir a hf_hub_download"
    assert str(seen["cache_dir"]).startswith(tempfile.gettempdir())
    assert not list(home.iterdir()), "la caché global/HOME queda intacta"


@pytest.mark.parametrize(
    ("tags", "config", "expected"),
    [
        (frozenset({"custom_code"}), {}, True),
        (frozenset(), {"auto_map": {"AutoModel": "x.Y"}}, True),
        (frozenset(), {}, False),
    ],
)
def test_probe_custom_code_signal_is_tag_or_auto_map(
    monkeypatch: pytest.MonkeyPatch, tags: frozenset[str], config: dict[str, object], expected: bool
) -> None:
    """El booleano sale del tag HF o del `auto_map` del config.json, nunca de pesos."""
    monkeypatch.setattr(cli, "_probe_hub_metadata", lambda _model, _rev: (tags, config, []))
    assert cli.cmd_probe_custom_code("org/model", SHA) == {
        "ok": True,
        "custom_code": expected,
        "py_files": [],
        "repo": "org/model",
        "revision": SHA,
    }


def test_probe_revision_no_sha_fails_before_any_metadata_call(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """El guarda de SHA40 se aplica también al sondeo, sin un solo connect."""

    def _forbidden(_model: str, _rev: str) -> object:
        raise AssertionError("el sondeo no debió tocar la red")

    monkeypatch.setattr(cli, "_probe_hub_metadata", _forbidden)
    assert cli.cmd_probe_custom_code("org/model", "main") == {
        "ok": False,
        "error": cli.ERROR_MODEL_INVALID,
        "detail": "revision must be a 40-hex commit SHA, never a branch or tag",
    }


def test_probe_failure_uses_the_existing_error_channel(monkeypatch: pytest.MonkeyPatch) -> None:
    """Un fallo de metadata ⇒ `{ok, error, detail}` con la taxonomía del gate."""

    class HfHubHTTPError(Exception):
        """Doble del error HTTP de HF (v1.33.0)."""

    def _boom(_model: str, _rev: str) -> object:
        raise HfHubHTTPError("Hub no disponible")

    monkeypatch.setattr(cli, "_probe_hub_metadata", _boom)
    assert cli.cmd_probe_custom_code("org/model", SHA) == {
        "ok": False,
        "error": cli.ERROR_MODEL_DOWNLOAD_FAILED,
        "detail": "Hub no disponible",
    }


def test_trust_remote_code_flag_reaches_the_loader_without_changing_the_json(
    capsys: pytest.CaptureFixture[str], monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    """`--trust-remote-code` es el ÚNICO camino a `trust_remote_code=True` (consentimiento Rust)."""
    from tepochcalli_flow import config as flow_config
    from tepochcalli_flow import model_store

    monkeypatch.setenv("TEPOCHCALLI_VAULT_ROOT", str(tmp_path))
    monkeypatch.setattr(flow_config.Config, "apply_model_cache_env", lambda _self: None)
    candidates: list[object] = []
    consents: list[bool] = []
    loaded: list[tuple[str, bool, str | None]] = []

    def _ensure(config: object, *, trust_remote_code: bool = False) -> Path:
        candidates.append(config)
        consents.append(trust_remote_code)
        return Path("/models/estable")

    class _FakeSentenceTransformer:
        def __init__(
            self,
            path: str,
            *,
            trust_remote_code: bool = False,
            device: str | None = None,
        ) -> None:
            loaded.append((path, trust_remote_code, device))

        def encode(self, _text: str) -> list[float]:
            return [0.0] * 8

    monkeypatch.setattr(model_store, "ensure_local_model", _ensure)
    monkeypatch.setitem(
        sys.modules,
        "sentence_transformers",
        types.SimpleNamespace(SentenceTransformer=_FakeSentenceTransformer),
    )
    monkeypatch.setattr(cli, "rss_peak_bytes", lambda: 0)

    assert (
        cli.main(["embed-check", "--model", "org/x", "--revision", SHA, "--trust-remote-code"]) == 0
    )
    assert json.loads(capsys.readouterr().out) == {
        "ok": True,
        "model": "org/x",
        "dims": 8,
        "rss_peak_bytes": 0,
    }
    assert candidates[0].embedding.trust_remote_code is True  # type: ignore[attr-defined]
    assert consents == [True], "el consentimiento por corrida gobierna la descarga, no el TOML"
    assert loaded == [("/models/estable", True, None)]


def test_device_flag_reaches_the_loader_kwargs(
    capsys: pytest.CaptureFixture[str], monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    """ADR-026: `--device` del wizard llega a `SentenceTransformer(device=...)`."""
    from tepochcalli_flow import config as flow_config
    from tepochcalli_flow import model_store

    monkeypatch.setenv("TEPOCHCALLI_VAULT_ROOT", str(tmp_path))
    monkeypatch.setattr(flow_config.Config, "apply_model_cache_env", lambda _self: None)
    seen: list[dict[str, object]] = []

    class _FakeSentenceTransformer:
        def __init__(self, _path: str, **kwargs: object) -> None:
            seen.append(kwargs)

        def encode(self, _text: str) -> list[float]:
            return [0.0] * 8

    monkeypatch.setattr(
        model_store,
        "ensure_local_model",
        lambda _config, *, trust_remote_code: Path("/models/estable"),
    )
    monkeypatch.setitem(
        sys.modules,
        "sentence_transformers",
        types.SimpleNamespace(SentenceTransformer=_FakeSentenceTransformer),
    )
    monkeypatch.setattr(cli, "rss_peak_bytes", lambda: 0)
    # Beta.23: con la rueda CPU real el precheck ya no salta en silencio —
    # este test aisla que el flag llega al loader, con un CUDA fake soportado.
    _fake_torch_cuda(monkeypatch, capability=(8, 0), archs=["sm_80"])

    assert (
        cli.main(["embed-check", "--model", "org/x", "--revision", SHA, "--device", "cuda:1"]) == 0
    )
    assert json.loads(capsys.readouterr().out)["ok"] is True
    assert seen == [{"trust_remote_code": False, "device": "cuda:1"}]


def test_embed_check_offline_complete_snapshot_ok_hub_never_called(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    """Con snapshot completo y entorno offline, el gate no toca el hub.

    Beta.13: `ensure_local_model` devuelve el estable local y ninguna
    costura de hub (tree/dry-run/snapshot) se ejecuta jamás.
    """
    from tepochcalli_flow import config as flow_config
    from tepochcalli_flow import model_store

    sha = "e8f8c211226b894fcb81acc59f3b34ba3efd5f42"
    monkeypatch.setenv("TEPOCHCALLI_VAULT_ROOT", str(tmp_path))
    monkeypatch.setenv("HF_HUB_OFFLINE", "1")
    monkeypatch.setenv("TRANSFORMERS_OFFLINE", "1")
    monkeypatch.setattr(flow_config.Config, "apply_model_cache_env", lambda _self: None)

    stable = tmp_path / ".tepochcalli" / "models" / f"org__custom-model@{sha}"
    stable.mkdir(parents=True)
    (stable / "config.json").write_text("{}", encoding="utf-8")
    (stable / "model.safetensors").write_bytes(b"pesos")

    def _boom(*_args: object, **_kwargs: object) -> object:
        raise AssertionError("snapshot completo + offline: el hub no se toca")

    monkeypatch.setattr(model_store, "hub_tree_paths", _boom)
    monkeypatch.setattr(model_store, "_hub_dry_run", _boom)
    monkeypatch.setattr(model_store, "_hub_snapshot", _boom)

    loaded: list[str] = []

    class _FakeSentenceTransformer:
        def __init__(self, path: str, **_kwargs: object) -> None:
            loaded.append(path)

        def encode(self, _text: str) -> list[float]:
            return [0.0] * 8

    monkeypatch.setitem(
        sys.modules,
        "sentence_transformers",
        types.SimpleNamespace(SentenceTransformer=_FakeSentenceTransformer),
    )
    monkeypatch.setattr(cli, "rss_peak_bytes", lambda: 0)

    payload = cli.cmd_embed_check("org/custom-model", sha)

    assert payload["ok"] is True
    assert payload["dims"] == 8
    assert loaded == [str(stable)], "carga el snapshot local estable, nada de red"

    from huggingface_hub.errors import LocalEntryNotFoundError

    assert cli.classify_hub_error(LocalEntryNotFoundError("sin snapshot")) == (
        cli.ERROR_MODEL_DOWNLOAD_FAILED
    ), "el rechazo offline del gate se clasifica como fallo de descarga"
