"""Resolution of the stable model cache OUTSIDE the repo (T6/T8/T9/T10 pattern).

Sources of truth:

* specs/spec-embeddings.md + ADR-006 — the embedder binary
(`paraphrase-multilingual-MiniLM-L12-v2`, ~470 MB) lives in a stable
cache, never in `obsidian-workspace/.tepochcalli/models/` (payload, D14).
* tasks/todo.md → T11 — “HF cache by pinned revision” in CI. Corollary
proven by simulation IN THIS T11: a hardcoded path in a single developer's
`/tmp` cannot be a REQUIREMENT of the suite — a GitHub Actions runner
has no `/tmp/opencode/tepochcalli-t1-spike/` and the suite
must be able to run green there (first cold run included).

Resolution chain (in this order):

1. External `HF_HOME` if set — CI sets `~/.cache/huggingface` and persists it
with `actions/cache` (key derived from `uv.lock`); an external machine
wins over the development host's spike.
2. The T1 spike cache ONLY if it already exists (`is_dir`): avoids re-downloading
on the host where it was developed; never created from scratch (before, an unconditional
`mkdir` + symlink reproduced the spike on every clean machine).
3. `~/.cache/huggingface` (the native `HF_HOME` of huggingface_hub):
neutral machine fallback for a run with no env and no spike.

`offline_env()` forces `HF_HUB_OFFLINE=1` ONLY when the model snapshot
already lives in the resolved cache: cold (first CI run) ONE download is allowed
—exactly the one `actions/cache` persists— and from then on the suite
runs with no network, preserving the hermetic seal of M3(b)
(test_pipeline_integration). An external `HF_HUB_OFFLINE` is respected as-is.
"""

from __future__ import annotations

import os
from pathlib import Path
from typing import Final

from tepochcalli_flow.config import CONFIG_RELPATH, model_slug

SAMPLE_MODEL: Final = "paraphrase-multilingual-MiniLM-L12-v2"
SAMPLE_REVISION: Final = "e8f8c211226b894fcb81acc59f3b34ba3efd5f42"
"""Sample model of the fixtures — stated explicitly, NOT a product default."""

SPIKE_MODEL_CACHE = Path("/tmp/opencode/tepochcalli-t1-spike/models")
"""Stable cache of the T1 spike (MiniLM ~470 MB); exists only on the development host."""

DEFAULT_HF_CACHE = Path.home() / ".cache" / "huggingface"
"""Native huggingface_hub cache — neutral machine fallback (default HF_HOME)."""


def resolve_model_cache() -> Path:
    """Chain: external `HF_HOME` → T1 spike if it exists → native HF cache."""
    external = os.environ.get("HF_HOME")
    if external:
        return Path(external)
    if SPIKE_MODEL_CACHE.is_dir():
        return SPIKE_MODEL_CACHE
    return DEFAULT_HF_CACHE


def link_model_cache(vault: Path, cache: Path) -> Path:
    """Symlink `<vault>/.tepochcalli/models` → `cache` and materializes the stable path.

    T6: the write/read path resolves `<models>/<slug>@<sha>/`. In the suite, if
    the default's HF snapshot already lives in `cache` (warm run), that
    directory is created as a **symlink to the snapshot** —so nothing is downloaded nor
    the model duplicated—; cold it is left absent and the write path materializes it
    (the only allowed download, the one CI persists). The repo is never touched.
    """
    _configure_sample_model(vault)
    cache.mkdir(parents=True, exist_ok=True)
    models_link = vault / ".tepochcalli" / "models"
    models_link.parent.mkdir(parents=True, exist_ok=True)
    models_link.symlink_to(cache, target_is_directory=True)
    _link_stable_snapshot(models_link, cache)
    return models_link


def _configure_sample_model(vault: Path) -> None:
    """Declare the sample model in the toml: the fixture chooses it, with no default."""
    config_path = vault / CONFIG_RELPATH
    if config_path.exists():
        return  # scenarios with their own config are not overwritten
    config_path.parent.mkdir(parents=True, exist_ok=True)
    config_path.write_text(
        f'[embedding]\nprovider = "local"\nmodel = "{SAMPLE_MODEL}"\n'
        f'revision = "{SAMPLE_REVISION}"\n',
        encoding="utf-8",
    )


def _link_stable_snapshot(models_link: Path, cache: Path) -> None:
    """Create `<models>/<slug>@<sha>` → HF snapshot if the snapshot is cached."""
    snapshot = _find_snapshot(cache)
    if snapshot is None:
        return
    stable = models_link / f"{model_slug(SAMPLE_MODEL)}@{SAMPLE_REVISION}"
    if stable.exists() or stable.is_symlink():
        return
    stable.symlink_to(snapshot, target_is_directory=True)


def _find_snapshot(cache: Path) -> Path | None:
    """Locates the HF snapshot of the default model/revision in the resolved cache."""
    model = SAMPLE_MODEL.replace("/", "--")
    slugs = (f"models--{model}", f"models--sentence-transformers--{model}")
    for root in (cache, cache / "hub"):
        for slug in slugs:
            snapshot = root / slug / "snapshots" / SAMPLE_REVISION
            if snapshot.is_dir():
                return snapshot
    return None


def offline_env(cache: Path) -> dict[str, str]:
    """`{"HF_HUB_OFFLINE": "1"}` if the model is already in `cache`; `{}` when cold.

    Cold, ONE download to the resolved cache is allowed (the one CI persists with
    `actions/cache`); with the model cached, the suite runs with no network. An
    external `HF_HUB_OFFLINE` is respected without interpretation.
    """
    external = os.environ.get("HF_HUB_OFFLINE")
    if external is not None:
        return {"HF_HUB_OFFLINE": external}
    if _snapshot_cached(cache):
        return {"HF_HUB_OFFLINE": "1"}
    return {}


def _snapshot_cached(cache: Path) -> bool:
    """Indicate whether the MiniLM snapshot already lives in `cache` (ST or HF hub layout).

    T11 (probe finding): sentence-transformers 6.x prefixes the repo with
    `sentence-transformers/` when the id has no org — the real dir is
    `models--sentence-transformers--<model>`, not `models--<model>`. Both
    slugs are checked (if the config names `org/model` there is no double
    prefix) and both roots: `cache/` (ST uses `SENTENCE_TRANSFORMERS_HOME`
    as hub-v1 cache root: refs/blobs/snapshots there) and `cache/hub/`
    (`HF_HUB_CACHE` by default under `HF_HOME`; Docling lives there).
    """
    model = SAMPLE_MODEL.replace("/", "--")
    slugs = (f"models--{model}", f"models--sentence-transformers--{model}")
    return any((root / slug).is_dir() for root in (cache, cache / "hub") for slug in slugs)
