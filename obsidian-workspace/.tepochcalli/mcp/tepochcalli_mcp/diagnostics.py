"""Server configuration diagnosis: problems visible on the first call.

Until today a mistyped key in `opencode.json` → `environment` was silently ignored
and a nonexistent `INDEXER_DIR` only blew up when indexing; `rag_status`
published `config.valid: true`. This module makes the error visible WITHOUT indexing:
`config_problems` reviews the config environment (contract root, `MODEL_DIR`,
each root of `Config.indexer_roots`, `TEPOCHCALLI_TOP_K`) and `unknown_env` hunts names that
LOOK like ours and are not (`INDEXER_DRI`, `TEPOCHALLI_ROOT`…).

Messages are short (≤80 chars) and plain: the `config` block of
`rag_status` has a budget of <250 tokens (spec-mcp-server §Budget,
ADR-030).
The cap of 3 elements —the last one is `… and N more`— prevents a very broken config
from inflating the payload; the counter comes from its own `len`, with no new keys.

Reuses `paths.validate_input_path` (same B′ boundary as `index_refresh`):
here ALL bad roots are collected, not just the first — the edge of
`index_refresh` is fail-fast by design (D65), this is diagnosis.
"""

from __future__ import annotations

import os
from collections.abc import Mapping
from dataclasses import dataclass
from pathlib import Path
from typing import Final

from tepochcalli_flow.config import (
    MODEL_DIR_ENV,
    TOP_K_ENV,
    Config,
    ModelDirError,
    is_under_runtime,
    resolve_models_dir,
)

from tepochcalli_mcp import budget, paths

PROBLEM_LIMIT: Final = 3
"""Maximum elements per list (the last one is the counter `… and N more`)."""


@dataclass(frozen=True, slots=True)
class Problem:
    """Environment problem with its severity declared at the ORIGIN, not in the text.

    `blocking=True` invalidates `config.valid`; `blocking=False` is a WARNING that
    is published anyway in `problems` but does not invalidate (spec §2026-12-07 amendment:
    `MODEL_DIR` accepted inside the vault but outside of `.tepochcalli/`). Whoever
    builds the `Problem` decides the severity: rewriting `message` does not
    change it nor alter `config.valid`.
    """

    message: str
    blocking: bool = True


_CONTRACT_ROOT_ENV: Final = "TEPOCHCALLI_ROOT"
"""Name of the vault root in the MCP contract (`opencode.json` → `environment`)."""

KNOWN_ENV: Final = frozenset(
    {
        _CONTRACT_ROOT_ENV,
        "TEPOCHCALLI_VAULT_ROOT",  # flow name (translated by `_vault_root`)
        "INDEXER_DIR",
        TOP_K_ENV,
        MODEL_DIR_ENV,  # canonical model destination (ADR-023 §4.3)
        "TEPOCHCALLI_EMBED_API_KEY",  # default of `EmbeddingConfig.env_name_api_key`
    }
)
"""Variables the system DOES read; `unknown_env` does not report them."""


def config_problems(config: Config, vault_root: Path) -> tuple[Problem, ...]:
    """Return the configuration problems visible in `rag_status.config.problems`.

    Order: contract root, `MODEL_DIR`, each root of `INDEXER_DIR`, `top_k`
    default. `TEPOCHCALLI_ROOT` is only judged if present (without it the
    vault is the harness cwd); a root that is a FILE is valid (D46).
    Cap 3. Each entry carries its `blocking` from the origin.
    """
    problems: list[Problem] = []
    contract_root = os.environ.get(_CONTRACT_ROOT_ENV)
    if contract_root is not None and not Path(contract_root).is_dir():
        problems.append(
            Problem(f"TEPOCHCALLI_ROOT: {contract_root!r} does not exist or is not a directory")
        )
    problems.extend(model_dir_problems(vault_root))
    for root in config.indexer_roots:
        try:
            paths.validate_input_path(root, vault_root)
        except paths.VaultPathError as exc:
            problems.append(Problem(_root_problem(root, exc)))
    top_k = os.environ.get(TOP_K_ENV)
    if top_k is not None:
        try:
            value: int | None = int(top_k.strip())
        except ValueError:
            value = None
        if value is None or not (budget.TOP_K_MIN <= value <= budget.TOP_K_MAX):
            problems.append(
                Problem(
                    f"TEPOCHCALLI_TOP_K: {top_k!r} outside "
                    f"[{budget.TOP_K_MIN},{budget.TOP_K_MAX}] (5 is used)"
                )
            )
    return _cap_problems(problems)


def model_dir_problems(vault_root: Path) -> tuple[Problem, ...]:
    """`MODEL_DIR` problems visible in `rag_status.config.problems` (S1.3).

    Without the variable ⇒ `()` (the canonical default is always fine). `..`/invalid path/
    escaping symlink ⇒ `Problem(blocking=True)` with
    `VALIDATION_ERROR` semantics (the edge rejects it before the first write); inside
    the vault but outside `.tepochcalli/` ⇒ `Problem(blocking=False)`: it is
    published as a warning and the operation continues without invalidating `config.valid`.
    """
    raw = os.environ.get(MODEL_DIR_ENV)
    if raw is None or not raw.strip():
        return ()
    try:
        resolved = resolve_models_dir(vault_root)
    except ModelDirError:
        return (Problem(f"MODEL_DIR: outside the vault: {raw.strip()!r} (VALIDATION_ERROR)"),)
    if not is_under_runtime(resolved, vault_root):
        return (
            Problem(
                f"MODEL_DIR: {raw.strip()!r} is outside .tepochcalli/ (used anyway)", blocking=False
            ),
        )
    return ()


def display_model_dir(models_dir: Path, vault_root: Path) -> str:
    """Short vault-relative form of `models_dir` for `rag_status.config` (S1).

    Owner decision: publish short relative, not absolute. If the path
    hangs from the vault runtime (`is_under_runtime`) it is published relative to the
    vault root — canonical default ⇒ `.tepochcalli/models` —; otherwise,
    absolute. Escape outside the vault never arrives here with a real `Config`
    (`load_config` raises `ModelDirError` before); a hand-built `Config`
    outside the vault is published absolute, just as it came in.
    """
    if is_under_runtime(models_dir, vault_root):
        return models_dir.relative_to(vault_root.resolve()).as_posix()
    return models_dir.as_posix()


def unknown_env(environ: Mapping[str, str]) -> tuple[str, ...]:
    """Names that LOOK like our variables and are not in `KNOWN_ENV`.

    Pure: receives the mapping (does not read `os.environ`) so the test pins the
    environment. Criterion: starts with `TEPOCH` —covers `TEPOCHCALLI_` and the typo
    `TEPOCHALLI_`, which is exactly the one that slips in— or contains `INDEXER`
    (case-insensitive). Alphabetical order and cap 3.
    """
    suspects = sorted(
        name
        for name in environ
        if name not in KNOWN_ENV and (name.startswith("TEPOCH") or "INDEXER" in name.upper())
    )
    return _capped(suspects)


def _root_problem(root: str, exc: paths.VaultPathError) -> str:
    """Short message of a rejected root, with the suggestion if there is one (D64)."""
    details = exc.details or {}
    if details.get("exists") is False:
        suggestions = details.get("suggestions")
        first = suggestions[0] if isinstance(suggestions, list) and suggestions else None
        hint = f" (did you mean {first!r}?)" if first is not None else ""
        return f"INDEXER_DIR: {root!r} does not exist{hint}"
    return f"INDEXER_DIR: outside the vault: {root!r}"


def _cap_problems(problems: list[Problem]) -> tuple[Problem, ...]:
    """Trims to `PROBLEM_LIMIT`; with more, the last element counts the rest.

    The counter is `blocking=True`: it only appears with ≥3 problems and the only
    possible warning (`MODEL_DIR` outside `.tepochcalli/`) always goes in the first two
    positions by the order of `config_problems`, so the tail only
    contains blockers. `shortcut: counter always blocking, revisit if
    a second warning type appears in the tail.
    """
    if len(problems) <= PROBLEM_LIMIT:
        return tuple(problems)
    more = len(problems) - (PROBLEM_LIMIT - 1)
    return (*problems[: PROBLEM_LIMIT - 1], Problem(f"… and {more} more"))


def _capped(messages: list[str]) -> tuple[str, ...]:
    """Trims to `PROBLEM_LIMIT`; with more, the last element counts the rest."""
    if len(messages) <= PROBLEM_LIMIT:
        return tuple(messages)
    return (*messages[: PROBLEM_LIMIT - 1], f"… and {len(messages) - (PROBLEM_LIMIT - 1)} more")
