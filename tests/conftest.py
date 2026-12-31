"""Bootstrap of the Tepochcalli suite.

Tests import the shared helper as a top-level module
(`from model_cache import ...`). With pytest's `prepend` import mode only
the directory of the test file itself is added to sys.path, so when
splitting the suite into unit/ and integration/ the helper would stop resolving.
This conftest loads before collecting any subdirectory and puts
`tests/` on the path exactly once.
"""

from __future__ import annotations

import os
import sys
from collections.abc import Iterator
from pathlib import Path

import pytest
import worker_isolation
from worker_isolation import llm_modules, snapshot_collection_baseline

# TD-97: litellm's import spawns a background model-cost refresh thread that can
# hold _ModuleLock('litellm.rust_bridge.host.model_cost') while importing `litellm`,
# deadlocking the importing thread under parallel xdist load. Local-only keeps the
# import single-threaded (litellm_core_utils/get_model_cost_map.py:_remote).
os.environ["LITELLM_LOCAL_MODEL_COST_MAP"] = "true"

_TESTS_DIR = str(Path(__file__).resolve().parent)
if _TESTS_DIR not in sys.path:
    sys.path.insert(0, _TESTS_DIR)

_MODEL_CACHE_ENV = (
    "HF_HOME",
    "HF_HUB_OFFLINE",
    "SENTENCE_TRANSFORMERS_HOME",
    "TRANSFORMERS_OFFLINE",
)


def pytest_collection_finish(session: pytest.Session) -> None:
    """Snapshot the LLM modules pre-warmed during collection (TD-97)."""
    snapshot_collection_baseline()


@pytest.fixture(scope="session", autouse=True)
def _coverage_in_convert_worker() -> Iterator[None]:
    """Let the coverage hook reach `convert_worker`'s allowlisted child.

    `convert_worker._worker_env()` strips every env var not in `env_allowlist()`,
    so `COVERAGE_PROCESS_START` never reached the conversion child and its code
    stayed unmeasured in `just coverage`. Only active when coverage is running.
    """
    if not os.environ.get("COVERAGE_PROCESS_START"):
        yield
        return
    from tepochcalli_mcp import convert_worker

    original = convert_worker.env_allowlist

    def _with_coverage() -> frozenset[str]:
        return original() | {"COVERAGE_PROCESS_START"}

    convert_worker.env_allowlist = _with_coverage
    try:
        yield
    finally:
        convert_worker.env_allowlist = original


@pytest.fixture(autouse=True)
def _isolate_worker_state() -> Iterator[None]:
    """Restore model-cache env and LLM modules written by production code in-process.

    `Config.apply_model_cache_env()` sets `HF_HOME`/`SENTENCE_TRANSFORMERS_HOME`
    to `<vault>/.tepochcalli/models` in-process, which `monkeypatch` cannot undo:
    a `tmp_path` vault would otherwise poison `model_cache.resolve_model_cache()`
    for later tests in the same xdist worker (phantom cache ⇒ cold HF download ⇒ 401).
    LLM client imports inside a test are likewise restored so the zero-LLM seal
    stays order-independent.
    """
    if not worker_isolation._LLM_COLLECTION_BASELINE:
        raise AssertionError(
            "LLM collection baseline was not snapshotted: pytest_collection_finish did not run"
        )
    saved_env = {key: os.environ.get(key) for key in _MODEL_CACHE_ENV}
    saved_modules = llm_modules()
    try:
        yield
    finally:
        for key, value in saved_env.items():
            if value is None:
                os.environ.pop(key, None)
            else:
                os.environ[key] = value
        for name in list(llm_modules()):
            del sys.modules[name]
        sys.modules.update(saved_modules)
