"""Architecture test: the flow and server domain never depend on infrastructure.

CP-B, T9 (Phase 1) + T2 extension to the `tepochcalli_mcp` package.

Executablely states ADR-005's hexagonal rule (“dependency points
inward”): `tepochcalli_flow.citation`, `tepochcalli_flow.config` and
`tepochcalli_flow.ports` are pure domain code and their transitive import closure
**never** can reach the indexing engine's infrastructure (`cocoindex`) nor the vector
indexer (`lancedb`). `tepochcalli_flow/__init__.py` itself is also under
the rule —importing the package runs it—; the rest of the package (`models`,
`app`, `source`, `parsers`, `verify` and `adapters/`) IS infrastructure and may
import the engine — this test does not touch it. T9 adds `ports` to the protected set (the read
port Phase 2 consumes) and, in the opposite direction, asserts that the
`adapters/lancedb_reader` adapter DOES reach `lancedb`: the boundary runs
exactly between `ports.py` and `adapters/`, not one module further.

**T2 extension to the `tepochcalli_mcp` package** (decision recorded here, as
Phase 1 recorded its own): T2's AC “the server does not import `cocoindex` nor
`lancedb`” is unreachable literally — something must build the
reader. The boundary is drawn as in Phase 1:

* **Protected (banned roots + allowlist):** `tepochcalli_mcp` (`__init__`),
`errors`, `budget`, `paths` (pure domain: neither `mcp` SDK nor engines) and
`tools`/`tools.search` (handlers: no `cocoindex`/`lancedb`/`markitdown`/
`litellm` — the `mcp.types` SDK IS allowed in `tools/__init__.py`,
which is where the result is packed into `CallToolResult`).
* **Exempt (composition root):** `tepochcalli_mcp.server`, analogous to Phase 1
where `app`/`adapters/` are infrastructure: it is the ONLY server module
that may import the SDK, the flow with engine and `lancedb` — the positive test
below asserts `server` DOES reach `lancedb`, exactly like the flow's
`adapters`.

Guarantees offered, and how:

* **Negative (banned roots).** A BFS walk over the imports resolved with
`ast` (without executing nor importing the analysed modules) follows only “in-project” edges
(`tepochcalli_flow.*` and `tepochcalli_mcp.*`, including relative
`from .x import ...`) and fails naming the alias's exact chain, e.g.
`tepochcalli_flow.citation -> tepochcalli_flow.models -> cocoindex`.
A direct grep over a single file would NOT detect that chain: the violation
is transitive by design. `BANNED_INFRA_ROOTS` is an extensible module constant
(T9 could add `litellm` without restructuring anything).
* **Positive (domain allowlist).** The same transitive closure of the
domain modules must import ONLY stdlib
(`sys.stdlib_module_names`) + in-project modules (`tepochcalli_flow.*` /
`tepochcalli_mcp.*`).
Allowlist decision documented here: stdlib + in-project and nothing else — so
a future contributor cannot sneak numpy (nor any third party) into the domain
not even via an in-project helper.
* **Sanity of the walker itself.** Checks the walk does resolve real
in-project edges (citation -> config; tools.search -> budget), so that a
path-resolution failure does not turn the other tests vacuously green.
* **Stated limit, not adversarial.** The walker only sees `ast.Import` and
`ast.ImportFrom`: dynamic imports (`importlib.import_module("cocoindex")`,
`__import__(...)`) stay OUTSIDE the walk — this test would not detect them.

Sources of truth: ADR-005 (hexagonal), ADR-002 (no daemons/network), the
docstrings of `citation.py` and `config.py` (“domain code: does NOT import
cocoindex nor lancedb”) and tasks/todo.md → CP-B gate (T2 closes the extension to the
server).
"""

from __future__ import annotations

import ast
import json
import os
import subprocess
import sys
from collections import deque
from pathlib import Path
from typing import Final

import pytest
import tepochcalli_flow
import tepochcalli_mcp

PACKAGE: Final = "tepochcalli_flow"
"""In-project package root whose transitive closure is analysed."""

MCP_PACKAGE: Final = "tepochcalli_mcp"
"""Second in-project package: the MCP server (T2 extension)."""

_PACKAGE_DIRS: Final[dict[str, Path]] = {
    PACKAGE: Path(tepochcalli_flow.__file__).resolve().parent,
    MCP_PACKAGE: Path(tepochcalli_mcp.__file__).resolve().parent,
}
"""Directories of both installed packages (resolved, not hardcoded)."""

BANNED_INFRA_ROOTS: Final[frozenset[str]] = frozenset(
    {"cocoindex", "lancedb", "markitdown", "litellm"}
)
"""Import roots forbidden to the domain (ADR-005; T2 adds markitdown/litellm)."""

STDLIB_ROOTS: Final[frozenset[str]] = frozenset(sys.stdlib_module_names)
"""Roots allowed for being CPython 3.12 stdlib (includes `tomllib`, `__future__`)."""

PERMITTED_DOMAIN_ROOTS: Final[frozenset[str]] = STDLIB_ROOTS | {PACKAGE}
"""Flow domain allowlist: stdlib + in-project, and nothing else (module docstring)."""

MCP_PERMITTED_DOMAIN_ROOTS: Final[frozenset[str]] = STDLIB_ROOTS | {PACKAGE, MCP_PACKAGE}
"""Pure server domain allowlist: stdlib + both in-project packages.

`errors`/`budget`/`paths` may import `tepochcalli_flow.ports`/`citation`
—the frozen port IS their contract— but neither the `mcp` SDK nor engines (docstring).
"""

DOMAIN_MODULES: Final[tuple[str, ...]] = (
    PACKAGE,
    f"{PACKAGE}.citation",
    f"{PACKAGE}.config",
    f"{PACKAGE}.ports",
    f"{PACKAGE}.layout",
)
"""Domain modules under the rule: the package `__init__` and the pure modules.

Importing `tepochcalli_flow.citation` RUNS `tepochcalli_flow/__init__.py` —the whole package
is part of the runtime transitive closure—, so `__init__` is analysed
just like any domain module. `ports.py` is added at T9: it is the read PORT
(ADR-005) and must stay engineless — if the engine entered through it, Phase 2 would lose the
guarantee that the `search` contract survives an engine change. The rest of the package
(`models`, `app`, `source`, `parsers`, `verify` and `adapters/`) IS infrastructure and may
import the engine — this test does not touch it.
"""

MCP_PURE_DOMAIN_MODULES: Final[tuple[str, ...]] = (
    MCP_PACKAGE,
    f"{MCP_PACKAGE}.errors",
    f"{MCP_PACKAGE}.budget",
    f"{MCP_PACKAGE}.paths",
    f"{MCP_PACKAGE}.refresh_state",
)
"""T2 server pure domain: banned roots + strict allowlist (docstring)."""

MCP_TOOL_MODULES: Final[tuple[str, ...]] = (
    f"{MCP_PACKAGE}.tools",
    f"{MCP_PACKAGE}.tools.search",
    f"{MCP_PACKAGE}.tools.index_refresh",
    f"{MCP_PACKAGE}.tools.rag_status",
    f"{MCP_PACKAGE}.tools.add_source",
    f"{MCP_PACKAGE}.tools.convert_document",
    f"{MCP_PACKAGE}.tools.convert_base64",
    f"{MCP_PACKAGE}.tools.list_formats",
    f"{MCP_PACKAGE}.tools._convert_tail",
)
"""T2-T5 handlers: banned roots (engines), but `mcp.types` allowed in `tools/__init__.py`.

No third-party allowlist here on purpose: packing into `CallToolResult`
is an SDK boundary and lives in `tools/__init__.py`; what must NOT enter is
the engine (`cocoindex`/`lancedb`) nor the converters (`markitdown`/`litellm`).
T4 adds `tools.rag_status` and REPAIRS T3's gap: `tools.index_refresh`
existed but was not in the parametrization (the sanity below is what
prevents a missing module from passing empty). T5 adds `tools.add_source`: its
converter (`convert.py`, with `markitdown`) is wired from the composition
root via seam — plan §5's `TOOLS → CONV` deviation, documented in
the handler itself.

**T6 amendment to this rule (documented as Phase 1 documented its own):**
`tepochcalli_mcp.embedder` IS plan §5's **provider factory** — its lazy
import of `litellm`/`sentence_transformers` is the ONLY allowed one
inside the package, and handlers only use its FACTS
(`mode`/`is_available`) and domain exceptions. The walker, starting from
the handlers, **records the edge towards `embedder` but does NOT cross its
boundary** (`MCP_BOUNDARY_MODULES`): without that, `tools.search → embedder →
litellm` would look like a handler violation that it is not. The boundary's CONTENT is
checked with its own test and adapted banned-set (no
`litellm`; engines likewise proscribed). `server` stays wholly exempt.
"""

MCP_COMPOSITION_ROOT: Final = f"{MCP_PACKAGE}.server"
"""Server composition root: EXEMPT from the rule (analogous to `app`/`adapters`)."""

MCP_PROVIDER_MODULE: Final = f"{MCP_PACKAGE}.embedder"
"""The provider factory (plan §5): the package's infrastructure boundary (T6).

Its content is checked WITH its adapted banned-set (below): `litellm` and
`sentence_transformers` are ITS job; engines stay proscribed.
"""

MCP_BOUNDARY_MODULES: Final[frozenset[str]] = frozenset({MCP_PROVIDER_MODULE, MCP_COMPOSITION_ROOT})
"""Boundaries the walker RECORDS but does NOT cross from domain/handlers (T6).

See the T6 amendment of the docstring: `embedder` lazy-imports `litellm` and a
walk crossing it would mark every handler a violator of the very dialect
it consumes. The sanity below asserts the edge DOES resolve
(it reaches `embedder`) and that it is NOT crossed (it does not reach `litellm`).
"""

BANNED_PROVIDER_ROOTS: Final[frozenset[str]] = frozenset({"cocoindex", "lancedb", "markitdown"})
"""Engines also forbidden in the factory — `litellm`/`sentence_transformers` not (their job)."""

PERMITTED_PROVIDER_ROOTS: Final[frozenset[str]] = STDLIB_ROOTS | {
    PACKAGE,
    MCP_PACKAGE,
    "huggingface_hub",
    "litellm",
    "sentence_transformers",
}
"""Factory allowlist: stdlib + in-project + the read/write providers.

C6 W1: `model_store` (shared with the factory for `snapshot_defect`) reaches
the pinned `huggingface_hub` client for the dry-run and the progress bar;
it is the same provider level as `sentence_transformers`, not an index
engine (the forbidden ones stay `cocoindex`/`lancedb`/`markitdown`).
"""


# --- AST engine (without importing the analysed modules) ---------------------------


def _module_source(dotted: str) -> Path | None:
    """Resolve an in-project dotted name (either package) to source.

    `tepochcalli_flow.citation` -> `<flow>/citation.py`; `tepochcalli_mcp.tools`
    -> `<mcp>/tools/__init__.py`; the package itself -> its `__init__.py`; any
    other root (third-party, stdlib) -> None: the walk never tries to recurse
    inside foreign packages.
    """
    package_dir = _PACKAGE_DIRS.get(dotted.split(".")[0])
    if package_dir is None:
        return None
    base = package_dir.joinpath(*dotted.split(".")[1:])
    module_py = base.with_suffix(".py")
    if module_py.is_file():
        return module_py
    package_init = base / "__init__.py"
    if package_init.is_file():
        return package_init
    return None


def _resolve_from(current_module: str, node: ast.ImportFrom) -> str:
    """Absolute base name of a `from X import Y` (resolves relative `level`).

    `from .config import Config` in `tepochcalli_flow.citation` ->
    `tepochcalli_flow.config`; `from dataclasses import ...` -> `dataclasses`.
    A level escaping the package is clipped to the root (illegal imports that
    Python would reject at runtime anyway).
    """
    if node.level == 0:
        return node.module or ""
    parts = current_module.split(".")
    keep = (len(parts) - 1) - (node.level - 1)  # the flow layout is flat
    base = parts[: max(keep, 0)]
    if node.module:
        base = [*base, *node.module.split(".")]
    return ".".join(base)


def _import_targets(tree: ast.Module, current_module: str) -> set[str]:
    """Dotted names `tree` imports, with relatives resolved to absolutes.

    `ast.walk` covers nested imports (try/TYPE_CHECKING/functions): conservative
    on purpose — a conditional import is also a dependency. For
    `from pkg import sub` both `pkg` and `pkg.sub` are emitted so the walker
    follows the in-project submodule if it exists.
    """
    targets: set[str] = set()
    for node in ast.walk(tree):
        if isinstance(node, ast.Import):
            targets.update(alias.name for alias in node.names)
        elif isinstance(node, ast.ImportFrom):
            base = _resolve_from(current_module, node)
            if base:
                targets.add(base)
            targets.update(f"{base}.{alias.name}" if base else alias.name for alias in node.names)
    return targets


def _walk_imports(start: str) -> list[tuple[list[str], str]]:
    """Transitive import closure of `start` following only in-project edges.

    BFS with `visited` (cycle-safe graph). Returns pairs
    `(module_chain, reached_import)` where the chain documents the complete path
    from the domain module to the module doing the import —
    the failure is diagnosed with ` -> `.join(chain + [import]), e.g.
    `tepochcalli_flow.citation -> tepochcalli_flow.models -> cocoindex`.
    """
    results: list[tuple[list[str], str]] = []
    queue: deque[list[str]] = deque([[start]])
    visited: set[str] = set()
    while queue:
        chain = queue.popleft()
        module = chain[-1]
        if module in visited:
            continue
        visited.add(module)
        source = _module_source(module)
        if source is None:
            continue
        tree = ast.parse(source.read_text(encoding="utf-8"), filename=str(source))
        for target in sorted(_import_targets(tree, module)):
            if target.split(".")[0] in _PACKAGE_DIRS:
                child = _module_source(target)
                # T6 boundary: the edge IS RECORDED but not crossed (docstring).
                if child is not None and target not in MCP_BOUNDARY_MODULES:
                    queue.append([*chain, target])
            results.append((chain, target))
    return results


def _describe(chain: list[str], target: str) -> str:
    """Readable dependency chain for the failure message."""
    return " -> ".join([*chain, target])


@pytest.mark.parametrize("module", DOMAIN_MODULES + MCP_PURE_DOMAIN_MODULES + MCP_TOOL_MODULES)
def test_domain_modules_never_reach_banned_infrastructure(module: str) -> None:
    """No import reachable from a domain module has a banned root.

    Transitive by construction: if `citation` imported an in-project helper
    that imports `cocoindex`, the BFS would reach it and report the whole chain.
    Extends at T2 to `tepochcalli_mcp`'s domain and handlers; the
    composition root (`server.py`) stays OUT by documented decision.
    """
    for chain, target in _walk_imports(module):
        root = target.split(".")[0]
        assert root not in BANNED_INFRA_ROOTS, (
            f"The domain module {module} reaches banned infrastructure: "
            f"{_describe(chain, target)} (banned roots: {', '.join(sorted(BANNED_INFRA_ROOTS))})"
        )


@pytest.mark.parametrize(
    ("module", "permitted"),
    [
        *((module, PERMITTED_DOMAIN_ROOTS) for module in DOMAIN_MODULES),
        *((module, MCP_PERMITTED_DOMAIN_ROOTS) for module in MCP_PURE_DOMAIN_MODULES),
    ],
)
def test_domain_transitive_imports_stay_stdlib_and_in_project(
    module: str, permitted: frozenset[str]
) -> None:
    """The domain's transitive closure only imports stdlib + in-project packages.

    Closed allowlist (decision documented in the module docstring): in addition
    to the explicit banned roots, no third party — e.g. numpy — may
    enter the domain not even through an in-project module. For the
    server's pure domain the allowlist adds `tepochcalli_flow.*` (the frozen port
    IS its contract) but still admits no `mcp` SDK.
    """
    for chain, target in _walk_imports(module):
        root = target.split(".")[0]
        assert root in permitted, (
            f"The domain module {module} imports a disallowed third party: "
            f"{_describe(chain, target)} (allowlist: {', '.join(sorted(permitted))})"
        )


CONVERT_BANNED_ROOTS: Final[frozenset[str]] = frozenset({"cocoindex", "lancedb"})
"""W-13 (a): engines proscribed ALSO for the converter seam.

`tepochcalli_mcp.convert` IS infrastructure (it imports `markitdown` IN PROCESS,
its job — hence it does not enter `BANNED_INFRA_ROOTS`), but the seam touches no
index engines: it is no pretext to reach `cocoindex`/`lancedb`.
"""


@pytest.mark.parametrize("module", [f"{MCP_PACKAGE}.convert"])
def test_converter_reaches_neither_engine(module: str) -> None:
    """W-13 (a): `convert.py` (in-process markitdown) does NOT reach index engines.

    Parametrization apart from the domain one because `markitdown` is ITS job:
    the invariant boundary is `cocoindex`/`lancedb` — the converter seam
    is no pretext to create an index.
    """
    for chain, target in _walk_imports(module):
        root = target.split(".")[0]
        assert root not in CONVERT_BANNED_ROOTS, (
            f"The converter seam {module} reaches an engine: {_describe(chain, target)}"
        )


def test_converter_reach_is_markitdown_only() -> None:
    """Sanity of the same test: `convert` DOES import `markitdown` (its job).

    Without this anchor, a broken `_module_source` would turn the parametrized test
    above vacuously green.
    """
    reached = {target for _chain, target in _walk_imports(f"{MCP_PACKAGE}.convert")}
    assert "markitdown" in reached, "the converter imports the library IN PROCESS"


@pytest.mark.parametrize("module", MCP_TOOL_MODULES)
def test_tool_handlers_allow_mcp_types_only_never_the_sdk_server(module: str) -> None:
    """W-13 (b): in the handlers `mcp.types` yes (packing); `mcp.server.*` NEVER.

    Handlers build dicts; ONLY the composition root talks to the SDK.
    The walker corrects imports both ways: `import mcp.types` (allowed
    in `tools/__init__.py`) must not cover an `mcp.server.*` snuck in later.
    """
    for chain, target in _walk_imports(module):
        if target == "mcp" or target.startswith("mcp."):
            allowed = target == "mcp.types" or target.startswith("mcp.types.")
            assert allowed, (
                f"The handler {module} reaches the SDK outside `mcp.types`: "
                f"{_describe(chain, target)} — the server SDK lives only in `server.py`"
            )


def test_walker_follows_in_project_import_edges_transitively() -> None:
    """The walker does resolve in-project edges: citation -> config is reachable.

    Anti-false-green guard: if `_module_source` stopped resolving paths, the
    two previous tests would pass without analysing anything; this sanity anchors them to the
    package layout's reality.
    """
    reached = {target for _chain, target in _walk_imports(f"{PACKAGE}.citation")}
    assert f"{PACKAGE}.config" in reached


def test_ports_reaches_config_but_never_the_engine() -> None:
    """`ports.py` does resolve its in-project edge (config) — walker sanity.

    Analogous to citation→config's: if `ports`' path resolution
    failed, the parametrized test over `ports` would pass empty. It also asserts
    the port imports no `adapters`: dependency points inward.
    """
    reached = {target for _chain, target in _walk_imports(f"{PACKAGE}.ports")}
    assert f"{PACKAGE}.config" in reached
    assert not any(target.startswith(f"{PACKAGE}.adapters") for target in reached)


def test_lancedb_adapter_is_allowed_to_reach_lancedb() -> None:
    """OPPOSITE direction: `adapters/lancedb_reader` DOES reach `lancedb` (infra).

    Proves the other side of T9's boundary: if the walker did not see the
    adapter's import —e.g. through a break in `_module_source`—, the negative
    tests over the domain would give security false negatives. The exact
    boundary is ports.py (no engine) ← adapters/ (with engine).
    """
    reached = {target for _chain, target in _walk_imports(f"{PACKAGE}.adapters.lancedb_reader")}
    assert "lancedb" in reached, (
        "the LanceDB adapter must import lancedb: it IS infrastructure (ADR-005)"
    )
    assert f"{PACKAGE}.ports" in reached, "the adapter implements the port: it imports it"


def test_walker_covers_the_second_package_transitively() -> None:
    """T2/T4 sanity: the walker resolves `tepochcalli_mcp` edges (anti-false-green).

    `tools.search` must reach `budget` and the `tepochcalli_flow.ports` port
    through real edges; without this anchor, the parametrized tests over the
    second package would pass empty if `_PACKAGE_DIRS` stopped resolving.
    T4 extends the sanity to later-added tools: each new `tools.*`
    must resolve its own in-project edges — if the module does not exist
    (or its path does not resolve), the walk comes out EMPTY and this test FAILS instead
    of letting the parametrization pass analysing nothing.
    """
    reached = {target for _chain, target in _walk_imports(f"{MCP_PACKAGE}.tools.search")}
    assert f"{MCP_PACKAGE}.budget" in reached
    assert f"{MCP_PACKAGE}.paths" in reached
    assert f"{PACKAGE}.ports" in reached

    reached_refresh = {
        target for _chain, target in _walk_imports(f"{MCP_PACKAGE}.tools.index_refresh")
    }
    assert f"{MCP_PACKAGE}.errors" in reached_refresh, "index_refresh (T3) uses the errors guard"

    reached_status = {target for _chain, target in _walk_imports(f"{MCP_PACKAGE}.tools.rag_status")}
    assert f"{MCP_PACKAGE}.embedder" in reached_status, (
        "rag_status (T4) consumes embedder's mode/dims/provider mapping"
    )
    assert f"{PACKAGE}.config" in reached_status

    reached_add = {target for _chain, target in _walk_imports(f"{MCP_PACKAGE}.tools.add_source")}
    assert f"{MCP_PACKAGE}.errors" in reached_add, "add_source (T5) uses the guard and its payloads"
    assert f"{MCP_PACKAGE}.paths" in reached_add, "add_source (T5) delegates validation to paths"
    assert f"{MCP_PACKAGE}.convert" not in reached_add, (
        "TOOLS→CONV deviation: handler does NOT import convert.py (markitdown); via seam"
    )
    assert "markitdown" not in {target.split(".")[0] for target in reached_add}, (
        "add_source is server domain: the converter is wired from the composition root"
    )

    reached_convert = {
        target for _chain, target in _walk_imports(f"{MCP_PACKAGE}.tools.convert_document")
    }
    assert f"{MCP_PACKAGE}.summary" in reached_convert, "T9: the summary lives in summary.py"
    assert f"{MCP_PACKAGE}.writer" in reached_convert, "T9: the writing is the shared one"
    assert "markitdown" not in {target.split(".")[0] for target in reached_convert}, (
        "convert_document (T9) goes via seam: tools/ NEVER imports markitdown"
    )

    reached_base64 = {
        target for _chain, target in _walk_imports(f"{MCP_PACKAGE}.tools.convert_base64")
    }
    assert f"{MCP_PACKAGE}.summary" in reached_base64, "T10: the summary lives in summary.py"
    assert f"{MCP_PACKAGE}.writer" in reached_base64, "T10: the writing is the shared one"
    assert f"{MCP_PACKAGE}.convert" not in reached_base64, (
        "convert_base64 (T10) goes via seam: tools/ NEVER imports convert.py"
    )
    assert "markitdown" not in {target.split(".")[0] for target in reached_base64}, (
        "convert_base64 (T10) goes via seam: tools/ NEVER imports markitdown"
    )

    reached_formats = {
        target for _chain, target in _walk_imports(f"{MCP_PACKAGE}.tools.list_formats")
    }
    assert f"{MCP_PACKAGE}.formats" in reached_formats, (
        "list_formats (T11) reads formats.py's catalog: pure data"
    )
    assert "markitdown" not in {target.split(".")[0] for target in reached_formats}, (
        "list_formats (T11) publishes DATA: it never imports the converter"
    )


def test_mcp_composition_root_is_allowed_to_reach_lancedb() -> None:
    """OPPOSITE direction T2/T6: `server.py` DOES reach `lancedb` and `cocoindex` (exempt root).

    Same role as `test_lancedb_adapter_is_allowed_to_reach_lancedb` in Phase 1:
    proves the other side of the server boundary — if the walker did not see the
    composition root's import, the negative tests over `errors`/`budget`/
    `paths`/`tools` would give false positives. The exact boundary is
    `tools/`+domain (no engine) ← `server.py` (with engine and SDK). T5 adds the
    other side of the seam: the composition root DOES reach `markitdown` (via
    `convert.py`, imported inside `_convert_seam`) — if it did not reach it,
    `add_source`'s wiring would be broken. T6 adds `cocoindex`: the embedder op
    (`SentenceTransformerEmbedder`/`LiteLLMEmbedder`) is built
    ONLY here and injected into `embedder.build_read_cut` (D59).

    W2/A-02: since the extraction, `lancedb`/`cocoindex` are reached VIA
    `backend` (the walker follows the `server → backend` edge): server no longer
    imports the engine bare — it ALWAYS does so through its adapter.
    """
    reached = {target for _chain, target in _walk_imports(MCP_COMPOSITION_ROOT)}
    assert f"{MCP_PACKAGE}.backend" in reached, (
        "the root imports its read adapter: it builds and injects it (W2)"
    )
    assert "lancedb" in reached, "the root's bulk and its backend import lancedb"
    assert "cocoindex" in reached, "the read cut builds the embedder op (T6/D59)"
    assert f"{MCP_PACKAGE}.tools.search" in reached, "registers the search handler: it imports it"
    assert f"{PACKAGE}.config" in reached, "loads the vault config: it imports it"
    assert f"{MCP_PACKAGE}.convert" in reached, "wires the add_source seam: it imports convert"
    assert "markitdown" in reached, "convert.py imports markitdown: the exempt root does reach it"


def test_backend_module_is_the_second_infra_adapter() -> None:
    """W2/A-02: `backend` is the server's SECOND infra adapter — lancedb AND cocoindex.

    Annotated status (review rule): `backend` reaches the engines
    LEGITIMATELY, like `adapters/lancedb_reader` in the flow — it implements the
    `ChunkReader` port by opening the table (`_open_table`) and builds the read
    op. HENCE it enters neither `MCP_PURE_DOMAIN_MODULES` nor
    `MCP_TOOL_MODULES` (the engine-banned parametrized ones): it is the server's
    infrastructure side next to the composition root. The sanity below
    guarantees that if it stops reaching them, its adapter contract is
    reconsidered — not a walker failure (that one is given by the `tools.search` tests).
    markitdown stays OUT: it is the READ side; the converter goes via seam.
    """
    reached = {target for _chain, target in _walk_imports(f"{MCP_PACKAGE}.backend")}
    assert "lancedb" in reached, "the adapter opens the table: IS infrastructure (like adapters/)"
    assert any(target.split(".")[0] == "cocoindex" for target in reached), (
        "the read cut builds the embedder op (T6/D59)"
    )
    assert f"{PACKAGE}.ports" in reached, "the backend implements the `ChunkReader` port"
    assert "markitdown" not in {target.split(".")[0] for target in reached}, (
        "backend is the READ side: it never opens the converter (markitdown)"
    )


def test_embedder_module_stays_inside_its_allowlist() -> None:
    """T6/D59: the `embedder` module touches neither engines nor providers; its job is strategy.

    Since T6 the ops (`SentenceTransformerEmbedder`/`LiteLLMEmbedder`) are
    built in the composition root and injected as factories: `embedder`
    keeps `mode`/`is_available`/`build_read_cut` and the `E_*` dialect.
    Engines stay proscribed here; `litellm`/`sentence_transformers`
    stay allowed in case a future version builds the op again, but
    today they are not imported (the test does not demand reaching them).
    """
    for chain, target in _walk_imports(MCP_PROVIDER_MODULE):
        root = target.split(".")[0]
        assert root not in BANNED_PROVIDER_ROOTS, (
            f"the factory {MCP_PROVIDER_MODULE} reaches an engine: {_describe(chain, target)}"
        )
        assert root in PERMITTED_PROVIDER_ROOTS, (
            f"the factory {MCP_PROVIDER_MODULE} imports something outside "
            f"its allowlist: {_describe(chain, target)}"
        )


def test_handlers_record_the_provider_boundary_without_crossing_it() -> None:
    """T6 sanity of the boundary: `tools.search` REACHES `embedder` and NOT `litellm`.

    If the edge stopped resolving, the `tools.*` banned test would pass without
    looking at the factory; if the walker crossed the boundary, every handler
    “would reach” `litellm` and the original T2 rule would become inapplicable to T6.
    """
    reached = {target for _chain, target in _walk_imports(f"{MCP_PACKAGE}.tools.search")}
    assert f"{MCP_PACKAGE}.embedder" in reached, "the edge to the factory IS recorded"
    assert "litellm" not in reached, "the boundary is NOT crossed from the handlers"


# --- beta.26 T08 (W5 structural): no module-level write-engine import ---------
#
# The BFS walker above is scope-blind by design (an import inside a
# function counts). T08 adds the complementary scope-aware rule for the
# WHOLE `tepochcalli_mcp/` package: the write engine may be reached only
# LAZILY (inside a function — the litellm/none in-process refresh in
# `server._refresh_once`, the read ops in `backend`), never at import
# time, or merely starting the long-lived parent loads/retains it.
# "Executed at import" = statements in the module body, recursing through
# top-level `if`/`try`, never into `def`/`class` bodies; an
# `if TYPE_CHECKING:` guard does not execute (`backend.py`'s lancedb
# annotation is the precedent). This extends — does not relax — the
# existing rules: `server` stays exempt from the transitive banned-roots
# rule above, but NO module in the package may drag the engine at import.

WRITE_ENGINE_MODULE: Final = f"{PACKAGE}.app"
"""The write engine entry — only the refresh child `python -m tepochcalli_flow refresh` loads it."""

MODULE_LEVEL_BANNED_ROOTS: Final[frozenset[str]] = frozenset({"cocoindex", "lancedb"})
"""Engine roots banned at module level anywhere under `tepochcalli_mcp/` (T08)."""


def _module_level_import_targets(tree: ast.Module, current_module: str) -> set[str]:
    """Return the imports executed at import time (module body only; lazy scopes excluded).

    Mirrors `_import_targets`' target expansion (both `pkg` and `pkg.sub`
    for `from pkg import sub`) but walks only the module-body statements,
    recursing through top-level `if` (except a `TYPE_CHECKING` guard, which
    never runs) and `try` — never into function/class bodies, where the
    package's legitimate lazy engine imports live.
    """
    targets: set[str] = set()
    stack: list[ast.stmt] = list(tree.body)
    while stack:
        node = stack.pop()
        if isinstance(node, ast.Import):
            targets.update(alias.name for alias in node.names)
        elif isinstance(node, ast.ImportFrom):
            base = _resolve_from(current_module, node)
            if base:
                targets.add(base)
            targets.update(f"{base}.{alias.name}" if base else alias.name for alias in node.names)
        elif isinstance(node, ast.If):
            if not (isinstance(node.test, ast.Name) and node.test.id == "TYPE_CHECKING"):
                stack.extend([*node.body, *node.orelse])
        elif isinstance(node, (ast.Try, ast.TryStar)):
            stack.extend([*node.body, *node.orelse, *node.finalbody])
            for handler in node.handlers:
                stack.extend(handler.body)
        # FunctionDef/AsyncFunctionDef/ClassDef: lazy scope — do not descend.
    return targets


def _module_level_write_engine_violations(source: str, current_module: str) -> list[str]:
    """Write-engine targets `source` imports at module level (empty = compliant)."""
    violations: list[str] = []
    for target in sorted(_module_level_import_targets(ast.parse(source), current_module)):
        if (
            target == WRITE_ENGINE_MODULE
            or target.startswith(f"{WRITE_ENGINE_MODULE}.")
            or target.split(".")[0] in MODULE_LEVEL_BANNED_ROOTS
        ):
            violations.append(target)
    return violations


def test_module_level_rule_rejects_a_top_level_write_engine_import() -> None:
    """Sensitivity: the exact regression must fail (T08).

    Regression caught: someone hoisting `from tepochcalli_flow.app import
    refresh_blocking` (or `import cocoindex`/`lancedb`) to the top of
    `server.py`/any MCP module — the parent would then load the write
    engine at startup. Synthetic sources through the same checker; the
    lazy (`def`-scoped) and `TYPE_CHECKING` forms stay legal.
    """
    assert _module_level_write_engine_violations(
        "from tepochcalli_flow.app import refresh_blocking\n", MCP_COMPOSITION_ROOT
    ) == [WRITE_ENGINE_MODULE, f"{WRITE_ENGINE_MODULE}.refresh_blocking"]
    assert _module_level_write_engine_violations("import cocoindex\n", MCP_COMPOSITION_ROOT) == [
        "cocoindex"
    ]
    assert _module_level_write_engine_violations("import lancedb\n", MCP_COMPOSITION_ROOT) == [
        "lancedb"
    ]
    assert (
        _module_level_write_engine_violations(
            "def _f() -> None:\n    from tepochcalli_flow.app import refresh_blocking\n",
            MCP_COMPOSITION_ROOT,
        )
        == []
    ), "the lazy in-function import (the litellm/none seam) stays legal"
    assert (
        _module_level_write_engine_violations(
            "if TYPE_CHECKING:\n    from lancedb.table import AsyncTable\n", MCP_COMPOSITION_ROOT
        )
        == []
    ), "a TYPE_CHECKING annotation never executes at import (backend precedent)"


@pytest.mark.parametrize("name", ("refresh_child", "refresh_rebuild", "__main__"))
def test_extracted_refresh_modules_stay_engine_free_at_module_level(name: str) -> None:
    """AR-01: promoted refresh modules import no write engine at module level."""
    module = f"{MCP_PACKAGE}.{name}"
    source = _module_source(module)
    assert source is not None
    assert not _module_level_write_engine_violations(source.read_text(encoding="utf-8"), module)


def test_module_level_checker_distinguishes_lazy_imports_in_real_sources() -> None:
    """Anti-vacuity on real files: lazy engine reaches exist but are not flagged.

    `server` DOES reach `tepochcalli_flow.app` (scope-blind walk, inside
    `_refresh_once`) and `backend` DOES reach `lancedb` (lazy +
    TYPE_CHECKING) — if the scope-blind walk stopped seeing them, or the
    module-level checker started flagging them, this test fails instead
    of letting the package rule below pass blind.
    """
    server_path = _module_source(MCP_COMPOSITION_ROOT)
    backend_path = _module_source(f"{MCP_PACKAGE}.backend")
    assert server_path is not None and backend_path is not None
    server_source = server_path.read_text(encoding="utf-8")
    backend_source = backend_path.read_text(encoding="utf-8")
    assert WRITE_ENGINE_MODULE in _import_targets(ast.parse(server_source), MCP_COMPOSITION_ROOT)
    assert "lancedb" in _import_targets(ast.parse(backend_source), f"{MCP_PACKAGE}.backend")
    assert _module_level_write_engine_violations(server_source, MCP_COMPOSITION_ROOT) == []
    assert _module_level_write_engine_violations(backend_source, f"{MCP_PACKAGE}.backend") == []


def test_mcp_package_never_imports_the_write_engine_at_module_level() -> None:
    """T08: no executed-at-import write-engine import under `tepochcalli_mcp/`.

    Regression caught: any module in the package (not only `server.py`)
    gaining a top-level `tepochcalli_flow.app`/`cocoindex`/`lancedb`
    import — merely importing the long-lived parent would then drag the
    write embedder. Behavioural twin: the fresh-subprocess import pin in
    `test_model_lifecycle_beta26.py`. `rglob` covers `tools/` too; the
    sanity asserts the tree really contains the known modules.
    """
    mcp_dir = _PACKAGE_DIRS[MCP_PACKAGE]
    sources = sorted(p for p in mcp_dir.rglob("*.py") if "__pycache__" not in p.parts)
    filenames = {p.name for p in sources}
    assert {"server.py", "backend.py", "refresh_child.py"} <= filenames, (
        "sanity: the package tree resolved (an empty walk would pass vacuously)"
    )
    violations: list[str] = []
    for path in sources:
        parts = list(path.relative_to(mcp_dir).with_suffix("").parts)
        if parts[-1] == "__init__":
            parts.pop()
        dotted = ".".join([MCP_PACKAGE, *parts]) if parts else MCP_PACKAGE
        source = path.read_text(encoding="utf-8")
        for target in _module_level_write_engine_violations(source, dotted):
            violations.append(f"{path.relative_to(mcp_dir)}: {target}")
    assert not violations, (
        "module-level write-engine imports in tepochcalli_mcp/ (lazy function-level "
        "imports only):\n" + "\n".join(violations)
    )


# --- S4b: MCP startup import purity (fresh subprocess, `sys.modules`) ----------
#
# The AST walker above is scope-blind and cannot prove runtime absence
# (dynamic imports, transitive execution at import time). The behavioural
# twin is the fresh-subprocess pin in `test_model_lifecycle_beta26.py`
# (`test_importing_mcp_server_does_not_drag_the_write_engine`, cross-ref'd
# in the T08 section): S4b extends that pin to the full first-open startup
# chain — `huggingface_hub` must stay out of the MCP boot (it entered via
# `embedder -> model_store` at module level), and `model_store` alone must
# import hub-free until a download actually runs.


def _fresh_import_loaded(module: str, watch: tuple[str, ...]) -> dict[str, bool]:
    """Fresh interpreter: import `module`; report which `watch` roots got loaded."""
    flow_dir = str(_PACKAGE_DIRS[PACKAGE].parent)
    mcp_dir = str(_PACKAGE_DIRS[MCP_PACKAGE].parent)
    pythonpath = os.pathsep.join(
        part for part in (flow_dir, mcp_dir, os.environ.get("PYTHONPATH", "")) if part
    )
    env = {**os.environ, "PYTHONPATH": pythonpath}
    code = (
        f"import json, sys, {module}\n"
        f"watch = {list(watch)!r}\n"
        "print(json.dumps({name: name in sys.modules for name in watch}))\n"
    )
    proc = subprocess.run(
        [sys.executable, "-c", code],
        capture_output=True,
        text=True,
        env=env,
        timeout=120,
        check=False,
    )
    assert proc.returncode == 0, proc.stderr
    loaded: dict[str, bool] = json.loads(proc.stdout.strip())
    return loaded


def test_mcp_startup_import_purity_server_loads_no_heavy_module() -> None:
    """S4b: importing `tepochcalli_mcp.server` loads no hub/torch/engine.

    Diagnosis Item 1: the first OpenCode open after an update paid a cold
    import of the Hub client (via `embedder.py` → `model_store.py:54`)
    before the first stdio frame. The startup chain must stay hub-free —
    and the already-lazy torch/cocoindex/lancedb must stay out too.
    """
    loaded = _fresh_import_loaded(
        MCP_COMPOSITION_ROOT,
        (MCP_COMPOSITION_ROOT, "huggingface_hub", "torch", "cocoindex", "lancedb"),
    )
    assert loaded[MCP_COMPOSITION_ROOT] is True, "sanity: the import really happened"
    for module in ("huggingface_hub", "torch", "cocoindex", "lancedb"):
        assert loaded[module] is False, f"importing the MCP server dragged in {module}"


def test_mcp_startup_import_purity_model_store_loads_no_hub() -> None:
    """S4b: `tepochcalli_flow.model_store` alone imports hub-free.

    `snapshot_defect` (the read-path predicate `embedder` consumes at MCP
    startup) needs no Hub client; the `tqdm` progress classes are built
    lazily by `_progress_class` on the download path only.
    """
    loaded = _fresh_import_loaded(
        f"{PACKAGE}.model_store",
        (f"{PACKAGE}.model_store", "huggingface_hub"),
    )
    assert loaded[f"{PACKAGE}.model_store"] is True, "sanity: the import really happened"
    assert loaded["huggingface_hub"] is False, "importing model_store dragged in huggingface_hub"
