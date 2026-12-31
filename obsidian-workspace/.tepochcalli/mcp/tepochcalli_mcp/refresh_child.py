"""Refresh child seam (beta.26 T05): spawn, parse and log the flow refresh child."""

from __future__ import annotations

import contextlib
import json
import logging
import os
import re
import signal
import subprocess
import sys
from collections.abc import Callable, Sequence
from pathlib import Path
from typing import Final, NamedTuple

from tepochcalli_flow.config import (
    VAULT_ROOT_ENV,
    VRAM_CAUSES,
    cause_chain,
    load_config,
    vram_cause_from_text,
)

from tepochcalli_mcp.convert_worker import env_allowlist
from tepochcalli_mcp.embedder import (
    EmbedderInsufficientVramError,
    EmbedderLatencyError,
)

logger = logging.getLogger("tepochcalli_mcp")
"""Same channel as `server.py` (stderr + rotating `.tepochcalli/logs/tepochcalli-rag.log`)."""

_FRESH_REFRESH_TIMEOUT_SECONDS: Final = 3600
"""Bound of a refresh child subprocess (beta.24: 900 → 3600 s; safety ceiling, Obs.7)."""

_REFRESH_ENV_ALLOWLIST: Final = env_allowlist() | frozenset(
    {
        "INDEXER_DIR",
        "MODEL_DIR",
        "COCOINDEX_DB",
        "HF_HUB_OFFLINE",
        "TRANSFORMERS_OFFLINE",
        "HF_HOME",
        "SENTENCE_TRANSFORMERS_HOME",
        "HUGGINGFACE_HUB_CACHE",
        "HF_ENDPOINT",
        "CUDA_VISIBLE_DEVICES",
        "NVIDIA_VISIBLE_DEVICES",
        "HIP_VISIBLE_DEVICES",
        "ROCR_VISIBLE_DEVICES",
        "HOME",
        "USERPROFILE",
        "HOMEDRIVE",
        "HOMEPATH",
        "APPDATA",
        "LOCALAPPDATA",
        "XDG_CACHE_HOME",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "XDG_STATE_HOME",
        "LANG",
        "LC_ALL",
        "LC_CTYPE",
        "TZ",
        "COMSPEC",
        "PATHEXT",
        "WINDIR",
        "PROGRAMDATA",
        "SSL_CERT_FILE",
        "SSL_CERT_DIR",
        "REQUESTS_CA_BUNDLE",
        "CURL_CA_BUNDLE",
        # The coverage harness starts subprocess fragments through these vars
        # (`scripts/python-coverage.sh`); benign when absent.
        "COVERAGE_PROCESS_START",
        "COVERAGE_FILE",
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "NO_PROXY",
        "http_proxy",
        "https_proxy",
        "no_proxy",
    }
)
"""Refresh child env: `convert_worker` base plus the local-model/cache/config names.

The mismatch rebuild child also runs for API providers, so the configured
`env_name_api_key` name (resolved from the vault config) is added at spawn time.
"""


def _configured_key_env(vault_root: Path) -> str | None:
    """Name of the configured API-key variable, or `None` (best-effort)."""
    try:
        return load_config(vault_root).embedding.env_name_api_key or None
    except Exception:  # noqa: BLE001 — reshaping the env is best-effort; the child re-reads config
        return None


_DEVICE_UNSUPPORTED_LINE_RE: Final = re.compile(
    r"^tepochcalli_flow refresh: DeviceUnsupportedError\b", re.MULTILINE
)
"""Child failure line proving a flow `DeviceUnsupportedError` (class header only)."""

_VRAM_CAUSE_RE: Final = re.compile(rf"cause=({'|'.join(VRAM_CAUSES)})\b")
"""Explicit closed `cause=` token in child text (wins over message fragments)."""

_LATENCY_CAUSES: Final = ("latency_gate", "rate_limited")
"""Closed latency refusal causes, in canonical order."""
_LATENCY_CAUSE_RE: Final = re.compile(rf"cause=({'|'.join(_LATENCY_CAUSES)})\b")
"""Explicit closed latency `cause=` token in the child gate line."""


def log_json_event(level: int, event: dict[str, object]) -> None:
    """One JSON object per log line; callers scrub/cap first; never raises."""
    with contextlib.suppress(Exception):
        logger.log(level, "%s", json.dumps(event, ensure_ascii=False, separators=(",", ":")))


def _scrubbed_tail(text: str, secret: str | None) -> str:
    """Child text for the log only: key replaced (`***`, embedder pattern), ≤500 chars."""
    if secret:
        text = text.replace(secret, "***")
    return text[-500:]


def _scrubbed_line(line: str, secret: str | None) -> str:
    """ONE child line for the log only: key replaced (`***`), ≤300 chars."""
    if secret:
        line = line.replace(secret, "***")
    return line.strip()[:300]


def _first_line_matching(
    stderr_text: str, predicate: Callable[[str], bool], secret: str | None
) -> str | None:
    """FIRST child stderr line matching `predicate`, scrubbed ≤300, or `None`."""
    for line in stderr_text.splitlines():
        if predicate(line):
            return _scrubbed_line(line, secret)
    return None


def _first_embed_failed_cause(stderr_text: str, secret: str | None) -> str | None:
    """First CLASSIFIED `Discarded … embed_failed` line, else the first (beta.27 S2b).

    Scrubbed ≤300 (ADR-034); an earlier unclassified line never masks a later
    classified one (field: the CUBLAS line hid the OOM ones).
    """
    first: str | None = None
    for line in stderr_text.splitlines():
        if "Discarded" in line and "embed_failed" in line:
            scrubbed = _scrubbed_line(line, secret)
            if child_cause_token(scrubbed) is not None:
                return scrubbed
            if first is None:
                first = scrubbed
    return first


def _first_refresh_failure_line(stderr_text: str, secret: str | None) -> str | None:
    """FIRST child line STARTING WITH `tepochcalli_flow refresh:` in the FULL stderr (D-4)."""
    return _first_line_matching(
        stderr_text, lambda line: line.startswith("tepochcalli_flow refresh:"), secret
    )


def child_cause_token(first_cause: str | None) -> str | None:
    """Return the closed cause token; explicit `cause=` wins, unparsed stays `None`."""
    if first_cause is None:
        return None
    cause_match = _VRAM_CAUSE_RE.search(first_cause)
    if cause_match is not None:
        return cause_match.group(1)
    return vram_cause_from_text(first_cause)


def _parse_child_vram_refusal(line: str | None) -> tuple[str, int, int] | None:
    """Parse the D-4 VRAM refusal ⇒ `(cause, free, required)` or `None` (never fabricated)."""
    if line is None or "E_INSUFFICIENT_VRAM" not in line:
        return None
    cause_match = _VRAM_CAUSE_RE.search(line)
    cause = cause_match.group(1) if cause_match else child_cause_token(line)
    free_match = re.search(r"free_mib=(\d+)", line)
    required_match = re.search(r"required_mib=(\d+)", line)
    if cause is None or free_match is None or required_match is None:
        return None
    return cause, int(free_match.group(1)), int(required_match.group(1))


def _child_phase(stderr_text: str, fallback: str) -> str:
    """LAST `phase=preflight|pass` token in the child stderr (beta.26)."""
    # Fallback when no phase= token exists: failed -> preflight, done -> pass.
    phase = fallback
    for match in re.finditer(r"phase=(preflight|pass)\b", stderr_text):
        phase = match.group(1)
    return phase


def _error_file_summary(raw_files: object) -> tuple[int, list[str]]:
    """`(error_count, reasons)` from child `files` (log-only; reasons capped at 10)."""
    if not isinstance(raw_files, list):
        return 0, []
    reasons: list[str] = []
    count = 0
    for entry in raw_files:
        if isinstance(entry, dict) and entry.get("status") == "error":
            count += 1
            reason = entry.get("reason")
            if isinstance(reason, str) and len(reasons) < 10:
                reasons.append(reason)
    return count, reasons


def _resolved_api_key(vault_root: Path) -> str | None:
    """Best-effort resolved key for log scrubbing (never logged itself)."""
    try:
        return load_config(vault_root).embedding.resolve_api_key()
    except Exception:  # noqa: BLE001 — scrubbing is best-effort; a config error must not mask the real one
        return None


def _coerce_text(value: object) -> str:
    """`TimeoutExpired` may carry `output`/`stderr` as bytes or str (or None)."""
    if isinstance(value, bytes):
        return value.decode("utf-8", errors="replace")
    return value if isinstance(value, str) else ""


def clean_file_entries(raw_files: list[object] | tuple[object, ...]) -> list[object]:
    """Wire cleaning of `files[]` (F4.2): `reason`/`cause`/limit fields only when applicable."""
    limit_keys = ("size_bytes", "limit_bytes", "limit_kind", "limit_chars")
    return [
        {
            key: value
            for key, value in entry.items()
            if not (key == "reason" and value is None)
            and not (key == "cause" and entry.get("status") != "error")
            and not (key in limit_keys and value is None)
        }
        if isinstance(entry, dict)
        else entry
        for entry in raw_files
    ]


class _ChildOutcome(NamedTuple):
    returncode: int | None
    pid: int | None
    stdout_text: str
    stderr_text: str
    failure_kind: str | None
    error_name: str | None


def _forward_child_stderr(stderr_text: str, secret: str | None) -> None:
    """Forward captured child stderr lines to the parent log (scrubbed, D-5 parity)."""
    for line in stderr_text.splitlines():
        if line.strip():
            logger.info("%s", _scrubbed_line(line, secret))


def _kill_child_tree(proc: subprocess.Popen[str]) -> None:
    """Kill the child's process group on POSIX (session leader), else the child."""
    if os.name == "posix":
        with contextlib.suppress(OSError):
            os.killpg(proc.pid, signal.SIGKILL)
            return
    with contextlib.suppress(OSError):
        proc.kill()


def _spawn_refresh_child(
    vault_root: Path, extra_flags: Sequence[str], *, secret: str | None
) -> _ChildOutcome:
    """Spawn `refresh <extra_flags>` and wait it out; timeout/spawn return as outcomes."""
    # Cancelling the await cannot interrupt the worker's blocking `communicate()`
    # (the child may finish its refresh, bounded by the timeout).
    # shortcut: coroutine cancellation cannot stop the worker thread, upgrade:
    # thread-aware cancel/async subprocess if the parent must abort a write child.
    # Only the explicit allowlist travels; provider keys travel only through the
    # single variable the vault config names (`env_name_api_key`), needed by the
    # API mismatch-rebuild child (parity with `convert_worker` otherwise).
    allowed = _REFRESH_ENV_ALLOWLIST
    key_env = _configured_key_env(vault_root)
    if key_env is not None:
        allowed = allowed.union((key_env,))
    env = {name: os.environ[name] for name in allowed if name in os.environ}
    env[VAULT_ROOT_ENV] = str(vault_root)
    child_pid: int | None = None
    proc: subprocess.Popen[str] | None = None
    try:
        proc = subprocess.Popen(
            [sys.executable, "-P", "-m", "tepochcalli_flow", "refresh", *extra_flags],
            cwd=str(vault_root),
            env=env,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            errors="replace",
            start_new_session=os.name == "posix",
        )
        child_pid = proc.pid
        stdout_text, stderr_text = proc.communicate(timeout=_FRESH_REFRESH_TIMEOUT_SECONDS)
    except subprocess.TimeoutExpired as exc:
        tail_text = _coerce_text(exc.stderr) or _coerce_text(exc.output)
        if proc is not None:
            # Kill the child's group and bound the reap, like `subprocess.run`.
            _kill_child_tree(proc)
            try:
                _collected_out, collected_err = proc.communicate(timeout=10)
            except subprocess.TimeoutExpired:
                with contextlib.suppress(OSError):
                    proc.kill()
                with contextlib.suppress(Exception):
                    proc.wait(timeout=5)
                collected_err = ""
            except Exception:  # noqa: BLE001 — best-effort reap; the event stands
                collected_err = ""
            else:
                if collected_err:
                    tail_text = collected_err
        _forward_child_stderr(tail_text, secret)
        return _ChildOutcome(None, child_pid, "", tail_text, "timeout", None)
    except OSError as exc:
        return _ChildOutcome(
            None, child_pid, "", f"{type(exc).__name__}: {exc}", "spawn_failed", type(exc).__name__
        )
    except BaseException:
        if proc is not None:
            _kill_child_tree(proc)
            with contextlib.suppress(Exception):
                proc.wait(timeout=5)
        raise
    _forward_child_stderr(stderr_text or "", secret)
    return _ChildOutcome(
        proc.returncode, child_pid, stdout_text or "", stderr_text or "", None, None
    )


def _parse_child_payload(
    stdout_text: str, *, require_roots: bool
) -> tuple[dict[str, int], bool, list[str], object]:
    """LAST stdout JSON line ⇒ `(counters, locked, roots, raw_files)`; raises if invalid."""
    payload = json.loads(stdout_text.strip().splitlines()[-1])
    counters = {key: int(payload[key]) for key in ("scanned", "indexed", "skipped", "elapsed_ms")}
    locked = payload.get("locked", False)
    if not isinstance(locked, bool):
        raise ValueError("locked is not a bool")
    raw_files = payload.get("files")
    if raw_files is not None and not isinstance(raw_files, list):
        raise ValueError("files is not a list")
    raw_roots = payload.get("roots")
    if raw_roots is None:
        if require_roots:
            raise ValueError("roots missing")
        roots: list[str] = []
    elif isinstance(raw_roots, list) and all(isinstance(root, str) for root in raw_roots):
        roots = list(raw_roots)
    else:
        raise ValueError("roots is not a list of strings")
    return counters, locked, roots, raw_files


def _child_event_base(
    event_name: str,
    outcome: _ChildOutcome,
    secret: str | None,
    *,
    counts: dict[str, object],
    extra: dict[str, object] | None = None,
    kind: str | None = None,
) -> dict[str, object]:
    """Build the common child-event fields; kind/phase derive from the outcome."""
    kind = kind or outcome.failure_kind or ("ok" if outcome.returncode == 0 else "rc_nonzero")
    first_cause = _first_refresh_failure_line(outcome.stderr_text, secret)
    return {
        "event": event_name,
        "kind": kind,
        "rc": outcome.returncode,
        "pid": outcome.pid,
        "phase": _child_phase(outcome.stderr_text, "pass" if kind == "ok" else "preflight"),
        "first_cause": first_cause,
        "cause": child_cause_token(first_cause),
        "stderr_tail": _scrubbed_tail(outcome.stderr_text, secret),
        **(extra or {}),
        "counts": counts,
    }


def _log_child_failure(
    event_name: str,
    outcome: _ChildOutcome,
    secret: str | None,
    *,
    counts: dict[str, object],
    extra: dict[str, object],
    kind: str | None = None,
) -> None:
    """Log one child failure event with the first embed_failed cause when present."""
    event = _child_event_base(event_name, outcome, secret, counts=counts, extra=extra, kind=kind)
    cause = _first_embed_failed_cause(outcome.stderr_text, secret)
    if cause is not None:
        event["embed_failed_cause"] = cause
    log_json_event(logging.WARNING, event)


def _rc_error(outcome: _ChildOutcome, secret: str | None, *, rebuild: bool) -> Exception | None:
    """Typed rc!=0 failures: D-4 VRAM refusal on both paths, then normal child kinds."""
    first_line = _first_refresh_failure_line(outcome.stderr_text, secret)
    vram = _parse_child_vram_refusal(first_line)
    if vram is not None:
        # beta.26 T04: D-4 VRAM refusal travels typed (E_INSUFFICIENT_VRAM);
        # other rebuild failures keep bare RuntimeError → E_MODEL_MISMATCH.
        return EmbedderInsufficientVramError(*vram)
    # Text form of the device seam: the child failure line names the class.
    # Since 2026-12-29 a device failure is `E_INSUFFICIENT_VRAM` on BOTH paths
    # (the rebuild preflight answers it), never `E_MODEL_INVALID`.
    if _DEVICE_UNSUPPORTED_LINE_RE.search(outcome.stderr_text):
        return EmbedderInsufficientVramError.device_unavailable()
    if rebuild:
        return None
    latency = _parse_child_latency_refusal(first_line)
    if latency is not None:
        return EmbedderLatencyError(*latency[:3], cause=latency[3])
    return None


def _run_refresh_child(
    vault_root: Path,
    flags: Sequence[str],
    *,
    event_prefix: str,
    extra: dict[str, object],
    require_roots: bool,
    rebuild: bool,
) -> dict[str, object]:
    """Spawn the child, log/translate failures and build the report dict (shared core)."""
    secret = _resolved_api_key(vault_root)
    label = event_prefix.replace("_", " ")
    failed_event = f"{event_prefix}_failed"
    done_event = f"{event_prefix}_done"

    def _fail(outcome: _ChildOutcome, *, kind: str | None = None) -> None:
        _log_child_failure(failed_event, outcome, secret, counts={}, extra=extra, kind=kind)

    outcome = _spawn_refresh_child(vault_root, flags, secret=secret)
    if outcome.failure_kind == "timeout":
        _fail(outcome)
        raise RuntimeError(f"{label} timed out") from None
    if outcome.failure_kind == "spawn_failed":
        _fail(outcome)
        raise RuntimeError(f"{label} spawn failed: {outcome.error_name}") from None
    if outcome.returncode != 0:
        _fail(outcome)
        exc = _rc_error(outcome, secret, rebuild=rebuild)
        if exc is not None:
            raise exc from None
        raise RuntimeError(f"{label} subprocess exited {outcome.returncode}")
    try:
        counters, locked, roots, raw_files = _parse_child_payload(
            outcome.stdout_text, require_roots=require_roots
        )
    except Exception as exc:  # noqa: BLE001 — unreadable stdout = unproven refresh
        _fail(outcome, kind="unparseable")
        raise RuntimeError(f"{label} output unparseable: {type(exc).__name__}") from None
    result: dict[str, object] = {**counters, "locked": locked}
    if require_roots:
        result["roots"] = roots
    if isinstance(raw_files, list) and raw_files:
        result["files"] = raw_files
    done = _child_event_base(
        done_event, outcome, secret, counts={**counters, "locked": locked}, extra=extra
    )
    # ADR-034 observability (log-only, never wire): first embed_failed cause +
    # child error-file count/reasons from `files` when present.
    cause = _first_embed_failed_cause(outcome.stderr_text, secret)
    if cause is not None:
        done["embed_failed_cause"] = cause
        if rebuild:
            result["embed_failed_cause"] = cause
    if rebuild:
        error_count, error_reasons = _error_file_summary(raw_files)
        if error_count:
            done["error_files"] = error_count
            done["error_reasons"] = error_reasons
            result["error_files"] = error_count
            result["error_reasons"] = error_reasons
    log_json_event(logging.INFO, done)
    return result


def _run_fresh_refresh_subprocess(
    vault_root: Path, *, index_models: set[str] | None = None, expected_model: str | None = None
) -> dict[str, object]:
    """Rebuild child `refresh --rebuild` (ADR-034); logs `fresh_refresh_failed`/`_done`."""
    models = sorted(index_models) if index_models else None
    return _run_refresh_child(
        vault_root,
        ["--rebuild"],
        event_prefix="fresh_refresh",
        extra={"index_models": models, "expected_model": expected_model},
        require_roots=False,
        rebuild=True,
    )


def _parse_child_latency_refusal(line: str | None) -> tuple[int, int, tuple[int, ...], str] | None:
    """Parse the typed gate line ⇒ `(latency, threshold, attempts, cause)` or `None`."""
    if line is None or "E_PROVIDER_LATENCY" not in line:
        return None
    latency_match = re.search(r"latency_ms=(\d+)", line)
    threshold_match = re.search(r"threshold_ms=(\d+)", line)
    if latency_match is None or threshold_match is None:
        return None
    attempts_match = re.search(r"attempts_ms=([\d,]+)", line)
    attempts = (
        tuple(int(part) for part in attempts_match.group(1).split(",") if part)
        if attempts_match
        else ()
    )
    cause_match = _LATENCY_CAUSE_RE.search(line)
    cause = cause_match.group(1) if cause_match else "latency_gate"
    return int(latency_match.group(1)), int(threshold_match.group(1)), attempts, cause


def _run_normal_refresh_subprocess(
    vault_root: Path, *, directories: Sequence[str] | None = None, latency_gate: bool = True
) -> dict[str, object]:
    """Run the normal local Δ child (D-5): `--root` per dir; gate flag iff off."""
    flags = [arg for directory in directories or () for arg in ("--root", str(directory))]
    if not latency_gate:
        flags.append("--no-latency-gate")
    context: dict[str, object] = {
        "directories": list(directories) if directories is not None else None,
        "latency_gate": latency_gate,
    }
    return _run_refresh_child(
        vault_root,
        flags,
        event_prefix="refresh_child",
        extra=context,
        require_roots=True,
        rebuild=False,
    )


def _is_device_unsupported(exc: BaseException) -> bool:
    """Cause chain with a flow `DeviceUnsupportedError` (by class NAME)."""
    return any(type(node).__name__ == "DeviceUnsupportedError" for node in cause_chain(exc))
