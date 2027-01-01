"""Regression guard: raw model-cache env writes must not leak between tests.

`Config.apply_model_cache_env()` writes `HF_HOME`/`SENTENCE_TRANSFORMERS_HOME`
directly to `os.environ`, so `monkeypatch` cannot undo it. In a full xdist run
that leaked a `tmp_path` models dir into later files on the same worker, making
`model_cache.resolve_model_cache()` trust a phantom cache and triggering a cold
Hugging Face download (401).
"""

from __future__ import annotations

import os
import sys
import types
from pathlib import Path

from worker_isolation import llm_modules_since_collection

BASELINE_HF_HOME = os.environ.get("HF_HOME")
BASELINE_ST_HOME = os.environ.get("SENTENCE_TRANSFORMERS_HOME")
_RAW_ENV_WRITE_SIMULATED = False


def test_raw_model_cache_env_write_simulates_production(tmp_path: Path) -> None:
    """Production writes the model-cache env vars without going through `monkeypatch`."""
    global _RAW_ENV_WRITE_SIMULATED
    models = tmp_path / ".tepochcalli" / "models"
    os.environ["HF_HOME"] = str(models)
    os.environ["SENTENCE_TRANSFORMERS_HOME"] = str(models)
    sys.modules["openai"] = types.ModuleType("openai")
    sys.modules["openai.types"] = types.ModuleType("openai.types")
    assert Path(os.environ["HF_HOME"]) == models
    _RAW_ENV_WRITE_SIMULATED = True


def test_next_test_in_the_worker_sees_the_original_model_cache_env() -> None:
    """The suite fixture restores env and `sys.modules` before the next test starts."""
    assert _RAW_ENV_WRITE_SIMULATED, (
        "require --dist loadfile (test definition order): the writer test must run "
        "first or this guard passes vacuously"
    )
    assert os.environ.get("HF_HOME") == BASELINE_HF_HOME
    assert os.environ.get("SENTENCE_TRANSFORMERS_HOME") == BASELINE_ST_HOME
    assert llm_modules_since_collection() == []
