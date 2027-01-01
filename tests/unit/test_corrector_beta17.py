"""beta.17 corrector (Phase 5): assigned C1, I1, I3, I4, M1, L1, L3 and minors.

Each test names its finding: robust urlparse+port (C1), TOCTOU re-hash (I1),
embed timeout with no overlap (I3), bounded incremental sealing (I4), key scrub
in the write path (M1), log permissions (L1), revalidated worker+minimal env
(L3), scope of config degradation, and shared cause vocabulary
(probe ⇄ embedder).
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


# --- C1: urlparse never raises; valid port 1..65535 ---------------------------


@pytest.mark.parametrize(
    "base",
    [
        "https://[::1/v1",  # Unclosed IPv6: urlparse.hostname raises ValueError
        "https://／example.com/v1",  # ／ NFKC: disguised separator in the netloc
        "https://host:99999/v1",  # out-of-range port
        "https://host:abc/v1",  # non-numeric port: .port raises ValueError
        "https://host:0/v1",  # unusable port 0
    ],
)
def test_c1_malformed_netlocs_degrade_to_none_without_raising(
    tmp_path: Path, base: str, caplog: pytest.LogCaptureFixture
) -> None:
    """C1: hostile netlocs ⇒ degraded `none` + warning; `load_config` never raises."""
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")

    cfg = _load(
        tmp_path,
        f'provider = "litellm"\nmodel = "id-pelado"\napi_base = "{base}"\n',
    )

    assert cfg.embedding.provider == "none"
    assert "api_base" in caplog.text


def test_c1_valid_port_still_accepted(tmp_path: Path) -> None:
    """C1 guard: an https base with an explicit valid port is still accepted."""
    cfg = _load(
        tmp_path,
        'provider = "litellm"\nmodel = "id-pelado"\napi_base = "https://host:8443/v1"\n',
    )

    assert cfg.embedding.provider == "litellm"
    assert cfg.embedding.api_base == "https://host:8443/v1"


# --- Minor config: invalid ones only degrade in litellm ----------------------------


def test_config_bad_api_fields_ignored_outside_litellm(tmp_path: Path) -> None:
    """Minor: bad `api_base`/`api_version` in local/none do not lose the embedder."""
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


# --- Shared cause vocabulary + probe timeout ------------------------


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
    """Minor: the same matrix gives the same token in flow (probe) and in MCP (embedder)."""
    assert flow_config.provider_cause_token(exc) == token
    assert embedder._provider_cause(exc) == token
    assert flow_cli._probe_cause(exc) == token  # type: ignore[arg-type]


def test_probe_passes_shared_timeout_to_the_call() -> None:
    """Minor: `cmd_embed_probe` passes `timeout=120` (shared constant) to the call."""
    seen: dict[str, object] = {}

    def fake_embed(**kwargs: object) -> object:
        seen.update(kwargs)
        return SimpleNamespace(data=[{"embedding": [0.0]}])

    payload = flow_cli.cmd_embed_probe("modelo/x", FAKE_KEY, "", embed_fn=fake_embed)

    assert payload["ok"] is True
    assert seen["timeout"] == flow_config.EMBED_TIMEOUT_SECONDS == 120.0


# --- I1: TOCTOU re-hash of the core -----------------------------------------------


def test_i1_verify_content_hash_detects_change(tmp_path: Path) -> None:
    """I1: the re-computed digest rules — if it differs from the received one, typed failure."""
    from tepochcalli_flow.app import _sha256_file, _verify_content_hash
    from tepochcalli_flow.parsers import ExtractionError

    target = tmp_path / "fichero.md"
    target.write_text("contenido original", encoding="utf-8")
    expected = _sha256_file(target)
    _verify_content_hash(target, expected)  # unchanged: does not raise

    target.write_text("contenido cambiado tras el hash", encoding="utf-8")
    with pytest.raises(ExtractionError):
        _verify_content_hash(target, expected)


# --- I3: embed timeout with no overlap (lock inside the loop) ----------------------


class _HangingOp:
    """Fake op hung until `release`: counts loads and maximum activity."""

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
    """I3: the 1st call expires by timeout (timeout cause); the 2nd waits its turn and succeeds."""
    monkeypatch.setattr(embedder, "EMBED_TIMEOUT", 0.3)
    op = _HangingOp()
    cut = embedder.api_cut(op, api_key=FAKE_KEY, env_name_api_key="API_KEY_ENV_FALSA")
    executor = ThreadPoolExecutor(max_workers=2)
    try:
        with pytest.raises(embedder.EmbedderApiError) as exc_info:
            executor.submit(cut, "primera").result(timeout=10)
        assert exc_info.value.cause == "timeout"
        assert op.started.wait(timeout=10), "the 1st coroutine is still in flight after the timeout"

        monkeypatch.setattr(embedder, "EMBED_TIMEOUT", 10.0)  # 2nd waits its turn
        second = executor.submit(cut, "segunda")
        time.sleep(0.3)
        assert not second.done(), "the 2nd waits for the loop lock, with no overlap"
        assert op.max_active == 1

        op.release.set()
        assert second.result(timeout=10) == [1.0, 2.0]
        assert op.loads == 2  # one execution per call (the 1st never finished its op)
        assert op.max_active == 1, "there were never two embeds in flight at once"
    finally:
        op.release.set()
        executor.shutdown(wait=True)


# --- I4: bounded incremental sealing ----------------------------------------------


def test_i4_seal_consuming_cores_seals_in_completion_order() -> None:
    """I4: sealing per completed core (completion order, not list order) with bounded.

    concurrency.
    """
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

    assert sealed == ["rapido", "medio", "lento"], "sealed in completion order"
    assert max_active <= 3


# --- M1: key scrub in the write path ----------------------------------------


def test_m1_component_failure_log_scrubs_the_resolved_key(
    monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    """M1: the failure handler never logs the resolved key (it stays `***`)."""
    from tepochcalli_flow import app as flow_app

    monkeypatch.setattr(flow_app, "_WRITE_API_KEY", FAKE_KEY, raising=False)
    exc = RuntimeError(f"proveedor rechazó la clave {FAKE_KEY} en la petición")
    ctx = SimpleNamespace(stable_path="00-resources/fichero.pdf")

    with caplog.at_level(logging.ERROR, logger="tepochcalli_flow.app"):
        flow_app._observe_component_failure(exc, ctx)  # type: ignore[arg-type]

    assert FAKE_KEY not in caplog.text
    assert "***" in caplog.text


# --- L1: persistent-log permissions ----------------------------------------------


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
    """L1: `.tepochcalli/logs` 0700 and the file 0600 (pre-created before the handler)."""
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
    """L1: a preexisting 0755 directory is tightened to 0700 at startup."""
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
    """Minor __main__: a ValueError opening the log degrades to stderr-only, with no crash."""
    import tepochcalli_mcp.__main__ as mcp_main

    monkeypatch.setenv("TEPOCHCALLI_VAULT_ROOT", str(tmp_path))

    class _Boom:
        def __init__(self, *_args: object, **_kwargs: object) -> None:
            raise ValueError("nombre de fichero inválido")

    monkeypatch.setattr(mcp_main, "RotatingFileHandler", _Boom)
    monkeypatch.setattr(mcp_main.server, "run", lambda: None)

    mcp_main.main()  # must not raise


# --- L3: worker revalidates root/source and spawns with a minimal env -----------------------


def test_l3_worker_rejects_local_path_outside_the_vault(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """L3: in local mode the child revalidates the root even if the spec skips it."""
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
    """L3: in source mode the child reuses `validate_source_uri` before converting."""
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


def test_l3_worker_protocol_survives_library_stderr_noise() -> None:
    """L3: onnxruntime's PCI warning on CI runners must not mask `VAULTPATH:`."""
    stderr = (
        "[W:onnxruntime:Default, device_discovery.cc:95 GetPciBusId] Skipping pci_bus_id\n"
        "VAULTPATH:path outside the vault root\n"
    )

    error = convert_worker._worker_error(stderr, 4)

    assert error.kind == "VaultPathError"
    assert error.message == "path outside the vault root"


def test_l3_worker_spawn_env_excludes_parent_sentinel(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """L3: the child is born with an allowlist minimal env — the parent's sentinel does.

    not travel.
    """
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
