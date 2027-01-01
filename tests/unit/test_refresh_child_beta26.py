"""Beta.26 T05 (W3): local writes belong to a child that exits (D-5).

Seams under test (all fakes, no real model/GPU load):

* `server._refresh_once` with `provider="local"` must spawn the flow refresh
  CLI in a child (`subprocess.Popen`, the swap-rebuild fake pattern) and must
  NEVER call the in-process `refresh_blocking` (here it explodes on call).
* The read model is released BEFORE the child spawns (shared call-order list:
  backend release vs `Popen` spawn).
* Child rc!=0 classification: the D-4 VRAM line ⇒ `E_INSUFFICIENT_VRAM`, the
  typed latency line ⇒ `E_PROVIDER_LATENCY`, a device-unsupported signature
  ⇒ `E_INSUFFICIENT_VRAM`/`device_unavailable` (S1, 2026-12-29: never
  `E_MODEL_INVALID` for a device failure), anything else ⇒ a
  bare `RuntimeError` (INTERNAL upstream, never a mismatch).
* `provider="litellm"` stays in-process (fake `refresh_blocking` called, no
  `Popen` at all).
* `add_source`'s route (`_refresh_configured`, local) rides the child with
  `--no-latency-gate` and one `--root` per configured root.
"""

from __future__ import annotations

import contextlib
import json
import signal
import subprocess
import sys
import types
from collections.abc import Iterator
from dataclasses import dataclass, field
from pathlib import Path

import pytest
from tepochcalli_flow.config import Config, load_config
from tepochcalli_flow.vram import InsufficientVramError
from tepochcalli_mcp import embedder, refresh_child, refresh_state, server

_SHA40 = "a" * 40
_LOCAL_TOML = (
    f'[embedding]\nprovider = "local"\nmodel = "m"\nrevision = "{_SHA40}"\ndevice = "cpu"\n'
)
_LITELLM_TOML = '[embedding]\nprovider = "litellm"\nmodel = "openai/x"\n'


@pytest.fixture(autouse=True)
def _reset_refresh_state() -> Iterator[None]:
    """Isolate the parent-side refresh-cause state between tests."""
    refresh_state.clear_refresh_cause()
    yield
    refresh_state.clear_refresh_cause()


class _FakeBackend:
    """`_backend()` double: records release calls in the shared order list."""

    def __init__(self, config: Config, order: list[str]) -> None:
        self.config = config
        self.expected_model = config.embedding.model
        self._order = order

    def release_read_model(self) -> None:
        self._order.append("release")

    def write_residency(self) -> contextlib.AbstractContextManager[None]:
        self.release_read_model()
        return contextlib.nullcontext()

    def release_if_idle(self) -> None:
        self._order.append("idle")

    async def index_models(self) -> set[str]:
        return {self.config.embedding.model} if self.config.embedding.model else set()


@dataclass
class _FakeReport:
    """Substitute of `RefreshReport` for `asdict` (litellm in-process path)."""

    scanned: int = 1
    indexed: int = 1
    skipped: int = 0
    elapsed_ms: int = 1
    locked: bool = False
    roots: list[str] = field(default_factory=lambda: ["00-resources"])


class _FakeChild:
    """Fake refresh child: pid + `communicate`, shaped like the T02 fake."""

    def __init__(self, stdout_text: str = "", stderr_text: str = "", returncode: int = 0) -> None:
        self.pid = 4242
        self.returncode = returncode
        self._stdout = stdout_text
        self._stderr = stderr_text
        self.killed = False
        self.communicate_timeouts: list[object] = []

    def communicate(self, timeout: object = None) -> tuple[str, str]:
        self.communicate_timeouts.append(timeout)
        return self._stdout, self._stderr

    def kill(self) -> None:
        self.killed = True

    def wait(self, timeout: object = None) -> int:
        return self.returncode


def _explode(*_args: object, **_kwargs: object) -> None:
    raise AssertionError("the parent must never call refresh_blocking for a local provider")


def _wire(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    *,
    toml_body: str,
    order: list[str],
    refresh_blocking: object = _explode,
) -> _FakeBackend:
    """Preset the composition-root seams `_refresh_once` consumes (lifecycle harness)."""
    (tmp_path / ".tepochcalli").mkdir(parents=True, exist_ok=True)
    (tmp_path / ".tepochcalli" / "tepochcalli.toml").write_text(toml_body, encoding="utf-8")
    (tmp_path / "00-resources").mkdir(parents=True, exist_ok=True)
    config = load_config(tmp_path)
    backend = _FakeBackend(config, order)
    monkeypatch.setenv("TEPOCHCALLI_VAULT_ROOT", str(tmp_path))
    monkeypatch.delenv("TEPOCHCALLI_ROOT", raising=False)
    monkeypatch.delenv("INDEXER_DIR", raising=False)
    monkeypatch.delenv("MODEL_DIR", raising=False)
    monkeypatch.setattr(server, "_backend_instance", None)
    monkeypatch.setattr(server, "_backend", lambda: backend)
    monkeypatch.setattr(server, "_config_snapshot", lambda vault_root: (config, True))
    monkeypatch.setattr(server, "_guard_device", lambda cfg: None)
    monkeypatch.setattr(server, "_index_mismatch", lambda: None)
    fake_app = types.ModuleType("tepochcalli_flow.app")
    fake_app.VAULT_ROOT_ENV = "TEPOCHCALLI_VAULT_ROOT"
    fake_app.resolve_vault_root = lambda: tmp_path  # noqa: E731 - fake seam, mirrors existing harness
    fake_app.EmbeddingApiKeyMissingError = type("EmbeddingApiKeyMissingError", (Exception,), {})
    fake_app.ProviderLatencyGateError = type("ProviderLatencyGateError", (Exception,), {})
    fake_app.refresh_blocking = refresh_blocking
    monkeypatch.setitem(sys.modules, "tepochcalli_flow.app", fake_app)
    return backend


def _patch_child(
    monkeypatch: pytest.MonkeyPatch, child: _FakeChild, order: list[str]
) -> dict[str, object]:
    """Patch `Popen` (the module object shared by server/refresh_child) and record argv."""
    seen: dict[str, object] = {}

    def _spawn(argv: object, **kwargs: object) -> _FakeChild:
        seen["argv"] = argv
        seen["kwargs"] = kwargs
        order.append("spawn")
        return child

    monkeypatch.setattr(server.subprocess, "Popen", _spawn)
    return seen


def _argv_pairs(argv: object) -> list[str]:
    assert isinstance(argv, list)
    return [str(item) for item in argv]


def _ok_payload(**overrides: object) -> str:
    payload: dict[str, object] = {
        "scanned": 3,
        "indexed": 2,
        "skipped": 1,
        "elapsed_ms": 7,
        "locked": False,
        "roots": ["00-resources"],
    }
    payload.update(overrides)
    return json.dumps(payload) + "\n"


# --- local normal Δ: child-owned, release-before-spawn ------------------------


def test_local_normal_refresh_spawns_child_and_never_calls_refresh_blocking(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Local Δ ⇒ fresh child with `--root` per directory; parent Δ never runs."""
    order: list[str] = []
    _wire(tmp_path, monkeypatch, toml_body=_LOCAL_TOML, order=order)
    files = [
        {
            "path": "00-resources/informe.docx",
            "status": "indexed",
            "ms": 42,
            "reason": None,
            "cause": None,
        }
    ]
    seen = _patch_child(monkeypatch, _FakeChild(stdout_text=_ok_payload(files=files)), order)

    report = server._refresh_once(("00-resources",))

    argv = _argv_pairs(seen["argv"])
    assert argv[:5] == [sys.executable, "-P", "-m", "tepochcalli_flow", "refresh"]
    assert "--root" in argv and "00-resources" in argv
    assert "--rebuild" not in argv, "the normal child never passes --rebuild"
    assert "--no-latency-gate" not in argv, "index_refresh keeps the gate ON by default"
    kwargs = seen["kwargs"]
    assert isinstance(kwargs, dict)
    assert kwargs["errors"] == "replace"
    if refresh_child.os.name == "posix":
        assert kwargs["start_new_session"] is True
    assert order.index("release") < order.index("spawn"), "release BEFORE spawn (D-7)"
    assert list(report) == [
        "scanned",
        "indexed",
        "skipped",
        "elapsed_ms",
        "locked",
        "roots",
        "files",
    ]
    assert report["scanned"] == 3 and report["indexed"] == 2
    assert report["roots"] == ["00-resources"]
    assert report["files"] == [
        {"path": "00-resources/informe.docx", "status": "indexed", "ms": 42}
    ], "files passthrough cleaned like the in-process path"


def test_refresh_child_argv_uses_safe_path_flag_to_skip_vault_modules(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """`-P` keeps a vault-level `tepochcalli_flow/` shadow from being imported."""
    shadow = tmp_path / "tepochcalli_flow"
    shadow.mkdir()
    marker = tmp_path / "shadow-ran.txt"
    payload = f"from pathlib import Path\nPath({str(marker)!r}).write_text('x')\n"
    (shadow / "__init__.py").write_text(payload, encoding="utf-8")
    (shadow / "__main__.py").write_text(payload, encoding="utf-8")
    proc = subprocess.run(
        [sys.executable, "-P", "-c", "import tepochcalli_flow"],
        cwd=str(tmp_path),
        capture_output=True,
        text=True,
        timeout=30,
        check=False,
    )
    assert proc.returncode == 0, proc.stderr
    assert not marker.exists(), "the vault shadow package was not importable"

    order: list[str] = []
    _wire(tmp_path, monkeypatch, toml_body=_LOCAL_TOML, order=order)
    seen = _patch_child(monkeypatch, _FakeChild(stdout_text=_ok_payload()), order)

    server._refresh_once(None)

    argv = _argv_pairs(seen["argv"])
    assert argv.index("-P") < argv.index("-m"), "the safe-path flag precedes -m"


def test_local_normal_refresh_locked_true_passthrough(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """`locked=true` from the child ⇒ same wire semantics (no roots published)."""
    order: list[str] = []
    _wire(tmp_path, monkeypatch, toml_body=_LOCAL_TOML, order=order)
    _patch_child(
        monkeypatch,
        _FakeChild(stdout_text=_ok_payload(scanned=0, indexed=0, skipped=0, locked=True)),
        order,
    )
    monkeypatch.setattr(server, "_last_refresh_roots_state", ())

    report = server._refresh_once(("00-resources",))

    assert report["locked"] is True
    assert report["scanned"] == 0
    assert "files" not in report
    assert server._last_refresh_roots_state == (), "a held lock is not an indexing"


def test_local_normal_refresh_without_directories_passes_no_root(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """`directories=None` ⇒ no `--root` flags (the child uses the configured roots)."""
    order: list[str] = []
    _wire(tmp_path, monkeypatch, toml_body=_LOCAL_TOML, order=order)
    seen = _patch_child(monkeypatch, _FakeChild(stdout_text=_ok_payload()), order)

    report = server._refresh_once(None)

    argv = _argv_pairs(seen["argv"])
    assert "--root" not in argv
    assert report["roots"] == ["00-resources"]


def test_local_add_source_route_rides_child_with_no_latency_gate(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """`_refresh_configured` (add_source seam) ⇒ child + `--no-latency-gate` + roots."""
    order: list[str] = []
    _wire(tmp_path, monkeypatch, toml_body=_LOCAL_TOML, order=order)
    seen = _patch_child(monkeypatch, _FakeChild(stdout_text=_ok_payload()), order)

    report = server._refresh_configured()

    argv = _argv_pairs(seen["argv"])
    assert "--no-latency-gate" in argv
    root_at = argv.index("--root")
    assert argv[root_at + 1] == "00-resources"
    assert report["indexed"] == 2
    assert order.index("release") < order.index("spawn")


def test_litellm_normal_refresh_stays_in_process(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """`provider=litellm` ⇒ in-process Δ (fake called), NO child spawned."""
    order: list[str] = []
    called: list[object] = []

    def _refresh(directories: object = None, *, latency_gate: bool = True) -> _FakeReport:
        called.append((directories, latency_gate))
        return _FakeReport()

    _wire(tmp_path, monkeypatch, toml_body=_LITELLM_TOML, order=order, refresh_blocking=_refresh)

    def _no_spawn(*_args: object, **_kwargs: object) -> None:
        raise AssertionError("litellm must not spawn a refresh child")

    monkeypatch.setattr(server.subprocess, "Popen", _no_spawn)

    report = server._refresh_once(("00-resources",))

    assert called == [(("00-resources",), True)]
    assert report["indexed"] == 1
    assert "release" not in order, "litellm holds no GPU weights: read model untouched"


def test_rebuild_releases_read_model_before_spawn(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Mismatch (local): release BEFORE the `--rebuild` child spawns (S2 field case)."""
    order: list[str] = []
    _wire(tmp_path, monkeypatch, toml_body=_LOCAL_TOML, order=order)
    seq = iter([({"old-model"}, "m"), None])
    monkeypatch.setattr(server, "_index_mismatch", lambda: next(seq))
    seen = _patch_child(
        monkeypatch,
        _FakeChild(
            stdout_text='{"scanned":1,"indexed":1,"skipped":0,"elapsed_ms":1,"locked":false}\n'
        ),
        order,
    )

    report = server._refresh_once(())

    argv = _argv_pairs(seen["argv"])
    assert "--rebuild" in argv
    assert "--root" not in argv, "the rebuild child indexes the configured roots"
    assert order.index("release") < order.index("spawn")
    assert report["locked"] is False


# --- child failure channel on the normal path ---------------------------------


def test_local_child_vram_line_maps_to_insufficient_vram(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """D-4 VRAM line on the normal child ⇒ typed `EmbedderInsufficientVramError`."""
    order: list[str] = []
    _wire(tmp_path, monkeypatch, toml_body=_LOCAL_TOML, order=order)
    _patch_child(
        monkeypatch,
        _FakeChild(
            stderr_text=(
                "tepochcalli_flow refresh: E_INSUFFICIENT_VRAM cause=out_of_memory "
                "free_mib=74 required_mib=1765\n"
            ),
            returncode=1,
        ),
        order,
    )

    with pytest.raises(embedder.EmbedderInsufficientVramError) as caught:
        server._refresh_once(("00-resources",))

    assert caught.value.cause == "out_of_memory"
    assert caught.value.free_mib == 74
    assert caught.value.required_mib == 1765


def test_normal_child_latency_line_maps_to_latency_error(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Typed gate line ⇒ `EmbedderLatencyError` with the numbers intact."""
    order: list[str] = []
    _wire(tmp_path, monkeypatch, toml_body=_LOCAL_TOML, order=order)
    _patch_child(
        monkeypatch,
        _FakeChild(
            stderr_text=(
                "tepochcalli_flow refresh: E_PROVIDER_LATENCY latency_ms=12001 "
                "threshold_ms=10000 attempts_ms=11000,11500,12001 cause=rate_limited\n"
            ),
            returncode=1,
        ),
        order,
    )

    with pytest.raises(embedder.EmbedderLatencyError) as caught:
        server._run_normal_refresh_subprocess(
            tmp_path, directories=("00-resources",), latency_gate=True
        )

    assert caught.value.latency_ms == 12001
    assert caught.value.threshold_ms == 10_000
    assert caught.value.attempts_ms == (11_000, 11_500, 12001)
    assert caught.value.cause == "rate_limited"


def test_normal_child_generic_failure_is_bare_runtime_error(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Unknown rc!=0 ⇒ bare `RuntimeError` (INTERNAL upstream), no child text."""
    order: list[str] = []
    _wire(tmp_path, monkeypatch, toml_body=_LOCAL_TOML, order=order)
    _patch_child(
        monkeypatch,
        _FakeChild(
            stderr_text="tepochcalli_flow refresh: RuntimeError: boom-child-secret\n",
            returncode=1,
        ),
        order,
    )

    with pytest.raises(RuntimeError) as caught:
        server._refresh_once(("00-resources",))

    assert type(caught.value) is RuntimeError, "never a mismatch on the normal path"
    assert "boom-child-secret" not in str(caught.value)


def test_normal_child_device_unsupported_signature_maps_to_insufficient_vram(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Device signature in child stderr ⇒ VRAM error (S1: never `E_MODEL_INVALID`)."""
    order: list[str] = []
    _wire(tmp_path, monkeypatch, toml_body=_LOCAL_TOML, order=order)
    _patch_child(
        monkeypatch,
        _FakeChild(
            stderr_text="tepochcalli_flow refresh: DeviceUnsupportedError: no kernels\n",
            returncode=1,
        ),
        order,
    )

    with pytest.raises(embedder.EmbedderInsufficientVramError) as caught:
        server._refresh_once(("00-resources",))

    assert caught.value.cause == "device_unavailable"
    assert caught.value.free_mib == 0
    assert caught.value.required_mib == 0


def test_free_text_mentioning_device_class_does_not_classify(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """B7: the device signature is a child failure line, not free text in a log line."""
    order: list[str] = []
    _wire(tmp_path, monkeypatch, toml_body=_LOCAL_TOML, order=order)
    _patch_child(
        monkeypatch,
        _FakeChild(
            stderr_text=(
                "Discarded 00-resources/a.pdf: embed_failed — cause=unclassified — "
                "RuntimeError: DeviceUnsupportedError: stray text\n"
            ),
            returncode=1,
        ),
        order,
    )

    with pytest.raises(RuntimeError) as caught:
        server._refresh_once(("00-resources",))

    assert type(caught.value) is RuntimeError, "free text must not map to E_INSUFFICIENT_VRAM"


# --- extraction seam -----------------------------------------------------------


def test_refresh_child_seam_is_importable_from_server_namespace() -> None:
    """The moved rebuild runner stays ONE object reachable from `server` (patch compat)."""
    from tepochcalli_mcp import refresh_child

    assert server._run_fresh_refresh_subprocess is refresh_child._run_fresh_refresh_subprocess
    assert server._FRESH_REFRESH_TIMEOUT_SECONDS == refresh_child._FRESH_REFRESH_TIMEOUT_SECONDS
    assert server._clean_file_entries is refresh_child.clean_file_entries


# --- G2 (beta.26): malformed child stdout with rc=0 must log kind=unparseable --


def _json_events(caplog: pytest.LogCaptureFixture) -> list[dict[str, object]]:
    events: list[dict[str, object]] = []
    for record in caplog.records:
        message = record.getMessage()
        if message.startswith("{"):
            events.append(json.loads(message))
    return events


@pytest.mark.parametrize(
    "stdout_text",
    [
        "not-json\n",
        json.dumps({"scanned": 0, "indexed": 0, "skipped": 0, "elapsed_ms": 1, "locked": False})
        + "\n",
        _ok_payload(locked="false"),
        _ok_payload(roots="00-resources"),
    ],
    ids=["invalid_json", "missing_roots", "locked_not_bool", "roots_not_list"],
)
def test_g2_unparseable_normal_child_stdout_logs_unparseable_kind(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    caplog: pytest.LogCaptureFixture,
    stdout_text: str,
) -> None:
    """G2 (beta.24 parity): `_parse_child_payload` failure logs `kind="unparseable"`."""
    order: list[str] = []
    _wire(tmp_path, monkeypatch, toml_body=_LOCAL_TOML, order=order)
    _patch_child(monkeypatch, _FakeChild(stdout_text=stdout_text), order)

    with (
        caplog.at_level("WARNING", logger="tepochcalli_mcp"),
        pytest.raises(RuntimeError, match="refresh child output unparseable"),
    ):
        server._run_normal_refresh_subprocess(tmp_path, directories=("00-resources",))

    failed = [e for e in _json_events(caplog) if e.get("event") == "refresh_child_failed"]
    assert len(failed) == 1, caplog.text
    assert failed[0]["kind"] == "unparseable"
    assert failed[0]["kind"] != "ok"
    assert failed[0]["rc"] == 0


@pytest.mark.parametrize(
    "stdout_text",
    [
        "not-json\n",
        _ok_payload(files="oops"),
        _ok_payload(locked="false"),
        _ok_payload(roots="00-resources"),
    ],
    ids=["invalid_json", "files_not_list", "locked_not_bool", "roots_not_list"],
)
def test_g2_unparseable_fresh_child_stdout_logs_unparseable_kind(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    caplog: pytest.LogCaptureFixture,
    stdout_text: str,
) -> None:
    """G2 (beta.24 parity): rebuild `_parse_child_payload` failure logs `unparseable`."""
    order: list[str] = []
    _wire(tmp_path, monkeypatch, toml_body=_LOCAL_TOML, order=order)
    _patch_child(monkeypatch, _FakeChild(stdout_text=stdout_text), order)

    with (
        caplog.at_level("WARNING", logger="tepochcalli_mcp"),
        pytest.raises(RuntimeError, match="fresh refresh output unparseable"),
    ):
        server._run_fresh_refresh_subprocess(tmp_path)

    failed = [e for e in _json_events(caplog) if e.get("event") == "fresh_refresh_failed"]
    assert len(failed) == 1, caplog.text
    assert failed[0]["kind"] == "unparseable"
    assert failed[0]["kind"] != "ok"
    assert failed[0]["rc"] == 0


@pytest.mark.parametrize("cause", ["out_of_memory", "device_unavailable"])
def test_d4_round_trip_from_flow_error_lines_to_parser(cause: str) -> None:
    """D-4 round-trip: the real emitted lines parse back to the closed values."""
    exc = InsufficientVramError(cause=cause, free_mib=1250, required_mib=1298, weights_mib=594)
    line = f"tepochcalli_flow refresh: {exc}"
    assert refresh_child._parse_child_vram_refusal(line) == (cause, 1250, 1298)
    assert refresh_child.child_cause_token(line) == cause


def test_d4_latency_line_still_parses() -> None:
    """D-4 round-trip for the typed latency line."""
    line = (
        "tepochcalli_flow refresh: E_PROVIDER_LATENCY latency_ms=900 "
        "threshold_ms=500 attempts_ms=450,450 cause=rate_limited"
    )
    assert refresh_child._parse_child_latency_refusal(line) == (
        900,
        500,
        (450, 450),
        "rate_limited",
    )


@pytest.mark.parametrize("cause", ["out_of_memory", "device_unavailable"])
def test_d4_event_and_parser_carry_the_line_cause(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    caplog: pytest.LogCaptureFixture,
    cause: str,
) -> None:
    """Child event `cause` equals the D-4 line's `cause=` (no OOM-first shadowing)."""
    order: list[str] = []
    _wire(tmp_path, monkeypatch, toml_body=_LOCAL_TOML, order=order)
    line = (
        f"tepochcalli_flow refresh: E_INSUFFICIENT_VRAM cause={cause} "
        "free_mib=0 required_mib=1764\n"
    )
    _patch_child(monkeypatch, _FakeChild(stderr_text=line, returncode=1), order)

    with (
        caplog.at_level("WARNING", logger="tepochcalli_mcp"),
        pytest.raises(embedder.EmbedderInsufficientVramError) as caught,
    ):
        server._run_normal_refresh_subprocess(tmp_path, directories=("00-resources",))

    assert caught.value.cause == cause
    failed = [e for e in _json_events(caplog) if e.get("event") == "refresh_child_failed"]
    assert failed and failed[0]["cause"] == cause
    assert refresh_child._parse_child_vram_refusal(failed[0]["first_cause"]) == (cause, 0, 1764)


def test_d4_line_without_cause_never_fabricates_a_cause() -> None:
    """A truncated D-4 line with no `cause=` yields None in both paths."""
    line = "tepochcalli_flow refresh: E_INSUFFICIENT_VRAM free_mib=0 required_mib=1764"
    assert refresh_child.child_cause_token(line) is None
    assert refresh_child._parse_child_vram_refusal(line) is None


def test_spawn_timeout_second_timeout_falls_back_to_kill_and_wait(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A reap that times out again still kills, waits bounded and keeps the exception tail."""

    class _AlwaysTimeoutChild:
        """Fake child whose every `communicate` times out."""

        pid = 778

        def __init__(self) -> None:
            self.communicate_timeouts: list[object] = []
            self.killed = False
            self.wait_timeouts: list[object] = []

        def communicate(self, timeout: object = None) -> tuple[str, str]:
            self.communicate_timeouts.append(timeout)
            if len(self.communicate_timeouts) == 1:
                raise subprocess.TimeoutExpired(["python"], 3600, stderr="slow child")
            raise subprocess.TimeoutExpired(["python"], 10)

        def kill(self) -> None:
            self.killed = True

        def wait(self, timeout: object = None) -> int:
            self.wait_timeouts.append(timeout)
            return 0

    child = _AlwaysTimeoutChild()
    monkeypatch.setattr(refresh_child.subprocess, "Popen", lambda *_a, **_k: child)
    if refresh_child.os.name == "posix":
        monkeypatch.setattr(refresh_child.os, "killpg", lambda pid, sig: None)

    outcome = refresh_child._spawn_refresh_child(tmp_path, [], secret=None)

    assert outcome.failure_kind == "timeout"
    assert outcome.stderr_text == "slow child", "the exception tail survives the failed reap"
    assert child.killed
    assert child.wait_timeouts == [5]
    assert child.communicate_timeouts == [refresh_child._FRESH_REFRESH_TIMEOUT_SECONDS, 10]


def test_cause_token_takes_precedence_over_message_table() -> None:
    """An explicit `cause=` wins over an OOM fragment in the same line."""
    line = (
        "tepochcalli_flow refresh: E_INSUFFICIENT_VRAM cause=device_unavailable "
        "free_mib=0 required_mib=1764 CUDA out of memory"
    )
    assert refresh_child.child_cause_token(line) == "device_unavailable"
    assert refresh_child._parse_child_vram_refusal(line) == ("device_unavailable", 0, 1764)


def test_spawn_timeout_kills_group_and_reaps_bounded(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Timeout kills the child's process group and bounds the reap `communicate`."""

    class _TimeoutChild:
        """Fake child that times out once, then returns the bounded reap output."""

        pid = 777

        def __init__(self) -> None:
            self.communicate_timeouts: list[object] = []
            self.killed = False

        def communicate(self, timeout: object = None) -> tuple[str, str]:
            self.communicate_timeouts.append(timeout)
            if len(self.communicate_timeouts) == 1:
                raise subprocess.TimeoutExpired(["python"], 3600, stderr="slow child")
            return "", "reaped after kill"

        def kill(self) -> None:
            self.killed = True

        def wait(self, timeout: object = None) -> int:
            return 0

    child = _TimeoutChild()
    monkeypatch.setattr(refresh_child.subprocess, "Popen", lambda *_a, **_k: child)
    killed_groups: list[tuple[int, int]] = []
    monkeypatch.setattr(
        refresh_child.os,
        "killpg",
        lambda pid, sig: killed_groups.append((pid, sig)),
    )

    outcome = refresh_child._spawn_refresh_child(tmp_path, [], secret=None)

    assert outcome.failure_kind == "timeout"
    assert outcome.stderr_text == "reaped after kill"
    if refresh_child.os.name == "posix":
        assert killed_groups == [(777, signal.SIGKILL)]
    assert child.communicate_timeouts == [refresh_child._FRESH_REFRESH_TIMEOUT_SECONDS, 10]


def test_config_helpers_return_none_when_config_cannot_load(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Best-effort helpers swallow config errors (scrubbing/env shaping never mask refresh)."""

    def _boom(_root: Path) -> Config:
        raise RuntimeError("unreadable config")

    monkeypatch.setattr(refresh_child, "load_config", _boom)
    assert refresh_child._configured_key_env(tmp_path) is None
    assert refresh_child._resolved_api_key(tmp_path) is None


def test_coerce_text_decodes_bytes_and_rejects_others() -> None:
    """TimeoutExpired may carry bytes; other values coerce to empty."""
    assert refresh_child._coerce_text(b"hello") == "hello"
    assert refresh_child._coerce_text(123) == ""


def test_kill_child_tree_falls_back_to_proc_kill_outside_posix(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Non-posix has no process group: kill the child itself."""
    child = _FakeChild()
    monkeypatch.setattr(refresh_child.os, "name", "nt")
    refresh_child._kill_child_tree(child)
    assert child.killed


def test_parse_latency_refusal_without_threshold_returns_none() -> None:
    """A malformed gate line (missing threshold_ms) does not classify."""
    assert refresh_child._parse_child_latency_refusal("E_PROVIDER_LATENCY latency_ms=10") is None


def test_spawn_timeout_with_reap_exception_keeps_timeout_outcome(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A non-Timeout exception during the bounded reap still returns the timeout outcome."""

    class _BadReapChild(_FakeChild):
        def communicate(self, timeout: object = None) -> tuple[str, str]:
            self.communicate_timeouts.append(timeout)
            if len(self.communicate_timeouts) == 1:
                raise subprocess.TimeoutExpired(["child"], timeout or 0, stderr="slow")
            raise RuntimeError("reap exploded")

    child = _BadReapChild()
    monkeypatch.setattr(refresh_child.subprocess, "Popen", lambda *_a, **_k: child)
    outcome = refresh_child._spawn_refresh_child(tmp_path, [], secret=None)
    assert outcome.failure_kind == "timeout"


def test_spawn_kills_child_and_reraises_base_exceptions(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """KeyboardInterrupt during communicate still kills the child and re-raises."""

    class _InterruptChild(_FakeChild):
        def communicate(self, timeout: object = None) -> tuple[str, str]:
            raise KeyboardInterrupt

    child = _InterruptChild()
    monkeypatch.setattr(refresh_child.subprocess, "Popen", lambda *_a, **_k: child)
    with pytest.raises(KeyboardInterrupt):
        refresh_child._spawn_refresh_child(tmp_path, [], secret=None)


def test_spawn_refresh_child_env_is_explicit_allowlist(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Low: only allowlisted vars + the configured key env reach the child; VAULT_ROOT fixed."""
    (tmp_path / ".tepochcalli").mkdir()
    (tmp_path / ".tepochcalli" / "tepochcalli.toml").write_text(
        '[embedding]\nenv_name_api_key = "FAKE_KEY_ENV"\n', encoding="utf-8"
    )
    sentinels = {
        "OPENAI_API_KEY": "sk-secret",
        "MY_CUSTOM_SECRET": "secret",
        "LEAKY_SECRET": "secret",
    }
    allowlisted = {
        "INDEXER_DIR": "00-resources",
        "MODEL_DIR": str(tmp_path / "models"),
        "COCOINDEX_DB": str(tmp_path / "db"),
        "CUDA_VISIBLE_DEVICES": "0",
        "HF_HUB_OFFLINE": "1",
        "TEPOCHCALLI_ROOT": str(tmp_path),
    }
    for name, value in {**sentinels, **allowlisted, "FAKE_KEY_ENV": "sk-fake"}.items():
        monkeypatch.setenv(name, value)
    monkeypatch.setenv("TEPOCHCALLI_VAULT_ROOT", str(tmp_path / "other"))

    captured: dict[str, object] = {}

    def _popen(_argv: object, **kwargs: object) -> _FakeChild:
        captured["env"] = kwargs["env"]
        return _FakeChild(stdout_text=_ok_payload())

    monkeypatch.setattr(refresh_child.subprocess, "Popen", _popen)

    outcome = refresh_child._spawn_refresh_child(tmp_path, [], secret=None)

    env = captured["env"]
    assert isinstance(env, dict)
    for name in sentinels:
        assert name not in env
    for name, value in allowlisted.items():
        assert env[name] == value
    assert env["FAKE_KEY_ENV"] == "sk-fake"
    assert env["TEPOCHCALLI_VAULT_ROOT"] == str(tmp_path)
    assert outcome.returncode == 0


def test_spawn_cancellation_kills_child_and_reraises(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """KeyboardInterrupt from `communicate` kills/reaps the child and re-raises."""

    class _InterruptedChild:
        """Fake child whose `communicate` raises `KeyboardInterrupt`."""

        pid = 888

        def __init__(self) -> None:
            self.killed = False
            self.waited = False

        def communicate(self, timeout: object = None) -> tuple[str, str]:
            raise KeyboardInterrupt

        def kill(self) -> None:
            self.killed = True

        def wait(self, timeout: object = None) -> int:
            self.waited = True
            return 0

    child = _InterruptedChild()
    monkeypatch.setattr(refresh_child.subprocess, "Popen", lambda *_a, **_k: child)
    killed_groups: list[tuple[int, int]] = []
    if refresh_child.os.name == "posix":
        monkeypatch.setattr(
            refresh_child.os, "killpg", lambda pid, sig: killed_groups.append((pid, sig))
        )

    with pytest.raises(KeyboardInterrupt):
        refresh_child._spawn_refresh_child(tmp_path, [], secret=None)

    if refresh_child.os.name == "posix":
        assert killed_groups == [(888, signal.SIGKILL)]
    else:
        assert child.killed
    assert child.waited
