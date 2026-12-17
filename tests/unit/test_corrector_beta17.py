"""Corrector beta.17 (Phase 5): C1, I1, I3, I4, M1, L1, L3 y minors asignados.

Cada test nombra el hallazgo: urlparse robusto+puerto (C1), re-hash TOCTOU (I1),
timeout de embed sin solapar (I3), sellado incremental acotado (I4), scrub de
clave en el write path (M1), permisos del log (L1), worker revalidado+env
mínimo (L3), alcance del degradado de config, y vocabulario compartido de
causas (probe ⇄ embedder).
"""

from __future__ import annotations

import asyncio
import logging
import os
import stat
import sys
import threading
import time
from collections.abc import Iterator
from concurrent.futures import ThreadPoolExecutor
from logging.handlers import RotatingFileHandler
from pathlib import Path
from types import SimpleNamespace

import pytest
from tepochcalli_flow import __main__ as flow_cli
from tepochcalli_flow import config as flow_config
from tepochcalli_mcp import convert_worker, embedder

FAKE_KEY = "sk-corrector-clave-que-no-debe-loguearse"
CONFIG_RELPATH = Path(".tepochcalli/tepochcalli.toml")


def _load(tmp_path: Path, embedding_lines: str) -> flow_config.Config:
    path = tmp_path / CONFIG_RELPATH
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        "[embedding]\n" + embedding_lines,
        encoding="utf-8",
    )
    return flow_config.load_config(tmp_path)


# --- C1: urlparse nunca lanza; puerto válido 1..65535 ---------------------------


@pytest.mark.parametrize(
    "base",
    [
        "https://[::1/v1",  # IPv6 sin cerrar: urlparse.hostname lanza ValueError
        "https://／example.com/v1",  # ／ NFKC: separador disfrazado en el netloc
        "https://host:99999/v1",  # puerto fuera de rango
        "https://host:abc/v1",  # puerto no numérico: .port lanza ValueError
        "https://host:0/v1",  # puerto 0 no utilizable
    ],
)
def test_c1_malformed_netlocs_degrade_to_none_without_raising(
    tmp_path: Path, base: str, caplog: pytest.LogCaptureFixture
) -> None:
    """C1: netlocs hostiles ⇒ degradado `none` + warning; `load_config` jamás lanza."""
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")

    cfg = _load(
        tmp_path,
        f'provider = "litellm"\nmodel = "id-pelado"\napi_base = "{base}"\n',
    )

    assert cfg.embedding.provider == "none"
    assert "api_base" in caplog.text


def test_c1_valid_port_still_accepted(tmp_path: Path) -> None:
    """C1 guarda: base https con puerto válido explícito sigue aceptándose."""
    cfg = _load(
        tmp_path,
        'provider = "litellm"\nmodel = "id-pelado"\napi_base = "https://host:8443/v1"\n',
    )

    assert cfg.embedding.provider == "litellm"
    assert cfg.embedding.api_base == "https://host:8443/v1"


# --- Minor config: inválidos solo degradan en litellm ----------------------------


def test_config_bad_api_fields_ignored_outside_litellm(tmp_path: Path) -> None:
    """Minor: `api_base`/`api_version` malos en local/none no pierden el embedder."""
    revision = "a" * 40
    local = _load(
        tmp_path,
        'provider = "local"\nmodel = "org/modelo"\n'
        f'revision = "{revision}"\n'
        'api_base = "https://host:99999/v1"\napi_version = "con espacios"\n',
    )
    assert local.embedding.provider == "local"

    none_cfg = _load(
        tmp_path,
        'provider = "none"\nmodel = "id"\napi_base = "https://[::1/v1"\n',
    )
    assert none_cfg.embedding.provider == "none"


# --- Vocabulario compartido de causas + timeout del probe ------------------------


def _status_error(name: str, status: int | None) -> BaseException:
    namespace: dict[str, object] = {"status_code": status} if status is not None else {}
    return type(name, (Exception,), namespace)("fallo")


@pytest.mark.parametrize(
    ("exc", "token"),
    [
        (_status_error("ProviderAuth", 401), "auth"),
        (_status_error("ProviderNotFound", 404), "not_found"),
        (_status_error("BadRequestError", None), "bad_request"),
        (_status_error("ProviderRateLimit", 429), "rate_limited"),
        (TimeoutError("tardó"), "timeout"),
        (ConnectionError("sin ruta"), "network"),
    ],
)
def test_shared_cause_vocabulary_parity(exc: BaseException, token: str) -> None:
    """Minor: la misma matriz da el mismo token en flow (probe) y en MCP (embedder)."""
    assert flow_config.provider_cause_token(exc) == token
    assert embedder._provider_cause(exc) == token
    assert flow_cli._probe_cause(exc) == token  # type: ignore[arg-type]


def test_probe_passes_shared_timeout_to_the_call() -> None:
    """Minor: `cmd_embed_probe` pasa `timeout=120` (constante compartida) a la llamada."""
    seen: dict[str, object] = {}

    def fake_embed(**kwargs: object) -> object:
        seen.update(kwargs)
        return SimpleNamespace(data=[{"embedding": [0.0]}])

    payload = flow_cli.cmd_embed_probe("modelo/x", FAKE_KEY, "", embed_fn=fake_embed)

    assert payload["ok"] is True
    assert seen["timeout"] == flow_config.EMBED_TIMEOUT_SECONDS == 120.0


# --- I1: re-hash TOCTOU del núcleo -----------------------------------------------


def test_i1_verify_content_hash_detects_change(tmp_path: Path) -> None:
    """I1: el digest re-computado manda — si difiere del recibido, fallo tipado."""
    from tepochcalli_flow.app import _sha256_file, _verify_content_hash
    from tepochcalli_flow.parsers import ExtractionError

    target = tmp_path / "fichero.md"
    target.write_text("contenido original", encoding="utf-8")
    expected = _sha256_file(target)
    _verify_content_hash(target, expected)  # sin cambio: no lanza

    target.write_text("contenido cambiado tras el hash", encoding="utf-8")
    with pytest.raises(ExtractionError):
        _verify_content_hash(target, expected)


# --- I3: timeout de embed sin solapar (lock dentro del loop) ----------------------


class _HangingOp:
    """Op falsa colgada hasta `release`: cuenta cargas y actividad máxima."""

    def __init__(self) -> None:
        self._lock = threading.Lock()
        self.started = threading.Event()
        self.release = threading.Event()
        self.loads = 0
        self.active = 0
        self.max_active = 0

    async def embed(self, text: str) -> object:
        with self._lock:
            self.loads += 1
            self.active += 1
            self.max_active = max(self.max_active, self.active)
        self.started.set()
        try:
            await asyncio.to_thread(self.release.wait)
            return [1.0, 2.0]
        finally:
            with self._lock:
                self.active -= 1


def test_i3_embed_timeout_types_and_next_call_queues_without_overlap(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """I3: 1ª llamada vence por timeout (cause timeout); la 2ª espera su turno y triunfa."""
    monkeypatch.setattr(embedder, "EMBED_TIMEOUT", 0.3)
    op = _HangingOp()
    cut = embedder.api_cut(op, api_key=FAKE_KEY, env_name_api_key="API_KEY_ENV_FALSA")
    executor = ThreadPoolExecutor(max_workers=2)
    try:
        with pytest.raises(embedder.EmbedderApiError) as exc_info:
            executor.submit(cut, "primera").result(timeout=10)
        assert exc_info.value.cause == "timeout"
        assert op.started.wait(timeout=10), "la 1ª corrutina sigue en vuelo tras el timeout"

        monkeypatch.setattr(embedder, "EMBED_TIMEOUT", 10.0)  # la 2ª espera turno, no vence
        second = executor.submit(cut, "segunda")
        time.sleep(0.3)
        assert not second.done(), "la 2ª espera el lock del loop, sin solapar"
        assert op.max_active == 1

        op.release.set()
        assert second.result(timeout=10) == [1.0, 2.0]
        assert op.loads == 2  # una ejecución por llamada (la 1ª nunca terminó su op)
        assert op.max_active == 1, "nunca hubo dos embeds en vuelo a la vez"
    finally:
        op.release.set()
        executor.shutdown(wait=True)


# --- I4: sellado incremental acotado ----------------------------------------------


def test_i4_seal_consuming_cores_seals_in_completion_order() -> None:
    """I4: se sella por núcleo completado (orden de fin, no de lista) con concurrencia acotada."""
    from tepochcalli_flow.app import _seal_consuming_cores

    delays = {"lento": 0.30, "rapido": 0.05, "medio": 0.15}
    active = 0
    max_active = 0
    lock = threading.Lock()
    sealed: list[str] = []

    async def load_one(work: str) -> tuple[str, str]:
        nonlocal active, max_active
        with lock:
            active += 1
            max_active = max(max_active, active)
        try:
            await asyncio.sleep(delays[work])
            return work, f"payload:{work}"
        finally:
            with lock:
                active -= 1

    async def seal_batch(key: str, result: str) -> None:
        sealed.append(key)

    works = ["lento", "rapido", "medio"]
    asyncio.run(
        _seal_consuming_cores(
            works,
            lambda work: load_one(work),
            seal_batch,
            max_inflight=3,
        )
    )

    assert sealed == ["rapido", "medio", "lento"], "sellado en orden de finalización"
    assert max_active <= 3


# --- M1: scrub de la clave en el write path ----------------------------------------


def test_m1_component_failure_log_scrubs_the_resolved_key(
    monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    """M1: el handler de fallos jamás loguea la clave resuelta (queda `***`)."""
    from tepochcalli_flow import app as flow_app

    monkeypatch.setattr(flow_app, "_WRITE_API_KEY", FAKE_KEY, raising=False)
    exc = RuntimeError(f"proveedor rechazó la clave {FAKE_KEY} en la petición")
    ctx = SimpleNamespace(stable_path="00-resources/fichero.pdf")

    with caplog.at_level(logging.ERROR, logger="tepochcalli_flow.app"):
        flow_app._observe_component_failure(exc, ctx)  # type: ignore[arg-type]

    assert FAKE_KEY not in caplog.text
    assert "***" in caplog.text


# --- L1: permisos del log persistente ----------------------------------------------


@pytest.fixture(autouse=True)
def _restore_root_handlers() -> Iterator[None]:
    root = logging.getLogger()
    before = list(root.handlers)
    yield
    for handler in list(root.handlers):
        if handler not in before:
            root.removeHandler(handler)
            if isinstance(handler, RotatingFileHandler):
                handler.close()
    root.handlers[:] = before


@pytest.mark.skipif(os.name != "posix", reason="modos POSIX")
def test_l1_log_dir_and_file_modes_are_restrictive(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """L1: `.tepochcalli/logs` 0700 y el fichero 0600 (pre-creado antes del handler)."""
    import tepochcalli_mcp.__main__ as mcp_main

    monkeypatch.setenv("TEPOCHCALLI_VAULT_ROOT", str(tmp_path))
    monkeypatch.setattr(mcp_main.server, "run", lambda: None)

    mcp_main.main()

    logs_dir = tmp_path / ".tepochcalli" / "logs"
    log_file = logs_dir / "tepochcalli-rag.log"
    assert stat.S_IMODE(logs_dir.stat().st_mode) == 0o700
    assert stat.S_IMODE(log_file.stat().st_mode) == 0o600


@pytest.mark.skipif(os.name != "posix", reason="modos POSIX")
def test_l1_preexisting_loose_dir_is_tightened(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """L1: un directorio preexistente 0755 se aprieta a 0700 al arrancar."""
    import tepochcalli_mcp.__main__ as mcp_main

    logs_dir = tmp_path / ".tepochcalli" / "logs"
    logs_dir.mkdir(parents=True)
    logs_dir.chmod(0o755)
    monkeypatch.setenv("TEPOCHCALLI_VAULT_ROOT", str(tmp_path))
    monkeypatch.setenv("TEPOCHCALLI_ROOT", "sentinel")
    monkeypatch.delenv("TEPOCHCALLI_ROOT")
    monkeypatch.setattr(mcp_main.server, "run", lambda: None)

    mcp_main.main()

    assert stat.S_IMODE(logs_dir.stat().st_mode) == 0o700


def test_main_logging_degrades_on_value_error_too(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Minor __main__: un ValueError al abrir el log degrada a solo-stderr, sin crash."""
    import tepochcalli_mcp.__main__ as mcp_main

    monkeypatch.setenv("TEPOCHCALLI_VAULT_ROOT", str(tmp_path))

    class _Boom:
        def __init__(self, *_args: object, **_kwargs: object) -> None:
            raise ValueError("nombre de fichero inválido")

    monkeypatch.setattr(mcp_main, "RotatingFileHandler", _Boom)
    monkeypatch.setattr(mcp_main.server, "run", lambda: None)

    mcp_main.main()  # no debe lanzar


# --- L3: worker revalida raíz/fuente y spawn con env mínimo -----------------------


def test_l3_worker_rejects_local_path_outside_the_vault(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """L3: en modo local el hijo revalida la raíz aunque el spec la salte."""
    vault = tmp_path / "vault"
    vault.mkdir()
    outside = tmp_path / "fuera.txt"
    outside.write_text("secreto fuera del vault\n", encoding="utf-8")
    monkeypatch.setenv("TEPOCHCALLI_VAULT_ROOT", str(vault))

    async def run() -> str:
        return await convert_worker.run_conversion(
            {
                "mode": "local",
                "path": str(outside),
                "source_uri": str(outside),
                "extension_hint": "",
            }
        )

    with pytest.raises(convert_worker.ConvertWorkerError) as exc_info:
        asyncio.run(run())
    assert exc_info.value.kind == "VaultPathError"


def test_l3_worker_rejects_source_uri_outside_the_vault(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """L3: en modo source el hijo reutiliza `validate_source_uri` antes de convertir."""
    vault = tmp_path / "vault"
    vault.mkdir()
    outside = tmp_path / "fuera.md"
    outside.write_text("# fuera\n", encoding="utf-8")
    monkeypatch.setenv("TEPOCHCALLI_VAULT_ROOT", str(vault))

    async def run() -> str:
        return await convert_worker.run_conversion({"mode": "source", "uri": outside.as_uri()})

    with pytest.raises(convert_worker.ConvertWorkerError) as exc_info:
        asyncio.run(run())
    assert exc_info.value.kind == "VaultPathError"


def test_l3_worker_spawn_env_excludes_parent_sentinel(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """L3: el hijo nace con env mínimo allowlist — la centinela del padre no viaja."""
    monkeypatch.setenv("CORRECTOR_SENTINEL", "no-debe-viajar")
    code = (
        "import json, os, sys; "
        "spec = json.loads(sys.stdin.read()); "
        "open(spec['out'], 'w', encoding='utf-8').write("
        "os.environ.get('CORRECTOR_SENTINEL', 'absent'))"
    )

    async def run() -> str:
        return await convert_worker.run_conversion(
            {"mode": "fake"}, command=[sys.executable, "-c", code]
        )

    assert asyncio.run(run()) == "absent"
