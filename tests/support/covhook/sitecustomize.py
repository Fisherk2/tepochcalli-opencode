"""Starts coverage in ANY process if COVERAGE_PROCESS_START is defined.

The flow runs `refresh_blocking()` and the `python -m tepochcalli_flow.verify` CLI
in subprocesses (`subprocess.run([sys.executable, ...])`). pytest-cov only measures the
parent, so without this hook verify.py shows 0 % and app.py 74 % — false
figures, not debt. Pattern documented by coverage for subprocesses.
"""

from __future__ import annotations

import os

if os.environ.get("COVERAGE_PROCESS_START"):
    import coverage

    coverage.process_startup()
