"""Bootstrap of the Tepochcalli suite.

Tests import the shared helper as a top-level module
(`from model_cache import ...`). With pytest's `prepend` import mode only
the directory of the test file itself is added to sys.path, so when
splitting the suite into unit/ and integration/ the helper would stop resolving.
This conftest loads before collecting any subdirectory and puts
`tests/` on the path exactly once.
"""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = str(Path(__file__).resolve().parent)
if _TESTS_DIR not in sys.path:
    sys.path.insert(0, _TESTS_DIR)
