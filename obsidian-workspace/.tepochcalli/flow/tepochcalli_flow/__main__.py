"""Minimal CLI of the flow (T12, D24): `refresh` + `embed-check`.

Invoked by the Rust wizard via `CommandRunner` with the vault python
(`<vault>/.tepochcalli/venv/bin/python -m tepochcalli_flow …`, cwd = vault) and
`HF_HOME`/`SENTENCE_TRANSFORMERS_HOME` pointing to `.tepochcalli/models/`.
All contract output goes to stdout as ONE JSON line (the wizard parses
it); unexpected errors go to stderr with a nonzero code.

* `refresh`: one Δ cycle (`app.refresh_blocking`, the same entrypoint as the
  MCP `index_refresh`) and prints `{scanned, indexed, skipped, elapsed_ms}`.
* `embed-check --model <id>`: downloads the model with the flow route
  (`config.apply_model_cache_env` + `SentenceTransformer`), embeds the control
  phrase and prints `{ok, model, dims, rss_peak_bytes}` or `{ok: false,
  error_code}`. Peak RSS is measured IN THIS PROCESS (D25). The optional flag
  `--trust-remote-code` only activates after explicit wizard consent;
  there is no automatic activation nor in non-interactive mode.
* `probe-custom-code --model <id> --revision <sha>`: HF metadata ONLY (tag
  `custom_code`, `auto_map` of `config.json` and `.py` paths of the tree); it never
  downloads weights nor imports the model. Prints one JSON line with the verdict.
* `embed-probe` (F1.3): manual API probe the wizard asks for ONLY if the
  user chooses it at V-12. No base URL (the wizard does not know the native
  endpoint): model/key/version arrive via the child env
  (`TEPOCHCALLI_PROBE_MODEL`/`_API_KEY`/`_API_VERSION`, never argv) and it exits with
  ONE scrubbed JSON line `{ok, dims, latency_ms, cause}`.
"""

from __future__ import annotations

import argparse
import json
import logging
import os
import sys
import tempfile
import time
from collections.abc import Callable, Sequence
from dataclasses import asdict, replace
from pathlib import Path
from typing import TYPE_CHECKING, Final

from .config import EMBED_TIMEOUT_SECONDS, is_sha40, provider_cause_token
from .latency_gate import ProviderLatencyGateError
from .vram import InsufficientVramError

if TYPE_CHECKING:
    from sentence_transformers import SentenceTransformer

CONTROL_PHRASE: Final = "tepochcalli embedding check"
"""Control phrase of the gate (AC T12/T11: contract-frozen literal)."""

ERROR_MODEL_INVALID: Final = "E_MODEL_INVALID"
"""Gatekeeper code: the repo is not an embedding model (plan §5.4)."""

ERROR_MODEL_DOWNLOAD_FAILED: Final = "E_MODEL_DOWNLOAD_FAILED"
"""Snapshot network/download failure; the code travels to the wizard panel."""

ERROR_MODEL_LOAD_FAILED: Final = "E_MODEL_LOAD_FAILED"
"""Load/device failure; also the unknown-cause fallback."""

ERROR_DEVICE_UNSUPPORTED: Final = "E_DEVICE_UNSUPPORTED"
"""The installed CUDA wheel does not compile the GPU's architecture (ADR-027 §6)."""

SHA40_DETAIL: Final = "revision must be a 40-hex commit SHA, never a branch or tag"
"""Canonical detail of the rejection of a non-SHA40 `revision` (ADR-020 §4.5)."""

# Bounded heuristic, not an HF/transformers taxonomy: the download exception
# names (huggingface_hub 1.33.0, verified in its doc) suffice
# plus stable markers of “repo that is not an embedding model”.
_DOWNLOAD_ERROR_NAMES: Final = frozenset(
    {
        "HfHubHTTPError",
        "EntryNotFoundError",
        "LocalEntryNotFoundError",
        "RemoteEntryNotFoundError",
        "OfflineModeIsEnabled",
        "HTTPError",
        "URLError",
        "ConnectError",
        "ConnectTimeout",
        "ReadTimeout",
        "TimeoutException",
    }
)
_NOT_EMBEDDING_MARKERS: Final = (
    "not a sentence-transformers",
    "no sentence-transformers model found",
    "not an embedding model",
)


def classify_hub_error(exc: Exception) -> str:
    """Classifies the cause (embed gate and probe) at a single point (without importing HF).

    Only looks at class names and text markers: network before identity
    (an HTTP error can name the model), and load as safe fallback so that
    an unknown cause never disguises itself as `E_MODEL_INVALID`.
    """
    names = {base.__name__ for base in type(exc).__mro__}
    if "DeviceUnsupportedError" in names:
        return ERROR_DEVICE_UNSUPPORTED
    if _DOWNLOAD_ERROR_NAMES.intersection(names):
        return ERROR_MODEL_DOWNLOAD_FAILED
    detail = str(exc).lower()
    if any(marker in detail for marker in _NOT_EMBEDDING_MARKERS):
        return ERROR_MODEL_INVALID
    return ERROR_MODEL_LOAD_FAILED


class DeviceUnsupportedError(Exception):
    """The requested GPU (CUDA device) is not among the installed wheel's architectures."""


# Rule copied from torch 2.14.1 `torch/cuda/__init__.py` (pinned venv):
# `_extract_arch_version` (lines 282-286), `_CompatInterval.__contains__`
# (300-304: same major, minor >= start, outside `exclude`), `_CompatSet`
# (314-327: exact membership) and `DEVICE_REQUIREMENT` (339-360). The BASE
# table is used: the pinned wheels are CUDA 12.6/13.0 (<13.2), so
# `DEVICE_REQUIREMENT_POST_JETSON_SBSA_UNIFICATION` does not apply (365-371).
_COMPAT_INTERVALS: Final = {
    50: (50, frozenset({53})),
    52: (52, frozenset({53})),
    60: (60, frozenset({62})),
    61: (61, frozenset({62})),
    70: (70, frozenset({72})),
    75: (75, frozenset()),
    80: (80, frozenset({87})),
    86: (86, frozenset({87})),
    89: (89, frozenset()),
    90: (90, frozenset()),
    100: (100, frozenset({101})),
    103: (103, frozenset()),
    120: (120, frozenset()),
    121: (121, frozenset()),
}
_COMPAT_SETS: Final = {
    53: frozenset({53}),
    62: frozenset({62}),
    72: frozenset({72}),
    87: frozenset({87}),
    101: frozenset({101, 110}),
    110: frozenset({101, 110}),
}


def _arch_code(arch: str) -> int | None:
    """CC code of an arch (`sm_61`/`compute_86a` → 61/86); `None` if it does not parse."""
    parts = arch.split("_", maxsplit=2)
    if len(parts) < 2:
        return None
    base = parts[1].removesuffix("a").removesuffix("f")
    try:
        return int(base)
    except ValueError:
        return None


def _code_supports_device(device_code: int, code: int) -> bool:
    """Compatibility of an `sm_<code>` binary with a `<device_code>` device."""
    members = _COMPAT_SETS.get(code)
    if members is not None:
        return device_code in members
    interval = _COMPAT_INTERVALS.get(code)
    if interval is not None:
        start, exclude = interval
        return (
            device_code not in exclude
            and device_code // 10 == start // 10
            and device_code % 10 >= start % 10
        )
    # Code unknown to the table: torch's fallback is the open interval
    # from that code (`_code_compatible_with_device`, lines 419-421).
    return device_code // 10 == code // 10 and device_code % 10 >= code % 10


def _cuda_arch_supported(major: int, minor: int, arch_list: object) -> bool:
    """Check whether any wheel arch compiles CC `(major, minor)` (pure, no torch)."""
    device_code = major * 10 + minor
    if not isinstance(arch_list, (list, tuple)):
        return False
    return any(
        (code := _arch_code(arch)) is not None and _code_supports_device(device_code, code)
        for arch in arch_list
        if isinstance(arch, str)
    )


def _hip_arch_supported(gcn_arch: str, arch_list: object) -> bool:
    """Check whether the HIP wheel compiles the device's gfx (normalized membership).

    Both faces normalize by lowercase `split(":")[0]`: the device
    reports forms like `gfx1100:sramecc+` and the arch list entries `gfx1100`
    (or the reverse). Pure, no torch.
    """
    gfx = gcn_arch.split(":")[0].lower()
    if not gfx or not isinstance(arch_list, (list, tuple)):
        return False
    return any(isinstance(arch, str) and arch.split(":")[0].lower() == gfx for arch in arch_list)


def _precheck_cuda_device(device: str | None) -> None:
    """ADR-027/028 typed gate: device with no kernels in the wheel ⇒ clear error.

    A `cuda*` device with no usable CUDA build (`is_available()` false or
    `torch.cuda` API absent) is typed `DeviceUnsupportedError`, never silence:
    before it degraded to an opaque embedder `AssertionError`. With a build already
    available, the remaining attributes are touched via `getattr` with default
    (with no readable capability the rest of the precheck is skipped). With an HIP build
    (`torch.version.hip` truthy, ADR-028) the rule is another branch: the device's
    gfx (`gcnArchName`) must belong to the HIP `get_arch_list()` — the
    CUDA sm_ rule would falsely block on ROCm.
    """
    if device is None or not device.startswith("cuda"):
        return
    try:
        import torch
    except Exception as exc:  # noqa: BLE001 — with no torch there is no possible CUDA build
        raise DeviceUnsupportedError(
            f"device {device!r} requires a CUDA build of torch (torch import failed: "
            f"{type(exc).__name__}); rerun with device=cpu"
        ) from None

    cuda = getattr(torch, "cuda", None)
    is_available = getattr(cuda, "is_available", None)
    capability = getattr(cuda, "get_device_capability", None)
    arch_list = getattr(cuda, "get_arch_list", None)
    if not callable(is_available) or not callable(arch_list):
        raise DeviceUnsupportedError(
            f"device {device!r} requires a CUDA build of torch (torch.cuda unavailable "
            "in this build); rerun with device=cpu"
        )
    if not is_available():
        raise DeviceUnsupportedError(
            f"device {device!r} requested but CUDA is not available in this torch "
            "build; rerun with device=cpu"
        )
    index = 0
    if device.startswith("cuda:"):
        try:
            index = int(device.split(":", maxsplit=1)[1])
        except ValueError:
            return
    else:
        current = getattr(cuda, "current_device", None)
        if callable(current):
            try:
                index = int(current())
            except Exception:  # noqa: BLE001 — with no readable device the precheck is skipped
                return
    if getattr(getattr(torch, "version", None), "hip", None):
        properties = getattr(cuda, "get_device_properties", None)
        if not callable(properties):
            return
        try:
            gcn = getattr(properties(index), "gcnArchName", None)
        except Exception:  # noqa: BLE001 — with no readable properties the precheck is skipped
            return
        if not isinstance(gcn, str) or not gcn:
            return
        archs = arch_list()
        if _hip_arch_supported(gcn, archs):
            return
        parts = (
            [a.split(":")[0] for a in archs if isinstance(a, str)]
            if isinstance(archs, (list, tuple))
            else []
        )
        known = ", ".join(parts[:8])
        if len(parts) > 8:
            known += f" (+{len(parts) - 8} more)"
        gfx = gcn.split(":")[0].lower()
        raise DeviceUnsupportedError(
            f"GPU architecture {gfx} is not supported by this torch build "
            f"(archs: {known or 'none'}); rerun with device=cpu"
        )
    if not callable(capability):
        return
    major, minor = capability(index)
    archs = arch_list()
    if _cuda_arch_supported(int(major), int(minor), archs):
        return
    known = (
        ", ".join(a for a in archs if isinstance(a, str))
        if isinstance(archs, (list, tuple)) and archs
        else "none"
    )
    raise DeviceUnsupportedError(
        f"GPU compute capability {major}.{minor} is not supported by this torch "
        f"build (archs: {known}); install the cu126 wheel for cc<7.5 "
        "or rerun with device=cpu"
    )


def _revision_rejection(revision: str | None) -> dict[str, str] | None:
    """Rejection payload if `revision` is not SHA40; `None` if accepted.

    CLI edge guard (ADR-020 §4.5), shared by `embed-check` and
    `probe-custom-code`: a non-SHA `--revision` is rejected BEFORE touching the network.
    `None` (inherited revision) is accepted.
    """
    if revision is None or is_sha40(revision):
        return None
    return {"detail": SHA40_DETAIL}


class EmbedCheckError(Exception):
    """The embed-check could not be measured (platform without `resource`, etc.)."""


def run_refresh(
    rebuild: bool = False,
    directories: Sequence[str] | None = None,
    latency_gate: bool = True,
) -> dict[str, object]:
    """One Δ cycle over the vault and its `RefreshReport` as a dict (test seam).

    Lazy import of `app` (drags `cocoindex`): the CLI import and its
    `--help` do not pay engine startup. The vault root comes from
    `TEPOCHCALLI_VAULT_ROOT` if set (tests, MCP) or from the cwd (the wizard sets it
    as cwd when invoking). `rebuild=True` (ADR-034, internal `--rebuild` flag)
    is passed ONLY by the MCP fresh mismatch child: the wizard and the normal
    Δ never pass it, and the hot MCP process never does either.
    `directories`/`latency_gate` (beta.26 T05, `--root`/`--no-latency-gate`)
    thread to `refresh_blocking`; defaults keep the wizard's no-argument
    invocation byte-identical (configured roots, gate ON).
    """
    from .app import VAULT_ROOT_ENV, refresh_blocking

    os.environ.setdefault(VAULT_ROOT_ENV, str(Path.cwd()))
    # Progress traces are INFO on stderr (TD-2): a bare CLI process has no
    # handler and would drop them; the MCP parent forwards captured child
    # stderr into its own log (beta.26 D-5). No-op when already configured.
    logging.basicConfig(stream=sys.stderr, level=logging.INFO)
    report = refresh_blocking(directories, latency_gate=latency_gate, rebuild=rebuild)
    payload: dict[str, object] = {
        "scanned": report.scanned,
        "indexed": report.indexed,
        "skipped": report.skipped,
        "elapsed_ms": report.elapsed_ms,
        # Additive (beta.23): the fresh-subprocess MCP rebuild needs to
        # distinguish “held lock” from a real empty pass; the wizard parser
        # ignores the extra key.
        "locked": report.locked,
        # Additive (beta.26 T05): the roots actually indexed, so the MCP
        # normal child can return the same report shape; consumers ignore
        # unknown keys (`locked` precedent).
        "roots": list(report.roots),
    }
    # Additive (beta.24): the child `files` detail (binaries/problems only,
    # by-design semantics unchanged) so the MCP fresh rebuild can pass it
    # through on the wire; consumers ignore unknown keys (`locked` precedent).
    report_files = getattr(report, "files", ())
    if report_files:
        payload["files"] = [asdict(entry) for entry in report_files]
    return payload


def build_embedder_for_model(
    model: str,
    revision: str | None = None,
    *,
    trust_remote_code: bool = False,
    device: str | None = None,
) -> SentenceTransformer:
    """Materializes the snapshot of `model@revision` and loads it from the stable path.

    It is the SAME materialization as the write path (`model_store.ensure_local_model`):
    `<models>/<slug>@<sha>/` with pinned `revision`. The wizard's `embed-check`
    (F6) uses this function; the read path never downloads. With no `revision`, the
    vault's is inherited: it must come declared in the TOML as a 40-hex SHA.
    `trust_remote_code` arrives ONLY from the explicit flag after Rust consent.
    """
    from sentence_transformers import SentenceTransformer

    # S2: the root comes from `config` (no engine), NOT from `.app` — importing `app`
    # drags cocoindex + lancedb connector into cold gate startup.
    from .config import load_config, resolve_vault_root
    from .model_store import ensure_local_model

    config = load_config(resolve_vault_root())
    config.apply_model_cache_env()
    candidate = replace(
        config,
        embedding=replace(
            config.embedding,
            model=model,
            revision=revision or config.embedding.revision,
            trust_remote_code=trust_remote_code,
        ),
    )
    # Per-run consent governs download and load; the TOML
    # (`config.embedding.trust_remote_code`) does NOT authorize downloading (ADR-020 §4.4).
    # `device=` is the persisted one (ADR-026): if the installed wheel does not support
    # the device, the load error rises as a gate failure — no fallback.
    return SentenceTransformer(
        str(ensure_local_model(candidate, trust_remote_code=trust_remote_code)),
        trust_remote_code=trust_remote_code,
        device=device,
    )


def rss_peak_bytes() -> int:
    """Peak RSS of the current process, normalized to BYTES (OM-6).

    `resource.getrusage(RUSAGE_SELF).ru_maxrss` reports kilobytes on Linux and
    bytes on macOS: the platform branch is the contract, not a detail.
    """
    try:
        import resource
    except ImportError as exc:
        raise EmbedCheckError(
            "RSS measurement unavailable on this platform (POSIX required)"
        ) from exc
    peak = int(resource.getrusage(resource.RUSAGE_SELF).ru_maxrss)
    if sys.platform == "darwin":
        return peak
    return peak * 1024


def cmd_embed_check(
    model: str,
    revision: str | None = None,
    *,
    trust_remote_code: bool = False,
    device: str | None = None,
) -> dict[str, object]:
    """Run `embed-check` for `model` and returns the JSON verdict.

    Materializes `<models>/<slug>@<revision>/` (a single function,
    `model_store.ensure_local_model`) and validates with the control phrase. A
    single seam (`classify_hub_error`) separates causes with a bounded
    heuristic: non-embedding tags (`E_MODEL_INVALID`), network/download
    (`E_MODEL_DOWNLOAD_FAILED`), architecture with no kernels in the wheel
    (`E_DEVICE_UNSUPPORTED`, ADR-027 precheck before building) and
    load/device (`E_MODEL_LOAD_FAILED`, fallback code). The real
    `detail` is preserved (≤300 chars).
    """
    rejection = _revision_rejection(revision)
    if rejection is not None:
        return {"ok": False, "model": model, "error_code": ERROR_MODEL_INVALID, **rejection}
    try:
        _precheck_cuda_device(device)
        vector = build_embedder_for_model(
            model, revision, trust_remote_code=trust_remote_code, device=device
        ).encode(CONTROL_PHRASE)
        return {
            "ok": True,
            "model": model,
            "dims": len(vector),
            "rss_peak_bytes": rss_peak_bytes(),
        }
    except Exception as exc:
        return {
            "ok": False,
            "model": model,
            "error_code": classify_hub_error(exc),
            "detail": str(exc)[:300],
        }


def _probe_cause(exc: Exception) -> str:
    """Return the closed provider-cause token (F1.5), via the flow's SINGLE table.

    Corrector: `config.provider_cause_token` is the only status→token table;
    this wrapper only adds the historical `network` fallback for the unclassified.
    Never `str(exc)` — it may contain the key (plan §9).
    """
    return provider_cause_token(exc) or "network"


def _embedding_dims(response: object) -> int:
    """Dims of the first embedding (`data[0]` LiteLLM dict or object)."""
    data = response.get("data") if isinstance(response, dict) else getattr(response, "data", None)
    first = data[0]  # type: ignore[index]
    embedding = first.get("embedding") if isinstance(first, dict) else first.embedding
    return len(embedding)  # type: ignore[arg-type]


def cmd_embed_probe(
    model: str,
    api_key: str,
    api_version: str = "",
    *,
    embed_fn: Callable[..., object] | None = None,
) -> dict[str, object]:
    """ONE call to the installed LiteLLM op (F1.3) and a scrubbed verdict.

    No base (this is the subcommand's only path): `litellm_model_and_kwargs`
    with `api_base=None` leaves the native id as-is and only adds `api_version`
    if the wizard passed it (today always empty; the Azure route does not go through here).
    With no key there is no call: `auth` cause without touching the network.
    """
    if not api_key:
        return {"ok": False, "cause": "auth"}
    if embed_fn is None:
        import litellm

        embed_fn = litellm.embedding
    from .config import litellm_model_and_kwargs

    effective, kwargs = litellm_model_and_kwargs(model, None, api_version or None)
    started = time.perf_counter()
    try:
        # Kwargs come from `litellm_model_and_kwargs` (built dict); the
        # installed `litellm.embedding` signature does not accept that typed unpack.
        # `timeout` goes explicit: the pinned `litellm.embedding` signature
        # accepts it (own parameter, default 600) — shared constant 120 s.
        response = embed_fn(  # type: ignore[call-overload]
            model=effective, input="test", api_key=api_key, timeout=EMBED_TIMEOUT_SECONDS, **kwargs
        )
    except Exception as exc:  # noqa: BLE001 — the token travels; the message, never
        return {"ok": False, "cause": _probe_cause(exc)}
    try:
        dims = _embedding_dims(response)
    except Exception:  # noqa: BLE001 — unusable response: closed cause
        return {"ok": False, "cause": "bad_request"}
    return {
        "ok": True,
        "dims": dims,
        "latency_ms": int((time.perf_counter() - started) * 1000),
    }


def _probe_hub_metadata(
    repo_id: str, revision: str
) -> tuple[frozenset[str], dict[str, object], list[str]]:
    """HF tag + `auto_map` of config.json + `.py` paths of the tree, WITHOUT weights.

    APIs verified in `huggingface_hub 1.33.0`:
    https://github.com/huggingface/huggingface_hub/blob/v1.33.0/docs/source/en/package_reference/hf_api.md
    (`HfApi.model_info`, `HfApi.list_repo_tree`) and the download guide for
    a SINGLE `hf_hub_download` file (`config.json`). `snapshot_download` is never called
    nor is the model imported. The manifest download goes to a
    TEMPORARY cache outside the vault (ADR-017: nothing outside the vault, not even in
    `~/.cache`), and the tree is listed with `model_store.hub_tree_paths`.
    """
    from huggingface_hub import HfApi, hf_hub_download

    from .model_store import hub_tree_paths

    api = HfApi()
    info = api.model_info(repo_id, revision=revision)
    tags = frozenset(info.tags or ())
    # A single metadata file, in a temporary cache: never the weights.
    with tempfile.TemporaryDirectory() as hub_cache:
        config_path = hf_hub_download(
            repo_id, filename="config.json", revision=revision, cache_dir=hub_cache
        )
        raw = json.loads(Path(config_path).read_text(encoding="utf-8"))
    config: dict[str, object] = raw if isinstance(raw, dict) else {}
    py_files = hub_tree_paths(repo_id, revision, suffix=".py")
    return tags, config, py_files


def cmd_probe_custom_code(repo_id: str, revision: str) -> dict[str, object]:
    """Remote-code verdict of the pinned repo, without downloading weights nor importing it."""
    rejection = _revision_rejection(revision)
    if rejection is not None:
        return {"ok": False, "error": ERROR_MODEL_INVALID, **rejection}
    try:
        tags, config, py_files = _probe_hub_metadata(repo_id, revision)
        return {
            "ok": True,
            "custom_code": "custom_code" in tags or bool(config.get("auto_map")),
            "py_files": py_files,
            "repo": repo_id,
            "revision": revision,
        }
    except Exception as exc:  # noqa: BLE001 — the detail travels through the canonical channel
        return {
            "ok": False,
            "error": classify_hub_error(exc),
            "detail": str(exc)[:300],
        }


def main(argv: list[str] | None = None) -> int:
    """Entrypoint: parses the subcommand, prints its JSON to stdout, returns the exit."""
    parser = argparse.ArgumentParser(
        prog="python -m tepochcalli_flow",
        description="Minimal flow CLI: refresh + embed-check + probe-custom-code + embed-probe.",
    )
    sub = parser.add_subparsers(dest="command", required=True)
    refresh_parser = sub.add_parser(
        "refresh", help="indexes the vault and prints the RefreshReport as JSON"
    )
    refresh_parser.add_argument(
        "--rebuild",
        action="store_true",
        help="ADR-034 internal: wipe derived artifacts and rebuild from scratch "
        "(only the MCP model-mismatch fresh child passes this)",
    )
    refresh_parser.add_argument(
        "--root",
        action="append",
        dest="roots",
        default=None,
        metavar="DIR",
        help="index this vault-relative root instead of the configured ones "
        "(repeatable; beta.26: the MCP normal local child passes one per root)",
    )
    refresh_parser.add_argument(
        "--no-latency-gate",
        action="store_false",
        dest="latency_gate",
        default=True,
        help="skip the provider latency gate (beta.26: only the MCP add_source "
        "route passes this; the default keeps the gate ON)",
    )
    embed = sub.add_parser("embed-check", help="test-embed gate: control phrase + peak RSS")
    embed.add_argument("--model", required=True, help="HuggingFace model id")
    embed.add_argument(
        "--revision",
        default=None,
        help="HF revision SHA (40 hex; must come from tepochcalli.toml)",
    )
    embed.add_argument(
        "--trust-remote-code",
        action="store_true",
        help="only after explicit informed consent from the user in the wizard",
    )
    embed.add_argument(
        "--device",
        default=None,
        help="persisted device to load (ADR-026); without it, library detection",
    )
    probe = sub.add_parser(
        "probe-custom-code", help="queries tag/auto_map/.py of the repo without downloading weights"
    )
    probe.add_argument("--model", required=True, help="HuggingFace model id")
    probe.add_argument("--revision", required=True, help="40-hex SHA of the commit")
    sub.add_parser(
        "embed-probe",
        help="manual F1.3 probe: model/key via env (TEPOCHCALLI_PROBE_*), never argv",
    )
    args = parser.parse_args(argv)
    payload: object
    try:
        if args.command == "refresh":
            payload = run_refresh(
                rebuild=args.rebuild, directories=args.roots, latency_gate=args.latency_gate
            )
        elif args.command == "probe-custom-code":
            payload = cmd_probe_custom_code(args.model, args.revision)
        elif args.command == "embed-probe":
            payload = cmd_embed_probe(
                os.environ.get("TEPOCHCALLI_PROBE_MODEL", ""),
                os.environ.get("TEPOCHCALLI_PROBE_API_KEY", ""),
                os.environ.get("TEPOCHCALLI_PROBE_API_VERSION", ""),
            )
        else:
            payload = cmd_embed_check(
                args.model,
                args.revision,
                trust_remote_code=args.trust_remote_code,
                device=args.device,
            )
    except InsufficientVramError as exc:
        # D-4 channel (beta.26 T03): the typed line travels verbatim (str, not
        # repr) so the parent parses the closed token + numbers from it.
        print(f"tepochcalli_flow {args.command}: {exc}", file=sys.stderr)
        return 1
    except ProviderLatencyGateError as exc:
        # D-4 channel (beta.26 T05): closed token + measured numbers only —
        # never provider text — so the parent maps it to `E_PROVIDER_LATENCY`.
        attempts = ",".join(str(int(attempt)) for attempt in getattr(exc, "attempts_ms", ()))
        cause = getattr(exc, "cause", "latency_gate")
        print(
            f"tepochcalli_flow {args.command}: E_PROVIDER_LATENCY "
            f"latency_ms={int(exc.latency_ms)} threshold_ms={int(exc.threshold_ms)} "
            f"attempts_ms={attempts} cause={cause}",
            file=sys.stderr,
        )
        return 1
    except Exception as exc:  # noqa: BLE001 — the full traceback goes to stderr, never to the JSON
        print(f"tepochcalli_flow {args.command}: {exc!r}", file=sys.stderr)
        return 1
    json.dump(payload, sys.stdout)
    sys.stdout.write("\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
