"""Reads the canonical payload version from `[project].version` of `pyproject.toml`."""

from __future__ import annotations

import tomllib
from pathlib import Path
from typing import cast

_PYPROJECT = Path(__file__).resolve().parents[2] / "pyproject.toml"


def payload_version() -> str:
    """Return the version declared in the payload pyproject (single source)."""
    try:
        with _PYPROJECT.open("rb") as fh:
            version = tomllib.load(fh)["project"]["version"]
    except (OSError, tomllib.TOMLDecodeError, KeyError, TypeError) as exc:
        raise RuntimeError(f"Could not read [project].version from {_PYPROJECT}: {exc}") from exc
    return cast(str, version)
