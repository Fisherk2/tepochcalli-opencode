"""Refresh child seam (beta.26 T05): spawn, parse and log the flow refresh child.

Infrastructure adapter: owns HOW a refresh child is spawned/parsed/logged
(scrubbed, closed tokens, never on the wire); `server.py` owns WHEN. Must NOT
import `server` (no cycle) and imports no engine at module level.
"""

from __future__ import annotations

import contextlib
import json
import logging
import os
import re
import subprocess
import sys
from collections.abc import Sequence
from pathlib import Path
from typing import Final, NamedTuple

from tepochcalli_flow.config import (
    DEVICE_MESSAGE_TOKENS,
    OOM_MESSAGE_TOKENS,
    VAULT_ROOT_ENV,
    VRAM_CAUSES,
    Config,
    cause_chain,
    load_config,
)
from tepochcalli_flow.layout import DB_RELPATH

from tepochcalli_mcp.embedder import (
    EmbedderInsufficientVramError,
    EmbedderLatencyError,
    EmbedderModelError,
)

logger = logging.getLogger("tepochcalli_mcp")
"""Same channel as `server.py` (stderr + rotating `.tepochcalli/logs/tepochcalli-rag.log`)."""

_FRESH_REFRESH_TIMEOUT_SECONDS: Final = 3600
"""Bound of a refresh child subprocess (beta.24: 900 → 3600 s; safety ceiling, Obs.7).

Bounds both refresh children (normal Δ and rebuild).
"""

_CHILD_OOM_TOKENS: Final = OOM_MESSAGE_TOKENS
"""Child stderr OOM fragments (flow table; an explicit `cause=` is read first)."""

_CHILD_DEVICE_TOKENS: Final = DEVICE_MESSAGE_TOKENS
"""Child stderr device-missing fragments (same flow table)."""


def _log_json_event(level: int, event: dict[str, object]) -> None:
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


def _first_embed_failed_cause(stderr_text: str, secret: str | None) -> str | None:
    """FIRST `Discarded … embed_failed` line, scrubbed ≤300 (ADR-034), or `None`."""
    for line in stderr_text.splitlines():
        if "Discarded" in line and "embed_failed" in line:
            return _scrubbed_line(line, secret)
    return None


def _first_refresh_failure_line(stderr_text: str, secret: str | None) -> str | None:
    """FIRST child `tepochcalli_flow refresh:` line in the FULL stderr (D-4)."""
    for line in stderr_text.splitlines():
        if "tepochcalli_flow refresh:" in line:
            return _scrubbed_line(line, secret)
    return None


def _child_cause_token(first_cause: str | None) -> str | None:
    """Return the closed cause token; explicit `cause=` wins, unparsed stays `None`."""
    if first_cause is None:
        return None
    cause_match = re.search(rf"cause=({'|'.join(VRAM_CAUSES)})\b", first_cause)
    if cause_match is not None:
        return cause_match.group(1)
    lowered = first_cause.lower()
    if any(fragment in lowered for fragment in _CHILD_OOM_TOKENS):
        return "out_of_memory"
    if any(fragment in lowered for fragment in _CHILD_DEVICE_TOKENS):
        return "device_unavailable"
    return None


def _parse_child_vram_refusal(line: str | None) -> tuple[str, int, int] | None:
    """Parse the D-4 VRAM refusal ⇒ `(cause, free, required)` or `None` (never fabricated)."""
    if line is None or "E_INSUFFICIENT_VRAM" not in line:
        return None
    cause_match = re.search(rf"cause=({'|'.join(VRAM_CAUSES)})\b", line)
    cause = cause_match.group(1) if cause_match else _child_cause_token(line)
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


def _clean_file_entries(raw_files: list[object] | tuple[object, ...]) -> list[object]:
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
    """Forward captured child stderr lines to the parent log (scrubbed ≤300/line).

    In-process parity (D-5): progress traces reached this log directly.
    """
    for line in stderr_text.splitlines():
        if line.strip():
            logger.info("%s", _scrubbed_line(line, secret))


def _spawn_refresh_child(
    vault_root: Path, extra_flags: Sequence[str], *, secret: str | None
) -> _ChildOutcome:
    """Spawn `refresh <extra_flags>` and wait it out (shared core).

    Beta.24/T02 timeout semantics; spawn/timeout return as an outcome.
    """
    env = {**os.environ, VAULT_ROOT_ENV: str(vault_root)}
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
        )
        child_pid = proc.pid
        stdout_text, stderr_text = proc.communicate(timeout=_FRESH_REFRESH_TIMEOUT_SECONDS)
    except subprocess.TimeoutExpired as exc:
        tail_text = _coerce_text(exc.stderr) or _coerce_text(exc.output)
        if proc is not None:
            # Kill & reap like `subprocess.run` does on timeout, then collect.
            try:
                proc.kill()
                _collected_out, collected_err = proc.communicate()
            except Exception:  # noqa: BLE001 — best-effort reap; the event stands
                pass
            else:
                if collected_err:
                    tail_text = collected_err
        _forward_child_stderr(tail_text, secret)
        return _ChildOutcome(None, child_pid, "", tail_text, "timeout", None)
    except OSError as exc:
        return _ChildOutcome(
            None, child_pid, "", f"{type(exc).__name__}: {exc}", "spawn_failed", type(exc).__name__
        )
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
        "cause": _child_cause_token(first_cause),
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
    _log_json_event(logging.WARNING, event)


def _run_fresh_refresh_subprocess(
    vault_root: Path,
    *,
    index_models: set[str] | None = None,
    expected_model: str | None = None,
) -> dict[str, object]:
    """Rebuild child: `refresh --rebuild` (ADR-034; ONLY the mismatch path).

    Any failure is a bare `RuntimeError` WITHOUT child text, logged first as
    `fresh_refresh_failed` (success: `fresh_refresh_done`). Sole typed
    exception: a parsed D-4 VRAM refusal ⇒ `EmbedderInsufficientVramError`.
    """
    secret = _resolved_api_key(vault_root)
    models = sorted(index_models) if index_models else None

    def _fail(outcome: _ChildOutcome, *, kind: str | None = None) -> None:
        _log_child_failure(
            "fresh_refresh_failed",
            outcome,
            secret,
            counts={},
            extra={"index_models": models, "expected_model": expected_model},
            kind=kind,
        )

    outcome = _spawn_refresh_child(vault_root, ["--rebuild"], secret=secret)
    if outcome.failure_kind == "timeout":
        _fail(outcome)
        raise RuntimeError("fresh refresh timed out") from None
    if outcome.failure_kind == "spawn_failed":
        _fail(outcome)
        raise RuntimeError(f"fresh refresh spawn failed: {outcome.error_name}") from None
    if outcome.returncode != 0:
        _fail(outcome)
        # beta.26 T04: a parsed D-4 VRAM refusal travels typed (handlers map
        # it to `E_INSUFFICIENT_VRAM`); every other failure keeps the
        # historical bare `RuntimeError` → `E_MODEL_MISMATCH` behaviour.
        vram = _parse_child_vram_refusal(_first_refresh_failure_line(outcome.stderr_text, secret))
        if vram is not None:
            raise EmbedderInsufficientVramError(*vram) from None
        raise RuntimeError(f"fresh refresh subprocess exited {outcome.returncode}")
    try:
        counters, locked, _roots, raw_files = _parse_child_payload(
            outcome.stdout_text, require_roots=False
        )
    except Exception as exc:  # noqa: BLE001 — unreadable stdout = unproven rebuild
        _fail(outcome, kind="unparseable")
        raise RuntimeError(f"fresh refresh output unparseable: {type(exc).__name__}") from None
    result: dict[str, object] = {**counters, "locked": locked}
    if isinstance(raw_files, list) and raw_files:
        result["files"] = raw_files
    # ADR-034 observability (log-only, never wire): the FIRST Discarded/
    # embed_failed cause from the child stderr (the 500-char tail can cut
    # it) plus the child error-file count/reasons when `files` reports any.
    # They ride the internal result so `postcheck_failed` can carry them.
    done_event = _child_event_base(
        "fresh_refresh_done",
        outcome,
        secret,
        counts={**counters, "locked": locked},
        extra={"index_models": models, "expected_model": expected_model},
    )
    cause = _first_embed_failed_cause(outcome.stderr_text, secret)
    if cause is not None:
        done_event["embed_failed_cause"] = cause
        result["embed_failed_cause"] = cause
    error_count, error_reasons = _error_file_summary(raw_files)
    if error_count:
        done_event["error_files"] = error_count
        done_event["error_reasons"] = error_reasons
        result["error_files"] = error_count
        result["error_reasons"] = error_reasons
    _log_json_event(logging.INFO, done_event)
    return result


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
    cause_match = re.search(r"cause=(latency_gate|rate_limited)", line)
    cause = cause_match.group(1) if cause_match else "latency_gate"
    return int(latency_match.group(1)), int(threshold_match.group(1)), attempts, cause


def _run_normal_refresh_subprocess(
    vault_root: Path,
    *,
    directories: Sequence[str] | None = None,
    latency_gate: bool = True,
) -> dict[str, object]:
    """Run the normal local Δ in a child (beta.26 T05, D-5).

    `refresh` + `--root` per directory (none ⇒ configured roots) +
    `--no-latency-gate` iff gated off; NEVER `--rebuild`. Same report
    shape as in-process (caller cleans `files`). Failures log
    `refresh_child_failed` first, then translate without child text:
    VRAM ⇒ typed, gate line ⇒ latency (numbers intact), device
    signature ⇒ in-process `EmbedderModelError` text, else bare `RuntimeError`.
    """
    secret = _resolved_api_key(vault_root)
    flags: list[str] = []
    if directories is not None:
        for directory in directories:
            flags.extend(["--root", str(directory)])
    if not latency_gate:
        flags.append("--no-latency-gate")
    context: dict[str, object] = {
        "directories": list(directories) if directories is not None else None,
        "latency_gate": latency_gate,
    }

    def _fail(outcome: _ChildOutcome, *, kind: str | None = None) -> None:
        _log_child_failure(
            "refresh_child_failed", outcome, secret, counts={}, extra=context, kind=kind
        )

    outcome = _spawn_refresh_child(vault_root, flags, secret=secret)
    if outcome.failure_kind == "timeout":
        _fail(outcome)
        raise RuntimeError("refresh child timed out") from None
    if outcome.failure_kind == "spawn_failed":
        _fail(outcome)
        raise RuntimeError(f"refresh child spawn failed: {outcome.error_name}") from None
    if outcome.returncode != 0:
        _fail(outcome)
        first_line = _first_refresh_failure_line(outcome.stderr_text, secret)
        vram = _parse_child_vram_refusal(first_line)
        if vram is not None:
            raise EmbedderInsufficientVramError(*vram) from None
        latency = _parse_child_latency_refusal(first_line)
        if latency is not None:
            raise EmbedderLatencyError(*latency[:3], cause=latency[3]) from None
        # Text form of the device seam: class NAME in the captured stderr.
        if "DeviceUnsupportedError" in outcome.stderr_text:
            raise EmbedderModelError(
                "CUDA device unavailable in this torch build; run `uvx tepochcalli config embedder`"
            ) from None
        raise RuntimeError(f"refresh child subprocess exited {outcome.returncode}")
    try:
        counters, locked, roots, raw_files = _parse_child_payload(
            outcome.stdout_text, require_roots=True
        )
    except Exception as exc:  # noqa: BLE001 — unreadable stdout = unproven refresh
        _fail(outcome, kind="unparseable")
        raise RuntimeError(f"refresh child output unparseable: {type(exc).__name__}") from None
    result: dict[str, object] = {**counters, "locked": locked, "roots": roots}
    if isinstance(raw_files, list) and raw_files:
        result["files"] = raw_files
    done_event = _child_event_base(
        "refresh_child_done", outcome, secret, counts={**counters, "locked": locked}, extra=context
    )
    cause = _first_embed_failed_cause(outcome.stderr_text, secret)
    if cause is not None:
        # Log-only here (unlike the rebuild child, whose internal result feeds
        # the postcheck log extras): the wire report shape must not grow keys.
        done_event["embed_failed_cause"] = cause
    _log_json_event(logging.INFO, done_event)
    return result


def _is_device_unsupported(exc: BaseException) -> bool:
    """Cause chain with a flow `DeviceUnsupportedError` (by class NAME)."""
    return any(type(node).__name__ == "DeviceUnsupportedError" for node in cause_chain(exc))


def _update_sidecar_after_rebuild(vault_root: Path, config: Config) -> bool:
    """Sidecar `db/index-meta.json` to the rebuilt model (only if it exists).

    Rewritten atomically (`600`, `dims: null` — counters carry no dims); a
    missing sidecar is NOT invented (the wizard uses it as the I5 mark). A
    write failure is logged and swallowed: the index is already the truth.
    """
    sidecar = vault_root / DB_RELPATH.parent / "index-meta.json"
    if not sidecar.is_file():
        return False
    body = (
        json.dumps(
            {
                "model": config.embedding.model or None,
                "dims": None,
                "revision": config.embedding.revision or None,
            },
            ensure_ascii=False,
            separators=(",", ":"),
        )
        + "\n"
    )
    tmp = sidecar.parent / (sidecar.name + ".tmp")
    try:
        tmp.write_text(body, encoding="utf-8")
        with contextlib.suppress(OSError):
            tmp.chmod(0o600)
        os.replace(tmp, sidecar)
    except OSError:
        logger.warning("could not update the index sidecar after the rebuild")
        with contextlib.suppress(OSError):
            tmp.unlink(missing_ok=True)
        return False
    return True
