# Code Style — Tepochcalli

> Repository conventions. What is automated (linter/formatter) is applied with tools;
> the rest is done in review. Documentation in English; technical terms/identifiers unchanged ([ADR-032](adr/adr-032-documentation-in-english.md)).

## Tools and commands

| Area | Toolchain | Commands (root Justfile recipes) |
| --- | --- | --- |
| Python (`.tepochcalli/flow/`, `.tepochcalli/mcp/`) | ruff (lint+format) + mypy `--strict` + pytest | `just python-lint-fix` · `just python-fmt` · `just python-typecheck` · `just python-test-unit` · `just test-mcp-tools`/`test-mcp-wire`/`test-engine`/`test-converter` |
| Rust (wizard `crates/tepochcalli`) | rustfmt, clippy | `just rust-fmt` · `just rust-lint` · `just rust-test` · `just rust-ci` |
| Docs | markdownlint (disabled rules: long lines in MD) | `just md-lint` |
| Commits | Manual Conventional Commits (hook pending decision in Phase 1) | see §Commits |

`just quality` and `just ci` cover both languages; the `just python-*` / `just rust-*` recipes
touch only one.

Python ALWAYS runs via `just` recipes: the Justfile exports `UV_PROJECT_ENVIRONMENT=venv`
(uv 0.13.16 quirk: without that variable, uv creates a parallel `.venv` with unpredictable drift). A raw
`uv` by hand outside the recipe is the source of double environments. The
type gate is **real and strict**: `just typecheck` runs `mypy` with `strict = true` pinned in
`[tool.mypy]` of its
`pyproject.toml` — no `[[tool.mypy.overrides]]` for the project's own code and no relaxation flags, and in
CI between `ruff format --check` and `pytest` (`.github/workflows/ci.yml`). Typed surface:
**`flow/` + `mcp/`** (`files = ["flow", "mcp"]` — expanded in Phase 2 T1 with the creation of the
`tepochcalli_mcp` package), and the tests live outside this uv project (they are not typed). Third-party edges without
useful annotations are bounded with `cast` or a specific, commented `# type: ignore[code]` — never with
a whole-module override.

## Python conventions (flow + MCP)

* **Strict type hints in public signatures** of flow tools and transformations;
  `from __future__ import annotations`; no `Any` at the contract edge — args are validated
  explicitly in the tool handlers (spec-mcp-server).
* Small modules: `flow/` = declarative definition of transformations (pure functions per
  stage, memoized with `@coco.fn(memo=True)`); `mcp/` = handlers + schemas + config loader;
  no business logic in `__main__`.
* Errors: internal typed exceptions → single mapping to public codes
  (`VALIDATION_ERROR` etc., spec-mcp-server §Error handling); never free text as a tool error.
* Names: `snake_case` functions/variables, `PascalCase` classes, `UPPER_SNAKE` constants;
  packages: `tepochcalli_flow`, `tepochcalli_mcp`.
* Brief docstrings in English ([ADR-033](adr/adr-033-codebase-documentation-in-english.md))
  with an example when the function affects an acceptance criterion
  (latency, tokens, citations).

```python
def _truncate_for_budget(results: list[Chunk], max_tokens: int = 1600) -> list[Chunk]:
    """Truncate results by score down to the contract's token budget.

    Guarantees criterion 4 (≤2000 tokens per query including context). The estimator
    is chars/4 (approx. ES/EN); the margin up to 2000 covers the question + agent citations.
    """
    out: list[Chunk] = []
    used = 0
    for chunk in sorted(results, key=lambda c: c.score, reverse=True):
        cost = len(chunk.text) // 4 + CITATION_OVERHEAD_TOKENS
        if used + cost > max_tokens:
            break
        out.append(chunk)
        used += cost
    return out
```

## Rust conventions (wizard)

* `rustfmt` default; `cargo clippy -D warnings` in PR CI.
* Installer phases: one module per phase with explicit `execute()` and `compensate()`
  (rollback by compensation — spec-installer-wizard); state as a phase enum, not loose booleans.
* Exit codes from the §Failure UX as named constants (`EXIT_NETWORK_*`).
* `thiserror` for wizard errors; no `unwrap()` on user paths.

### Tests: level by location and name

`crates/tepochcalli/tests/` is not split into `unit/ integration/ e2e/`: Cargo only compiles
`tests/*.rs` and `tests/<dir>/main.rs`, and a subdirectory without `main.rs` is ignored **silently**.

* **Tier 1** — `src/<module>.rs` with `#[cfg(test)] mod tests`: pure or private logic
  (parsers, escaping, estimators, error mappings).
* **`int_<topic>.rs`** — no child process: fake ports, `tempfile`, public API
  (`int_swap.rs`, `int_ports.rs`, `int_domain.rs`).
* **`e2e_<topic>.rs`** — spawns the binary (`bin()`, `env!("CARGO_BIN_EXE_…")`) or a script
  (`e2e_installers.rs`, `e2e_cli_help.rs`).
* **`tests/common/`** — shared support, not a target.

`int_architecture.rs` enforces the convention (`tests_layout_uses_tier_prefix`,
`e2e_tests_spawn_a_process`, `int_tests_do_not_spawn_a_process`): a misclassified file
turns the gate red, not the reviewer's memory. When adding a test: does it need the binary? `e2e_`;
does it need FS or fakes? `int_`; is it pure logic? `#[cfg(test)]` in `src/`. Installers are
tested through their `TEPOCHCALLI_RELEASE_BASE_URL` seam (loopback mirror); PowerShell is only
pinned statically because it does not run in Linux CI.

## Line thresholds by file (code)

Applies to the project's code files (`.py` under `flow/`/`mcp/`, `.rs` under
`crates/`); gitignored artifacts (`venv/`, `db/`, `models/`, `target/`) and the
**documentation** (its own threshold in the next section) do not count. Goal: readable, modular, editable files.
Count = total file lines (`wc -l`);
**every refactor demanded by the table brings the file below <500**.

| Lines | Rule |
| --- | --- |
| ≤ 500 | Compliant. |
| 501 – 700 | If **not** justifiable or necessary: refactor, simplify and/or generate new files down to <500. If **justifiable** or necessary: that figure is allowed. |
| 701 – 1000 | Same criterion as the previous band, but justification is only accepted **with a warning** to refactor the code as soon as possible. |
| > 1000 | **Mandatory** to refactor, simplify and/or generate new files to reduce it to **<500** — no justification exception. |

* The justification for an admitted figure (501–1000) is recorded in the commit/PR that creates or lengthens
  the file; if the why is not visible in the code, leave a comment in the file.
* It is a review rule, still **with no automatic gate**: whoever lengthens a file past a
  threshold declares it in review.

## Line thresholds by documentation (.md)

Applies to the project's `.md` files — root, `docs/`, `specs/`, `tasks/` — **without
`obsidian-workspace/`** (payload frozen until Phase 5); gitignored assets also do not count
(`skills/`, `agents/`, `commands/` at the root) nor `.md` files that are
test data (`tests/fixtures/`). Count = total lines (`wc -l`). Goal: readable, maintainable
documentation.

| Document | Threshold |
| --- | --- |
| `CHANGELOG.md` · `README.md` (root) · `docs/BACKLOG.md` | **No limit** (CHANGELOG = history and change log; BACKLOG = requirements source, do not edit without the owner's authorization; if it is a decision, it requires an ADR/amendment; goal <500, see §7 Split policy). |
| `tasks/**` · `docs/diagnosis/**` | **< 1000** lines. |
| `docs/WORKFLOW.md` · `docs/TECH_DEBT.md` | **< 700** lines. |
| The rest of the documentation | **< 500** lines. |

When a threshold is exceeded, the actions depend on the band — the goal is to bring it **below
its own band's threshold**, not to <500:

* **`<500` band:** refactor, simplify, contract and/or **generate new documents**
  (split; update the index and the links that reference the split document).
* **`<700` and `<1000` bands:** only refactor, simplify, contract, summarize content or
  remove stale, irrelevant content — **without splitting into new documents** (they are
  long by nature: plan, debt log, tasks, diagnosis).
* The **path** sets the threshold, not the name: `docs/diagnosis/README.md` is the `<1000` band,
  not the root README exempt from it.

## Naming of files and docs

| Construct | Convention | Example |
| --- | --- | --- |
| Specs | `specs/spec-<kebab>.md` | `spec-rag-engine.md` |
| ADRs | `docs/adr/adr-NNN-<kebab>.md` (3 digits, immutable sequential) | `adr-001-motor-rag-cocoindex.md` |
| Core docs | Fixed project `docs/<UPPERCASE>.md` files | `APPFLOW.md`, `TECH_DEBT.md` |
| Canonical terms | Exact, in every document (see the AGENTS.md checklist) | `tepochcalli-rag` · `.tepochcalli/` · `00-resources/` · `cocoindex` · `markitdown` |
| Branches | `feature/…` `fix/…` `chore/…` (git-workflow skill) | `feature/wizard-phase5` |

* Python/Rust source files: English (the artifacts travel with the payload).
* Documentation prose in English; commit subjects may be in Spanish; identifiers and tool names: those of the contract (English).

## Markdown and diagrams

* Mermaid: valid syntax in every block (it cannot be run "by eye" — check the balance of
  brackets/quotes); labels with special characters are quoted: `A["text (with) parentheses"]`.
* Tables for comparisons; code with an example > descriptive paragraph.
* Relative links between specs/docs always functional (verify after renaming).

## Commits (Conventional Commits)

* Format: `type: summary` (≤72 columns; commit subjects may be in Spanish) + optional body
  explaining the **why** + mandatory `Co-Authored-By: …` trailer.
* Types: `docs` `feat` `fix` `refactor` `test` `chore`. One commit = one logical decision
  (atomicity; e.g.: ADRs enter separately from the specs and the docs).
* No "megapatch" commits: logical groups aligned with the docs/WORKFLOW.md phases.

## Payload-specific rules

* `obsidian-workspace/opencode.json`: the wizard may only touch `mcp.servers.*` of the
  managed entries; the rest of the JSON is preserved byte-for-byte (conservative merge).
  **Exception approved by the owner (2026-11-18, revised 2026-12-04):** in the target flow,
  **Update (H7)** overwrites `.opencode/`, `.tepochcalli/`, `.gitignore`, `opencode.json` and
  `AGENTS.md`; **Remove (H8)** removes `.opencode/`, `.tepochcalli/` and `opencode.json` — **not**
  `AGENTS.md` (BACKLOG.md §2 / US-H8) —; in both cases writing happens via **atomic staging**
  ([ADR-022](adr/adr-022-instalacion-staging-atomico.md)): the new content is materialized and
  validated in `.tepochcalli-staging/` and published via `rename`; **no prior journal or backup**.
  Remove deletes directly (renames into staging and deletes it) and its cancellation leaves the staging for
  deletion. The first Install and `config` re-entries keep conservative byte-for-byte merge
  except for the managed `mcp.servers.*`. References:
  specs/spec-installer-historial.md §Amendment 2026-12-04 and ADR-022 (Accepted 2026-12-04).
  **Revised 2026-12-07 (Accepted 2026-12-07, [ADR-024](adr/adr-024-update-backup-merge.md) — the text above
  remains as history with this pointer):** **Update** = only the **3 managed entries**
  (`.opencode/`, `.tepochcalli/`, `opencode.json`; `AGENTS.md` and `.gitignore` leave the scope,
  except for the **2-line merge exception**: it adds `.tepochcalli-staging*/` and
  `.tepochcalli-backup-*/` to the vault's `.gitignore` only if missing — P5,
  docs/backlog/wizard-etapas-instalacion.md §7); before that, **U1 · Stage 1 `Backup configs`** copies
  `tepochcalli.toml` + `opencode.json` to `.tepochcalli-backup-<UTC>/` at the vault root, just
  before overwriting them; `MODEL_DIR` is never touched; **Remove** follows the **R1–R4** order (list models →
  remove harness (`.opencode/` + `opencode.json`) → remove `MODEL_DIR` → remove `.tepochcalli/`)
  with no restore — cancellation leaves the staging and the menu offers "Finish removal" (P6); **Install**
  is a **tree union with the payload winning on conflict**, `opencode.json` merged by key and
  nothing else is touched (P1). References: specs/spec-installer-wizard.md §Amendment 2026-12-07
  (Accepted 2026-12-07), ADR-023/ADR-024.
* Never commit artifacts: `.tepochcalli/{venv,db,models,bin,config}` (vault gitignore,
  spec-vault-structure).
* `docs/BACKLOG.md` is the requirements source and is not edited without the owner's authorization; the change log lives in `CHANGELOG.md` and, if it is a decision, requires an ADR/amendment; the new detail lives in `docs/PRD.md`/specs.
