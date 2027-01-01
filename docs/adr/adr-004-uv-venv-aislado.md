# ADR-004: Isolate Python dependencies with uv and a local project venv

* **Status:** Accepted
* **Date:** 2026-10-21
* **Decision Makers:** Architect (/spec interview), Product Owner (user)
* **Consulted:** uv capabilities (managed CPython bootstrap, `uv venv`, `uv sync`)
* **Informed:** Author of the wizard (ADR-003), flow/MCP maintainers
* **Traceability:** docs/BACKLOG.md (cognitive debt 3-4), specs/spec-vault-structure.md (`.tepochcalli/` layout), specs/spec-installer-wizard.md

## 1. Context and Problem Statement

The processing stack (CocoIndex + sentence-transformers + Docling + markitdown-mcp + LanceDB) is Python, with heavy native dependencies (pyarrow, torch). The target user is a researcher, not a Python developer: they must not install Python on their host, must not manage environments, and the vault must remain portable. The BACKLOG.md question: can the wizard install everything automatically in a safe, `.venv`-type environment, with no extra commands?

## 2. Decision Drivers

* Zero Python installation by the user on the host.
* Total isolation: dependencies live inside the vault (`/.tepochcalli/venv/`), not in global site-packages.
* Reproducibility: pinned versions (`pyproject.toml` + lockfile) shared between flow and MCP.
* Installation speed (weight of torch/pyarrow) and low relative disk overhead.
* Manageable by the binary wizard (ADR-003) without invoking arbitrary host installers.

## 3. Considered Options

* **uv with project venv** — uv manages its own CPython (downloads a managed interpreter if the host has none); `uv venv .tepochcalli/venv` + `uv sync` resolve and install pinned deps; a single static binary bootable in `.tepochcalli/bin/`.
* **Standard pip + `python -m venv`** — requires a pre-existing Python on the host; slow resolution/installation for heavy wheels.
* **Poetry/PDM** — Python project management, but they assume a base interpreter and add their own installation layer.
* **Conda/miniforge** — resolves heavy binaries, but installing a large environment manager on the host contradicts "the user installs nothing".
* **Python embedded inside the Rust binary (PyO3)** — removes visible Python, but couples the whole native chain to the wizard and complicates the use of libs with an unstable ABI.

## 4. Decision Outcome

**Chosen option: uv + local project venv.** The wizard bootstraps the `uv` binary in `.tepochcalli/bin/`; uv installs its own managed CPython (the user needs no Python); `uv venv` + `uv sync` materialize `.tepochcalli/venv/` with the pinned dependencies from `.tepochcalli/pyproject.toml` (`cocoindex[lancedb]`, `sentence-transformers`, `docling`, `markitdown-mcp`). Exactly the "safe .venv" semantics requested by BACKLOG.md is obtained, with zero friction for the user.

### 4.1 Confirmation

* Clean VM without Python: after the wizard, `test -x .tepochcalli/venv/bin/python` and `.tepochcalli/venv/bin/python -c "import cocoindex"` succeed.
* Running the wizard twice does not duplicate or corrupt the environment (idempotency test, SPEC.md §Testing).

## 5. Pros and Cons of the Options

### uv (chosen)

* ✅ **Pros:** Auto-installs a managed CPython; fastest resolver/installer in the ecosystem; reproducible lockfile; single binary easy to bootstrap from Rust; standard project venv.
* ⚠️ **Cons:** First start requires internet (wheels + interpreter); ~1-2GB extra disk (budgeted in TRD).
* ⚖️ **Neutral:** The vault comes to contain an executable environment; gitignore of `.tepochcalli/venv/` mandatory.

### pip + venv

* ✅ **Pros:** Universal, zero new software.
* ⚠️ **Cons:** Requires Python ≥3.10 on the host; painful slowness with torch; no modern lockfile by default.
* ⚖️ **Neutral:** —

### Poetry / PDM

* ✅ **Pros:** Excellent for development.
* ⚠️ **Cons:** They do not solve the absence of a base interpreter; more installation layer for the wizard.
* ⚖️ **Neutral:** —

### Conda / miniforge

* ✅ **Pros:** Robust scientific binaries.
* ⚠️ **Cons:** The "installer" becomes 500MB+ of manager on the host; terrible UX for the goal.
* ⚖️ **Neutral:** —

### Embedded Python (PyO3)

* ✅ **Pros:** Monochromatic distribution.
* ⚠️ **Cons:** Couples the native ABI of the whole RAG stack to the wizard; prohibitive cross-platform rebuilds.
* ⚖️ **Neutral:** —

## 6. Consequences

* ✅ **Positives:** The user runs one command and obtains a complete environment; flow and MCP share the same pinned venv; updating dependencies = bump in `pyproject.toml` + `uv sync`.
* ⚠️ **Negatives / Risks:** Vault disk usage grows (venv 1-2GB); the venv is not portable between OSs → reinstall (do not copy) the vault between machines with a different system.
* ⚖️ **Neutral:** A `pyproject.toml` + `uv.lock` artifact appears in `.tepochcalli/` that the wizard template maintains.

## 7. Related Decisions

* ADR-003 — the binary wizard is the one that bootstraps `uv` into `.tepochcalli/bin/`.
* ADR-002 / ADR-001 — this venv pins the versions of `cocoindex[lancedb]`.
* ADR-005 — `opencode.json` points `mcp.servers.tepochcalli-rag.command` to this venv's Python.

## 8. Compliance and Review

* **Success metrics:** 0 reported errors of "Python package conflict on host"; installation <5 min on a typical connection.
* **Next review date:** 2027-04-21
* **Revisit triggers:** uv abandons interpreter bootstrapping; air-gapped corporates → offline wheel bundles would be needed (`--offline` flag).

## Amendment 2026-12-21 (beta.24 cycle) — partial supersession

Owner authorization 2026-12-21: partially outdated Accepted ADRs may be edited; original text above remains intact.

* **Superseded:** the §4 dependency list (`docling`, `markitdown-mcp`) → **markitdown in-process**, no standalone server ([ADR-011](adr-011-politica-dependencias-dos-librerias.md)); and "bootstraps the `uv` binary in `.tepochcalli/bin/`" → `uv` runs from `state_dir()` outside the vault, `.tepochcalli/bin/uv` is a symlink on Unix ([ADR-017](adr-017-instalacion-filesystem-agnostica.md)).
* **Remains in force:** uv + local `.tepochcalli/venv` with a managed CPython; the user needs no Python on the host.

---
