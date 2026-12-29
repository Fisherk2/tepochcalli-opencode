"""Materialization of the local embedder snapshot — a single function (T6/D59).

The write path (refresh) and the CLI `embed-check` call here to guarantee
`<vault>/.tepochcalli/models/<slug>@<sha>/`. The read path (MCP) does **not** call:
it only requires the snapshot with `snapshot_defect`
(`tepochcalli_mcp.embedder.require_local_model`)
and never downloads.

**Why in the flow and not in the wizard (D25):** the Rust wizard does not download
models; it runs the Python CLI (`embed-check`), the only one that talks to
HuggingFace. The download uses `revision=<sha>` and a STABLE cache inside
`<models>/.cache/<slug>@<sha>/`; afterwards `SentenceTransformer.save(<stable>)`
materializes the stable directory, the staging of the attempt is deleted and, once
the snapshot is published, the cache (which is never used again). If the
stable is already COMPLETE (`snapshot_defect` empty) nothing is downloaded; if it ended up
defective from a cut, it is discarded and re-materialized (honest idempotence),
except in offline mode (`HF_HUB_OFFLINE`/`TRANSFORMERS_OFFLINE` in the environment):
then the defect is reported without deleting or downloading — the wizard gate
runs offline against the snapshot the HF CLI already downloaded (beta.13).

**Resumption (correction): does NOT exist between processes.** `huggingface_hub 1.33.0`
downloads each blob to `<etag>.<uuid>.incomplete` and deletes it in a `finally`; the
retries with `Range` only happen WITHIN a run. Cancellation is
owned by the Rust wizard (SIGINT + rollback V-18); there are no signals nor
degraded installation mode here.

APIs verified in `huggingface_hub 1.33.0` (installed + official docs):
`dry_run=True` of `snapshot_download` returns `DryRunFileInfo` with `file_size`
and `will_download` (https://github.com/huggingface/huggingface_hub/blob/v1.33.0/docs/source/en/guides/download.md);
`HfApi().list_repo_tree(repo_id, revision=, recursive=True)` gives `RepoFile.path`
(https://github.com/huggingface/huggingface_hub/blob/v1.33.0/docs/source/en/package_reference/hf_api.md);
`tqdm_class` is passed to `snapshot_download`, NOT to each `hf_hub_download`
(`_snapshot_download.py:202-206` of the pin).

Signature verified in the pin: `SentenceTransformer(model_name_or_path, *,
cache_folder=None, revision=None, device=None, ...)` (`sentence_transformers/
sentence_transformer/model.py:154-176`) and `SentenceTransformer.save(path: str,
...)` (`sentence_transformers/base/model.py:715-725`), which creates the directory and
writes the model reusable by `SentenceTransformer(path)`.
"""

from __future__ import annotations

import fnmatch
import logging
import os
import shutil
import sys
import tempfile
from collections.abc import Callable, Sequence
from pathlib import Path
from typing import TYPE_CHECKING, Final, Protocol

from .config import Config, model_slug

if TYPE_CHECKING:
    # Annotation-only (S4b): the runtime import lives in `_progress_class`,
    # so importing this module never drags `huggingface_hub` into MCP startup.
    from huggingface_hub.utils.tqdm import tqdm as hub_tqdm

logger = logging.getLogger(__name__)

_WEIGHT_FILES: Final = ("model.safetensors", "pytorch_model.bin")
"""Weights the library accepts (`SAFE_WEIGHTS_NAME`/`WEIGHTS_NAME` of transformers, verified
pin): `SentenceTransformer.save()` writes safetensors.

shortcut: the sharded snapshot (`model.safetensors.index.json`) is not recognized; supported
models have single-file weights — add it if one with shards is adopted.
"""

_HUB_SNAPSHOTS_DIR: Final = "snapshots"
"""Level of the HuggingFace hub cache layout: `models--<slug>/snapshots/<sha>/`."""

_HEAVY_FORMAT_GLOBS: Final = (
    "onnx/*",
    "openvino/*",
    "openvino_model.*",
    "*.h5",
    "*.onnx",
    "*.msgpack",
)
"""Alternative formats that are NOT downloaded (lowercase globs): the repo tree
excludes them from `allow_patterns`. They are FORMAT patterns, repo-agnostic:
what is downloaded is always derived from the real tree of the chosen model, never from a
file list nor from a fixed size.

`openvino_model.*` is the OpenVINO variant at the repo ROOT, which `openvino/*`
does not cover: measured on a catalog embedder with both, `allow_patterns` downloaded
1.905 GB when 0.658 GB were needed — the difference was `openvino_model.bin`
and `openvino_model.xml`, formats the library does not load.

The real weights (`_WEIGHT_FILES`) fall in no glob: `pytorch_model.bin`
IS prefetched — before, a substring marker excluded it by mistake, and a
`*.bin` would throw them away too.

shortcut: covers onnx/openvino/tensorflow(`.h5`)/flax(`.msgpack`); add another
glob if a new heavy format appears.
"""


class _DryRunInfo(Protocol):
    """The two fields of `DryRunFileInfo` the real denominator needs."""

    file_size: int | None
    will_download: bool


class _LoadableModel(Protocol):
    """Minimal surface we use of the loaded model (only `save`)."""

    def save(self, path: str) -> None:
        """Write the model and its config to `path` (creates the directory)."""
        ...


type ModelLoader = Callable[..., _LoadableModel]
"""Injectable loader (`SentenceTransformer` in production; double in tests)."""


def _progress_class(total: int | None) -> type[hub_tqdm]:
    """Progress bar class for a download: percentage only with a real total.

    The Hub `tqdm` import and its two subclasses live HERE (S4b): importing
    this module — the MCP startup chain reaches it via
    `tepochcalli_mcp.embedder` (`snapshot_defect`) — must not drag
    `huggingface_hub` into the boot. Reached only when a download runs.
    """
    from huggingface_hub.utils.tqdm import tqdm as hub_tqdm

    class _StderrTqdm(hub_tqdm):
        """HF bar on stderr, visible even if stderr is a pipe (non-TTY).

        HF injects `disable=is_tqdm_disabled(log_level)`, which with the logger at WARNING
        is worth `None` (`huggingface_hub/utils/tqdm.py:342` of the pin), and then `tqdm`
        4.70.1 turns the bar off for non-TTY (`tqdm/std.py:979-980`). The wizard reads stderr
        through a pipe: without this explicit `disable=False` the user does not see the download.
        `HF_HUB_DISABLE_PROGRESS_BARS`/`disable_progress_bars()` keep ruling:
        `hub_tqdm.__init__` reapplies them afterwards (`utils/tqdm.py:242`).
        """

        def __init__(self, *args: object, **kwargs: object) -> None:
            kwargs["file"] = sys.stderr
            kwargs["disable"] = False
            super().__init__(*args, **kwargs)  # type: ignore[no-untyped-call]  # unannotated HF tqdm

    class _StatusOnlyTqdm(_StderrTqdm):
        """Without `{percentage}`: with an unknown total only status text is emitted."""

        def __init__(self, *args: object, **kwargs: object) -> None:
            kwargs["bar_format"] = "{desc}: {n_fmt} [{elapsed}, {rate_fmt}]"
            super().__init__(*args, **kwargs)

    return _StderrTqdm if total else _StatusOnlyTqdm


def _download_status(repo_id: str, revision: str, total: int | None) -> str:
    """Status text of the download start, with NO invented percentages."""
    if total is None:
        return f"downloading {repo_id}@{revision}: unknown size, no percentage"
    if total == 0:
        return f"downloading {repo_id}@{revision}: no pending downloads"
    return f"downloading {repo_id}@{revision}: {total} bytes pending"


def _pending_download_bytes(entries: Sequence[_DryRunInfo]) -> int | None:
    """REAL denominator: sums `file_size` of the files that `will_download`.

    An unknown `file_size` among the pending invalidates the total: `None`
    forces status text instead of a fabricated `%`. Already-cached ones do not count.
    """
    total = 0
    for entry in entries:
        if not entry.will_download:
            continue
        if entry.file_size is None:
            return None
        total += entry.file_size
    return total


def hub_tree_paths(repo_id: str, revision: str, *, suffix: str | None = None) -> list[str]:
    """Paths of `RepoFile` of the pinned tree (v1.33.0, `HfApi.list_repo_tree`).

    `suffix` filters by ending (the remote-code probe asks for `.py`).
    """
    from huggingface_hub import HfApi, RepoFile

    return sorted(
        item.path
        for item in HfApi().list_repo_tree(repo_id, revision=revision, recursive=True)
        if isinstance(item, RepoFile) and (suffix is None or item.path.endswith(suffix))
    )


def _hub_dry_run(
    repo_id: str, revision: str, cache_dir: str, allow_patterns: list[str]
) -> Sequence[_DryRunInfo]:
    """METADATA only: what-would-download, without downloading any blob (no bar)."""
    from huggingface_hub import snapshot_download

    return snapshot_download(
        repo_id,
        revision=revision,
        cache_dir=cache_dir,
        allow_patterns=allow_patterns,
        dry_run=True,
    )


def _hub_snapshot(
    repo_id: str,
    revision: str,
    cache_dir: str,
    allow_patterns: list[str],
    tqdm_class: type[hub_tqdm],
) -> None:
    """Real filtered download, with the bar on stderr (v1.33.0, `tqdm_class`)."""
    from huggingface_hub import snapshot_download

    snapshot_download(
        repo_id,
        revision=revision,
        cache_dir=cache_dir,
        allow_patterns=allow_patterns,
        tqdm_class=tqdm_class,
    )


def _is_heavy_format(path: str) -> bool:
    """Indicate whether `path` is an alternative (onnx/openvino/tf/flax) format not used."""
    lowered = path.lower()
    return any(fnmatch.fnmatch(lowered, pattern) for pattern in _HEAVY_FORMAT_GLOBS)


def _download_allow_patterns(repo_id: str, revision: str) -> list[str]:
    """All files of the tree except the heavy formats the embedder does not use."""
    patterns: list[str] = []
    for path in hub_tree_paths(repo_id, revision):
        if _is_heavy_format(path):
            continue
        patterns.append(path)
    return patterns


def is_materialized(config: Config) -> bool:
    """Indicate whether the stable snapshot exists and is NOT empty (no network)."""
    path = config.embedding_model_path
    return path.is_dir() and any(path.iterdir())


def snapshot_defect(path: Path, revision: str) -> str | None:
    """Return what the snapshot lacks for the library to load it; `None` if complete.

    **Cheap** check (without loading torch): `config.json` manifest, a real
    weights file (`model.safetensors`, the one `save()` writes, or `pytorch_model.bin`) and
    —if the snapshot is a HuggingFace hub cache (`snapshots/<sha>/`, real cache
    layout) — that the resolved revision is the pinned one. An interrupted download leaves the
    directory with entries and no weights: looking only for “non-empty” passed it as good (TD-29).
    """
    if not path.is_dir():
        return "does not exist"
    if not (path / "config.json").is_file():
        return "missing config.json manifest"
    if not any((path / weight).is_file() for weight in _WEIGHT_FILES):
        return f"missing weights ({' or '.join(_WEIGHT_FILES)})"
    resolved = path.resolve()
    if resolved.parent.name == _HUB_SNAPSHOTS_DIR and resolved.name != revision:
        return f"the snapshot revision is {resolved.name}, not the configured {revision}"
    return None


def _is_complete(config: Config) -> bool:
    """Check whether the stable snapshot exists and the library loads it (`snapshot_defect` empty).

    Same predicate as the read path (`embedder.require_local_model`): the early
    return of the write path must NOT settle for “non-empty directory” (a
    download cut would return a broken path to `SentenceTransformer`, TD-29).
    """
    return snapshot_defect(config.embedding_model_path, config.embedding.revision) is None


def _prepare_download(
    repo_id: str, revision: str, download_cache: Path
) -> tuple[list[str], int | None]:
    """Blob-free network plan: tree patterns + pending bytes from the `dry_run`."""
    allow = _download_allow_patterns(repo_id, revision)
    total = _pending_download_bytes(_hub_dry_run(repo_id, revision, str(download_cache), allow))
    return allow, total


def _fetch_and_save(
    config: Config,
    repo_id: str,
    revision: str,
    download_cache: Path,
    allow: list[str],
    total: int | None,
    staging: Path,
    loader: ModelLoader | None,
    *,
    trust_remote_code: bool,
) -> None:
    """Download what is pending and saves the loaded model into `staging`.

    `trust_remote_code` arrives ONLY as explicit per-run consent
    (the wizard's “Yes”, ADR-020 §4.4); NEVER from `config.embedding.trust_remote_code`:
    the TOML attestation does not authorize a download, only loading an already
    materialized snapshot. Downloading implies executing the repo's `.py`: without
    the explicit “Yes”
    of this run, the download fails and the user must re-enter through the wizard.
    """
    if total != 0:  # everything cached ⇒ no bar to show
        _hub_snapshot(repo_id, revision, str(download_cache), allow, _progress_class(total))
    model = (loader or _default_loader)(
        repo_id,
        device=config.embedding.device,
        revision=revision,
        cache_folder=str(download_cache),
        trust_remote_code=trust_remote_code,
    )
    model.save(str(staging))


def ensure_local_model(
    config: Config,
    *,
    loader: ModelLoader | None = None,
    trust_remote_code: bool = False,
) -> Path:
    """Materializes (if missing) and returns the stable path `<models>/<slug>@<sha>/`.

    Idempotent **only** with a COMPLETE snapshot (`snapshot_defect` empty, the
    same predicate as the read path). A defective directory from a download
    cut is discarded and re-materialized: a non-empty destination would make
    the atomic `os.replace` fail. It queries the pinned repo tree to
    exclude heavy formats, measures pending bytes with `dry_run=True` and
    downloads with `tqdm_class` on stderr (no `%` if the total is unknown).
    Then it saves with `save()` into a per-attempt temporary staging and renames it to the
    stable path; once published, the download cache is discarded (best effort). The
    staging is always deleted.
    Cancellation and rollback belong to the Rust wizard; this module installs no signals.

    `trust_remote_code` is the explicit per-run consent (wizard, after the
    visible “Yes”) and only governs the DOWNLOAD; MCP automatic startup
    does not pass it, so `[embedding] trust_remote_code = true` in the TOML never
    authorizes downloading and executing a repo's `.py` (ADR-020 §4.4).
    """
    stable = config.embedding_model_path
    if _is_complete(config):
        return stable
    if os.environ.get("HF_HUB_OFFLINE") or os.environ.get("TRANSFORMERS_OFFLINE"):
        # Offline gate: never delete the stable nor silently re-download;
        # the typed failure preserves the snapshot for diagnosis/retry.
        from huggingface_hub.errors import LocalEntryNotFoundError

        defect = snapshot_defect(stable, config.embedding.revision)
        raise LocalEntryNotFoundError(
            f"incomplete local snapshot in offline mode ({stable}): {defect}; "
            "download it again with `uvx tepochcalli config embedder`"
        )
    if stable.is_symlink():
        stable.unlink()
    elif stable.exists():
        # Defective (interrupted download): the atomic rename would fail on a
        # non-empty destination, so it is discarded before publishing the new one.
        shutil.rmtree(stable, ignore_errors=True)
    config.models_dir.mkdir(parents=True, exist_ok=True)
    repo_id = config.embedding.model
    revision = config.embedding.revision
    download_cache = config.models_dir / ".cache" / f"{model_slug(repo_id)}@{revision}"
    download_cache.mkdir(parents=True, exist_ok=True)
    staging = Path(tempfile.mkdtemp(prefix=".model-staging-", dir=config.models_dir))
    try:
        allow, total = _prepare_download(repo_id, revision, download_cache)
        logger.info("%s", _download_status(repo_id, revision, total))
        _fetch_and_save(
            config,
            repo_id,
            revision,
            download_cache,
            allow,
            total,
            staging,
            loader,
            trust_remote_code=trust_remote_code,
        )
        try:
            os.replace(staging, stable)
        except OSError:
            # Race with another materialization: if the winner left the path
            # complete, that is the good one; otherwise, the failure is real.
            if _is_complete(config):
                return stable
            raise
        # Published: the hub cache is not reused (a complete snapshot never downloads again)
        # and weighs more than the model. A failed save() never reaches here and
        # preserves the cache for the retry; deletion never fails the installation.
        shutil.rmtree(download_cache, ignore_errors=True)
        return stable
    finally:
        # `.cache/` is stable, but HF deletes its `.incomplete` blobs in ITS
        # own `finally`: there is no resumption between processes. Here only the
        # staging is discarded; if the rename succeeded, it no longer exists.
        if staging.exists():
            shutil.rmtree(staging, ignore_errors=True)


def _default_loader(
    model: str,
    *,
    device: str,
    revision: str,
    cache_folder: str,
    trust_remote_code: bool = False,
) -> _LoadableModel:
    """Real load with `sentence-transformers` (lazy import: torch is heavy)."""
    from sentence_transformers import SentenceTransformer

    return SentenceTransformer(
        model,
        device=device,
        revision=revision,
        cache_folder=cache_folder,
        trust_remote_code=trust_remote_code,
    )
