# Navigation Flow — Tepochcalli v1

**Date:** 2026-10-21 | **Author:** Architect (interview /spec)

## 1. Actors and roles

| Role | Description | Surfaces | Trigger |
| --- | --- | --- | --- |
| Researcher (human) | Vault owner | Obsidian (notes/PDFs) + OpenCode terminal | opening the vault |
| Kukulkán | Workspace orchestrator | routing, state, suggestions | conversation |
| Specialists | Nezahualcóyotl · Pochteca · Chilam · Tlacuilo | commands `/rubric…/update` | via Kukulkán |
| tepochcalli-rag | MCP tools (7) | `search`, `index_refresh()`, `add_source`, `rag_status`, `convert_document`, `convert_base64`, `list_formats` | agent tool-call |
| markitdown | in-process library | conversion to Markdown inside `tepochcalli-rag` (engine + converter tools) | `add_source` / `convert_*` |

Note: the product UI inside the vault is Obsidian + OpenCode; there are no own screens there
(out of scope PRD §5). The installer does have them: console V-01…V-19, in §5.

## 2. Journey (a) — daily research flow (9 commands)

```mermaid
flowchart TD
    A["User opens the vault and describes a topic to Kukulkán"] --> B["/rubric (Nezahualcóyotl)<br/>matrix: question, scope, criteria"]
    B --> C["/research (Pochteca)<br/>index_refresh + search in 00-resources + web<br/>writes only to 01-tasks/research/ (mandatory frontmatter)"]
    C --> D["/validate (Chilam)<br/>quality report in 04-review/, contradictions"]
    D -->|No| C
    D -->|Yes| E["/synthesize (Nezahualcóyotl)<br/>thematic axes + outline"]
    E --> F["/cite (Chilam)<br/>APA/MLA/Chicago references + traceability"]
    E --> G["/draft (Tlacuilo) in 02-drafts/<br/>writing with citations from /cite"]
    G --> H["/review (Chilam)<br/>simulated peer review in 04-review/"]
    H -->|Corrections| E
    H -->|Approved| I["final document in 02-drafts/ (+ citations in 03-citations/)"]
    I --> J["/transform (Tlacuilo)<br/>artifacts in 05-outputs/: CSV/Excel · Jupyter · presentation · mind map"]
    I --> K["/update (Tlacuilo)<br/>later pinpoint corrections"]
```

Cross-cutting rule: every step that queries own material first goes through `search`
(MCP-first, spec-agent-workflow §AGENTS.md); the results cite `source_path`+`heading`.

## 3. Journey (b) — "I add a PDF and ask 30s later"

1. The user drags `paper.pdf` into `00-resources/lit/` in Obsidian (or via a file manager).
2. They ask in OpenCode: "what does paper.pdf say about X?"
3. The agent (AGENTS.md rule) invokes `tepochcalli-rag.index_refresh()` →
   response `{scanned, indexed:1, skipped, elapsed_ms}` (Δ<30s for typical material;
   a large PDF may take longer — visible progress).
4. The agent invokes `search("X", path_filter="00-resources/lit/**")` (<500ms).
5. Generated answer with citations: `00-resources/lit/paper.pdf » 2.3 Outcome measures (chars 4120-5088)`.
6. The user navigates in Obsidian to the PDF and sees the exact passage — full loop without leaving the vault.

## 4. Journey (c) — "convert this URL into my sources"

1. User: "save https://…/report as a source in `lit-clima/`".
2. Agent: `add_source(uri="https://…/report", subdir="lit-clima/")`.
3. `add_source` server: in-process markitdown converts the URI to Markdown; writes
   `00-resources/lit-clima/report.md` with `source_uri`/`converted_at` frontmatter; runs
   `index_refresh` and returns `{ok, written_to, indexed}`.
4. The agent confirms the citable path; the source now enters future `search` queries.
5. (Conversion with no indexing: `convert_document`/`convert_base64` write the `.md` inside the
   vault and return **only the 5-key summary** — never the body; `index_refresh` is
   requested separately when the user wants to search in it.)

## 5. Journey (d) — first start with the wizard (inherited mechanics, channel replaced 2026-11-19)

> **Status:** the channel and TUI of this journey were **replaced on 2026-11-19** by the
> target journey below (ADR-014 `Accepted`); the mechanics of the 8 F1-F8 install phases
> remain in force below. **Note 2026-12-07:** F1–F8 are retired from the live nomenclature
> (stages I/U/C/D/R, Amendment 2026-12-07 — see journey v2); this block is preserved as history.

1. **Step 1 — install the binary (inherited):** `cargo binstall tepochcalli` (channel of
   ADR-013, replaced by ADR-014). The user saw binstall resolve the crate on crates.io, download the
   release asset and leave it in `~/.cargo/bin/tepochcalli`; **it runs no `.sh`** and does not compile if
   there is an asset for their target (`x86_64`/`aarch64` Linux GNU, `x86_64`/`aarch64` macOS, `x86_64`
   Windows MSVC). Host requirement: `cargo` + `cargo-binstall`
   (`cargo install cargo-binstall --locked`). Fallback with no toolchain:
   `curl -L https://github.com/Fisherk2/…/install.sh | sh` (or `install.ps1`), inspecting the
   script before running it.
2. **Step 2 — configure the vault:** `tepochcalli install --vault <path>`. There are two commands
   because **binstall does not forward flags to the binary**: `--vault`, `--offline` and `--skip-model` go
   here, not into the `cargo binstall`. The user saw the line-based TUI (`dialoguer`, then
   `ratatui`+`crossterm` with the H5 menu between 2026-11-19 and 2026-12-01, `dialoguer` again from
   journey v2; no TTY with `--non-interactive`): F1 prereq detection (OS/arch, RAM ≥ 8 GB, disk ≥ 4 GB;
   Obsidian and OpenCode V2 are only detected, not installed) → F2 chooses/creates the
   vault directory (reuses it if it exists, never deletes).
3. F3 copies the payload `obsidian-workspace/` **embedded in the same `uvx` wheel**
   (`[tool.maturin] data = "wheel-data"`, §Amendment 2026-12-01): **one-version rule** with no
   download of the Releases `tar.gz`/sidecar (`--payload-url` remains only as compatibility
   with old releases), with a merge that does not overwrite
   (what exists stays intact and is noted), without touching `.obsidian/`; creates `00-resources/`
   with 2 placeholders (1 valid `.md` + 1 `.pdf`) and writes `.install-intent`.
4. F4 `uv` bootstrap in `.tepochcalli/bin/` (SHA-256 verified, no remote scripts)
   → F5 `uv venv` + `uv sync --frozen` in `.tepochcalli/venv/` → F6 "Embedding provider" menu
   (5 exits, no preselected model: the user types an HF ID
   or chooses an API; each row with
   💾/🧠/🎮 and a `measured`/`estimated`/`declared` label + badges; test-embed gate with
   measured peak RSS) → F7 writes `index-meta.json` with `model`/`dims` **without indexing**
   (the harness builds the index with `index_refresh`; 2nd run ⇒ `INDEX_EMPTY` is
   resolved with an idempotent refresh) → F8 conservative merge of `mcp.servers`
   (atomic staging, per-OS portable command, with no `markitdown` registration) + structural
   verification in Rust, without starting Python.
5. End: "open Obsidian at `<path>`, run `opencode`, try /rubric". The user did NOT
   install Python/Node or type dependency commands.
6. Smoke: the user adds a note to `00-resources/` → journey (b) works.

**Windows is supported with verification pending (signed decision, 2026-11-13,
`declared` label).** The preceding journey assumes Linux or macOS. In the repo there exist the target
`x86_64-pc-windows-msvc` (`dist.toml` and `release.yml`), `install.ps1`, the
`venv/Scripts/python.exe` layout (D20) and the wizard's `cfg!(windows)` branches, but **none of that path
was ever run on Windows**: neither the installer, nor the path-5 smoke, nor the CI matrix
(the matrix was ubuntu+macos; `release.yml` has never run — M6). **Consequence for the
user:** you can install it on Windows by that path, but nobody has verified that it works; if it
fails, no support is committed.
The "verification pending" caveat drops with a path-5 smoke (`--non-interactive --skip-model`)
run on a `windows-latest` runner over a real release, the `Scripts/` layout verified in the
installed vault, the archived evidence and a Windows row in the CI matrix. Detail:
[docs/TRD.md](TRD.md) §2 and [docs/TECH_DEBT.md](TECH_DEBT.md) §D-b.

Flags: `--offline` (re-installation with caches; no network), `--skip-model` = the embedder menu's
"Configure later" exit (ADR-007 D7.1-5): the vault is fully installed, the
initial indexing is skipped and the RAG is left in `degraded` state;
`search`/`index_refresh`/`add_source` return `E_NO_EMBEDDER` with `fix_hint`, and `rag_status()`
reports `degraded` with the remedy; re-entry via `uvx tepochcalli config embedder` (D8.4 flow).

### Target journey of 2026-11-19 (Phase 6.5 completed — mechanics in force, interface replaced on 2026-12-01)

> **Status:** this block remains as **current-historical**: the mechanics (H5 gating by version,
> H6-H11, F1-F8 phases, exit codes) remain the wizard's state; its **interface** layer
> —full-screen TUI with buttons, `ratatui`/`crossterm` and cancellation "from the
> screen"— was **replaced on 2026-12-01** by journey v2 (console CLI wizard)
> below, as was done with journey (d).

Requirement: [docs/BACKLOG.md §"Wizard de instalación: flujo destino"](BACKLOG.md) (H5-H11); design:
[../specs/spec-installer-historial.md](../specs/spec-installer-historial.md) §Amendment 2026-11-18 —
target flow (Accepted 2026-11-19) and [ADR-014](adr/adr-014-distribucion-uvx-pypi.md) /
[adr-015](adr/adr-015-dispositivo-inferencia-wizard.md) (**Accepted 2026-11-19**). This journey
**remains** the current state of the wizard's **mechanics**; journey (d) describes the
installation living below it, and journey v2 below replaces only the interface layer.

1. **Startup:** `uvx tepochcalli` — a single command, with no project binary in PATH and no
   runtime downloads (single channel, ADR-014 Accepted). Refresh: `uvx --refresh tepochcalli`.
2. **Menu with buttons according to the version (H5; interface of the time: full-screen TUI, today a console prompt
   with the same gating — see journey v2):** header with the wizard's version, the
   installed one (read from `.tepochcalli/pyproject.toml`) and the embedder status — external API
   key or local model in `.tepochcalli/models/`, or `not configured`; verified on a real TTY
   with `Tepochcalli 0.1.0 · installed: — · embedder: not configured`. The **5 buttons** are
   🔵Install · 🟢Update · 🟣Change Embedder · 🔴Desinstall · 🟠Exit, and every block is a
   disabled button with a visible reason:
   * **not installed** → the only available one is 🔵Install (🟢Update, 🟣Change Embedder, 🔴Desinstall
     disabled);
   * **installed == wizard** → 🟢Update and 🔵Install disabled;
   * **installed < wizard** → 🔵Install disabled;
   * **installed > wizard** → all disabled **except 🟠Exit**, with the exact command to
     copy in order to refresh the `uvx` cache: `uvx --refresh tepochcalli`.
3. **🔵 Install (H6):** confirms what and where (including the `.tepochcalli/` runtime with `cocoindex`
   and `markitdown`) → embedder phase with requirements extraction and hardware detection →
   progress bar.
4. **🟢 Update (H7):** overwrites `.opencode/` and `.tepochcalli/` and **warns** that it will also overwrite
   `.gitignore`, `opencode.json` and `AGENTS.md`; **atomic staging before writing**
   ([ADR-022](adr/adr-022-instalacion-staging-atomico.md), Accepted 2026-12-04; it replaces the
   mandatory backup of the owner's 2026-11-18 exception); shows the target
   directory and progresses.
5. **🔴 Remove (H8):** removes `.opencode/`, `.tepochcalli/` and `opencode.json` — nothing else —
   after warning and confirmation, leaving `AGENTS.md` and `00-resources/` intact (measured:
   1,44 s with the old backup; with no prior copy after ADR-022, pending re-measurement).
6. **🟣 Change Embedder (H9):** **suggested** catalog from `presets.toml` (rows with no preselection,
   e.g. `paraphrase-multilingual-MiniLM-L12-v2` or `BAAI/bge-m3`) and free ID from
   HuggingFace with `test-embed` gate and optional `HF_TOKEN`; 💾/🧠/🎮 requirements labelled
   `declared`/`estimated`/`measured` before choosing; a `not recommended` badge is a **warning, never a
   block**; **explicit device** `cpu` (preselected) / `cuda`/`cuda:N` — GPU with no probe ⇒ button
   disabled with the `GPU not detected` reason; forcing it only warns with `measured`
   provenance (runtime auto-selection: rejected). Re-entry via `uvx tepochcalli config embedder` **preserves**
   the existing device as the preselection ([ADR-015](adr/adr-015-dispositivo-inferencia-wizard.md) Accepted 2026-11-19). **e2e verification of this journey: not run** (it requires downloading ~470 MB and rebuilding the index); covered with fake integration (`e2e_swap`, `int_ui_menu`) — see [WORKFLOW.md](WORKFLOW.md) §Phase 6.5.
7. **🟠 Exit (H10):** exits without materializing or modifying anything.
8. **Close (H11):** after any option except Exit, any key confirms and the thank-you
   message dismisses the installer.

### Target journey v2 (2026-12-01 — console CLI wizard)

> **Status:** it replaces the block above **only in the interface layer**. Design:
> [ADR-019](adr/adr-019-asistente-cli-consola.md) (interface), [ADR-020](adr/adr-020-catalogo-embedders-sin-default.md)
> (embedders) and [ADR-021](adr/adr-021-config-tepochcalli-toml.md) (config) — all three
> **Accepted 2026-12-01**. Screens V-01…V-19 (visual standard):
> [wizard-cli-vistas.md](backlog/wizard-cli-vistas.md) · formal stories:
> [wizard-cli-flujo-consola.md](backlog/wizard-cli-flujo-consola.md).
>
> **Amendment 2026-12-07 (Accepted 2026-12-07 — ADR-023/ADR-024):** the 8 F1–F8 phases are **RETIRED from
> the live nomenclature** by the 2026-12-07 Amendment (stages I/U/C/D/R of
> [wizard-etapas-instalacion.md](backlog/wizard-etapas-instalacion.md) §6); the Accepted 2026-11-xx
> blocks are preserved as history.

1. **Interface engine:** `dialoguer 0.12` + `indicatif` (new, **authorized by the owner on
   2026-12-01**) replace `ratatui 0.30`/`crossterm 0.29` (**retirement completed in S7**). `libc`/`signal-hook` stay
   (SIGINT + `killpg`). Rendering in **sequential blocks with cleanup between screens**
   (2026-12-04 amendment of [ADR-019](adr/adr-019-asistente-cli-consola.md)): `\x1b[H\x1b[2J\x1b[3J`
   on the same terminal, with no alternate-screen or `wait_key`; no-op on a pipe
   (`NO_COLOR` gates only the colour, not the erase — F5, 2026-12-10).
2. **Startup:** `uvx tepochcalli` (single channel, ADR-014). Main menu as a console prompt:
   V-01 (not installed) · V-02 (old version) · V-03 (current version) · V-04 (future
   version, with the exact command `uvx --refresh tepochcalli` or `uvx tepochcalli@latest`). The
   H5 gating survives intact: every block is a disabled option with a visible reason.
3. **Actions (5):** 🔵 Install · 🟢 Update · 🟣 Change Embedder · 🔴 Remove · 🟠 Exit.
   Canonical subcommand `uvx tepochcalli remove` (first **declared target** release `0.1.0-beta.7`,
   not published); `uninstall`/`desinstall` remain as deprecated aliases that **name `remove`** in
   their notice and **expire in stable `0.1.0`** (ADR-019 §4.5).
4. **Flows (current graph — copy of the 2026-12-07 views, with V-19):**
   * 🔵 Install: V-14 -> V-11/12 -> V-05 -> V-15 -> V-19 -> V-15 -> V-17 — **stages I1–I5 run
     in V-15/V-19** (V-19 is the gate of I4).
   * 🟣 Change Embedder (change model): V-07 -> V-10 -> V-11/12 -> V-05 -> V-13 -> V-17 — C1–C3.
   * 🟣 Change Embedder (delete model): V-07 -> V-05 -> V-09 -> V-17 — D1–D3.
   * 🟣 Change Embedder (change execution): V-07 -> V-08 -> V-17 — no payload/venv stages.
   * 🟢 Update: V-05 -> V-06 -> V-19 -> V-06 -> V-17 — U1–U5 (V-19 gate of U4; U1 backup, D-017).
   * 🔴 Remove: V-05 -> V-16 -> V-17 — R1–R4; deletes `.opencode/`, `.tepochcalli/`, `opencode.json`
     and `MODEL_DIR`, leaves `AGENTS.md`, `00-resources/`, `.obsidian/` and the user's notes.
5. **Ctrl+C (frozen rule):** at a prompt (menu, confirmation, selection) it aborts with **exit 41**
   (`UserAborted`) **with no rollback** — nothing written yet; during a phase that writes or
   downloads it triggers the **V-18 rollback**: **warning before compensating + forced exit possible**
   (second SIGINT/Esc, `EXIT=130`), which may leave remnants; "no remnants" and ≤15 s only if
   the compensation completes; if it takes longer, the log explains why; on finishing it returns to the main
   menu (2026-12-02 amendment of ADR-019).
6. **Config (ADR-021 Accepted 2026-12-01):** `.tepochcalli/tepochcalli.toml` at the runtime root — the
   `.tepochcalli/config/` folder disappears; plaintext `api_key` with `600` permissions and **per-file** gitignore
   (the wheel staging is `git ls-files -z -- obsidian-workspace`: whatever is not
   ignored would travel to PyPI). Model in `MODEL_DIR` (default `.tepochcalli/models`, D-015) via
   subprocess `uvx --from "huggingface_hub==2.7.0" hf download` (D-016, ADR-023 Accepted 2026-12-07; formerly
   in-process `huggingface_hub` 1.33.0).
7. **Embedders (ADR-020 Accepted 2026-12-01):** **no default model** — suggested catalog + free ID from
   HuggingFace sanitized to models with embedding tags; `test-embed` gate; `--skip-model`
   continues to map to `degraded` with `fix_hint` at runtime. Honest progress: `%` **only** with a
   real total obtained from the `dry_run`; otherwise, byte/entry counters with no percentage.

#### V↔Stages table (19 screens; Amendment 2026-12-07, Accepted 2026-12-07)

| V | Screen | Triggering action | Stage(s) (I1–I5…) | Visible result | Cancellation path |
| --- | --- | --- | --- | --- | --- |
| V-01 | Main menu (not installed) | `uvx tepochcalli` | none (reads state) | only 🔵 Install enabled; 🟢🟣🔴 blocked with reason | Ctrl+C → exit 41 |
| V-02 | Menu (old version) | startup with a prior installation | none | 🟢 Update enabled with the wizard's version; 🔵 blocked | Ctrl+C → exit 41 |
| V-03 | Menu (current version) | startup | none | 🔵🟢 blocked with reason; 🟣🔴 enabled | Ctrl+C → exit 41 |
| V-04 | Menu (future version) | startup | none | exact command to refresh `uvx`; 🔵 blocked; 🟢 not blocked (allows downgrading) | Ctrl+C → exit 41 |
| V-05 | Confirmation | every action that writes (🔵🟢🔴, 🟣 change or delete model) | network preflight before the first write (no network ⇒ exit 20-22) | summary of changes; "No" returns to the menu | "No" → menu; Ctrl+C → exit 41 with no rollback |
| V-06 | Update in progress | "Yes" in V-05 (🟢) | U1–U5 with V-19 as the gate of U4/U5: U1 backup `.tepochcalli-backup-<UTC>/` + `tepochcalli.toml`/`opencode.json`; scope = only the 3 managed entries, `MODEL_DIR` intact (D-017; historical: ADR-022 atomic staging over 5 paths) | bar + stopwatch + trail (D-018) | Ctrl+C → V-18 (P2: keeps the model) |
| V-07 | 🟣 Change Embedder | choosing 🟣 | none (read in `rag_status` form) | model, weight, HF ID, execution, RAM/VRAM/CPU, Recommendable ✅/⚠️/⛔ | Cancel → menu; Ctrl+C → exit 41 |
| V-08 | Change execution | "Change execution mode" in V-07 (requires a local model) | none: persists `[embedding].device` in `.tepochcalli/tepochcalli.toml` — touches neither payload nor venv nor `MODEL_DIR` (same model and dims: the index stays valid) | persisted CPU/CUDA choice | Cancel → V-07; Ctrl+C → exit 41 |
| V-09 | Delete model in progress | "Yes" in V-05 after "Delete Local Model" | D1 List models (badge `delete`) → D2 Delete model → D3 Clear config | deletes the `MODEL_DIR` snapshot; clears the TOML variables; embedder left `degraded` with `fix_hint` | Ctrl+C → V-18 |
| V-10 | Change model (CPU/CUDA/API Key) | "Change Model" in V-07 | none (embedder sub-selection: inputs of C2/C3 or I2/I3) | three-way selector, blocks with reason | Cancel → menu; Ctrl+C → exit 41 |
| V-11 | HuggingFace model ID | choosing CPU/CUDA in V-10 (🟣) or in V-14 (🔵) | captures the input of C2 (🟣) / I2 (🔵) | sanitized one-line input: only IDs with embedding tags on HF | Cancel → menu; Ctrl+C → exit 41 |
| V-12 | API key | choosing API Key in V-10 (🟣) or in V-14 (🔵) | captures the input of C3 (🟣) / I3 (🔵) | model ID + secret (hidden input); key to the toml with `600` | Cancel → menu; Ctrl+C → exit 41 |
| V-13 | Model download in progress | "Yes" in V-05 (🟣 change model) | C1 List models (badge `update`/`install`) → C2 Download model (`hf download` to HEAD or new id, accumulation with no auto-GC) → C3 Write config; **re-index is NOT the wizard's** (D-019) | `%` only with a real `--dry-run` total; speed; trail | Ctrl+C → V-18 (`killpg` cuts the download; P2: purges only partials) |
| V-14 | Install — hardware and execution | choosing 🔵 | none (prepares I2/I3) | listing of payload files + detected RAM/VRAM/CPU | Cancel → menu; Ctrl+C → exit 41 |
| V-15 | Install in progress | "Yes" in V-05 (🔵) | **I1–I3 and I5 here; I4 after V-19** — I1 Copy workspace (merge, F8-merge of `mcp.servers` inside) → I2 Download model → I3 Write config → I4 Create venv → I5 Install dependencies (`test-embed` gate + `index-meta.json` with `revision` + verification close I5) | per-stage progress + stopwatch + trail | Ctrl+C → V-18 (P2: keeps the complete snapshot) |
| V-16 | Remove in progress | "Yes" in V-05 (🔴) | R1 List models (badge `delete`) → R2 Remove harness → R3 Remove models (`MODEL_DIR`) → R4 Remove runtime (`.tepochcalli/`) | deletes `.opencode/`, `.tepochcalli/`, `opencode.json` and `MODEL_DIR`; leaves `AGENTS.md` and `00-resources/` | Ctrl+C → V-18 (P6: no restore, staging remains; menu offers `Finish removal`) |
| V-17 | Final summary | end of any action | none | modified files + "Thanks for using Tepochcalli"; on 🟣 warns "index stale until `index_refresh`" and lists `MODEL_DIR` (name, directory, GB weight); on 🟢 names the backup; "Exit / Go to menu" | — (operation already closed) |
| V-18 | Cancellation rollback | Esc/Ctrl+C or "No" in V-06/V-09/V-13/V-15/V-16/V-19 | discards the operation staging (ADR-022); **keeps the model snapshot** (P2) | "no remnants" and ≤15 s only if it completes, delay explained in the trail | warning before compensating + forced exit possible; on finishing → menu |
| V-19 | Dependency management | "Yes" in V-05 (🔵/🟢), after I3/U3 | gate of I4 `Create venv` / U4 `Update venv` | listing of dependencies to download; warning that the `.venv` stays in `.tepochcalli/`; "No" or Esc ⇒ V-18 keeping the model (P2); no TTY ⇒ implicit yes with WARN (P3) | "No"/Esc/Ctrl+C → V-18 |

#### Navigation by action

##### 🔵 Install

```mermaid
flowchart LR
    M["Menu V-01 (not installed)"] --> V14["V-14 — hardware and execution"]
    V14 --> V11["V-11 — HF model ID"]
    V14 --> V12["V-12 — API key"]
    V11 --> V05["V-05 — confirmation"]
    V12 --> V05
    V05 -->|"Yes"| V15["V-15 — I1→I3, resumes at I4"]
    V15 -->|"after I3"| V19["V-19 — dependency gate"]
    V19 -->|"Yes · I4-I5"| V15
    V19 -->|"No or Esc"| V18["V-18 — warns and allows forced exit"]
    V05 -->|"No"| M
    V15 --> V17["V-17 — summary"]
    V15 -->|"Ctrl+C midway"| V18
    V18 --> M
```

##### 🟢 Update

```mermaid
flowchart LR
    M["Menu V-02 to V-04"] --> V05["V-05 — confirmation"]
    V05 -->|"Yes"| V06["V-06 — Update U1→U3, resumes at U4"]
    V06 -->|"after U3"| V19["V-19 — dependency gate"]
    V19 -->|"Yes · U4-U5"| V06
    V19 -->|"No or Esc"| V18["V-18 — warns and allows forced exit"]
    V05 -->|"No"| M
    V06 --> V17["V-17 — summary"]
    V06 -->|"Ctrl+C midway"| V18
    V18 --> M
```

##### 🔴 Remove

```mermaid
flowchart LR
    M["Menu (installed)"] --> V05["V-05 — confirmation"]
    V05 -->|"Yes"| V16["V-16 — Remove (R1→R4)"]
    V05 -->|"No"| M
    V16 --> V17["V-17 — summary"]
    V16 -->|"Ctrl+C midway"| V18["V-18 — warns and allows forced exit"]
    V18 --> M
```

##### 🟣 Change Embedder — change model

```mermaid
flowchart LR
    M["Menu"] --> V07["V-07 — Change Embedder"]
    V07 --> V10["V-10 — CPU, CUDA or API Key"]
    V10 --> V11["V-11 — HF model ID"]
    V10 --> V12["V-12 — API key"]
    V11 --> V05["V-05 — confirmation"]
    V12 --> V05
    V05 -->|"Yes"| V13["V-13 — C1→C3, download with no re-index"]
    V05 -->|"No"| M
    V13 --> V17["V-17 — summary"]
    V13 -->|"Ctrl+C midway"| V18["V-18 — warns and allows forced exit"]
    V18 --> M
```

##### 🟣 Change Embedder — delete model

```mermaid
flowchart LR
    M["Menu"] --> V07["V-07 — Change Embedder"]
    V07 -->|"Delete Local Model"| V05["V-05 — confirmation"]
    V05 -->|"Yes"| V09["V-09 — deletion (D1→D3)"]
    V05 -->|"No"| M
    V09 --> V17["V-17 — summary"]
    V09 -->|"Ctrl+C midway"| V18["V-18 — warns and allows forced exit"]
    V18 --> M
```

##### 🟣 Change Embedder — change execution (no payload/venv stages)

```mermaid
flowchart LR
    M["Menu"] --> V07["V-07 — Change Embedder"]
    V07 -->|"Change execution mode"| V08["V-08 — CPU or CUDA (device only)"]
    V08 -->|"persists toml, no re-index"| V17["V-17 — summary"]
    V08 -->|"Cancel"| M
```

##### Rollback (V-18)

```mermaid
flowchart LR
    E["V-06, V-09, V-13, V-15, V-16 or \"No\" in V-19"] -->|"Esc/Ctrl+C midway through a stage"| V18["V-18 — discards the staging (ADR-022), keeps the model snapshot (P2)"]
    V18 -->|"if it completes: no staging remnants, ≤15 s"| M["Menu V-01 to V-04 (original state)"]
```

> In Remove (V-16) there is no restore: cancellation leaves the staging and the menu offers
> `Finish removal` (P6).

#### F1-F8 phases and their compensation point (historical — F1–F8 retired from the live nomenclature on 2026-12-07; current contract: stages I/U/C/D/R in [wizard-etapas-instalacion.md](backlog/wizard-etapas-instalacion.md) §6)

```mermaid
flowchart TD
    F1["F1 prereqs — OS/arch, RAM, disk"] --> F2["F2 destination — vault directory (never deletes)"]
    F2 --> F3["F3 payload — embedded in the wheel, merge with no overwrite"]
    F3 --> F4["F4 uv — verified, executed from state_dir()"]
    F4 --> F5["F5 venv — uv venv + uv sync --frozen"]
    F5 --> F6["F6 embedder — local model or API key"]
    F6 --> F7["F7 index-meta — no indexing; the harness indexes with index_refresh"]
    F7 --> F8["F8 MCP merge + structural verification (no Python)"]
    F1 -.->|"abort here: exit 41, zero writes"| C0["no compensation needed"]
    F2 -.->|"abort here: exit 41, zero writes"| C0
    F3 -.->|"compensates: undoes copied payload and .install-intent"| RB["V-18 rollback with warning and forced exit"]
    F4 -.->|"compensates: removes .tepochcalli/bin"| RB
    F5 -.->|"compensates: removes .tepochcalli/venv"| RB
    F6 -.->|"compensates: removes models and the toml key (600)"| RB
    F7 -.->|"compensates: removes index-meta.json and its .tmp"| RB
    F8 -.->|"compensates: restores opencode.json (staging, no .bak)"| RB
```

## 6. Journey (e) — failure and recovery

1. Network drop during phase 5 (venv sync): the wizard detects the failure, **compensated rollback**
   (`rm -rf .tepochcalli/venv/`), panel on stderr with: failed phase, cause, retry
   command (`uvx tepochcalli install --resume`) and log path — today **leveled log
   `run-<pid>.log` in `state_dir()` + on-screen trail (D-018, Accepted 2026-12-07)**; historical:
   `install-<ts>.log` in `$XDG_STATE_HOME/tepochcalli/` (or `%LOCALAPPDATA%` on Windows),
   **never** inside the vault; exit codes by ranges (10-19 prereqs, 20-29
   network — `E_OFFLINE_NO_CACHE` = exit 21 —, 30-39 validation, 40+ internal).
   The API key of exit 4 never appears in the log, panel or `opencode.json`.
2. The user restores the network → `--resume` resumes from the correct phase (artifacts +
   `.tepochcalli/.install-state` marker), without re-downloading what is already valid → completes.
   `--offline` with no cache ⇒ clean failure `E_OFFLINE_NO_CACHE` **before** touching the vault.
3. Phase 8 failure (opencode.json merge): it reverts from `.bak` byte by byte; the already-installed vault is
   usable with no MCP until retrying. The compensation of the model stage (historical F6; today
   I2/C2) falls to **exit 5**
   (COMPLETE degraded installation), not to "failed installation".
4. The user manually deletes the runtime or `uvx tepochcalli remove --vault <path>` (deprecated aliases
   `uninstall`/`desinstall`) → `.tepochcalli/` deleted (runtime: `venv/`, `bin/`, `db/`,
   `models/`, `tepochcalli.toml`); notes, payload and `opencode.json` intact — `00-resources/`
   is never deleted. Under the `uvx` channel (ADR-014) there is no binary in PATH to remove: the `uv`
   cache is purged (removal via `cargo uninstall` belonged to the inherited ADR-013 channel).
5. Corrupt index or model change: `index_refresh()` (MCP tool) rebuilds
   with the current model; `E_MODEL_MISMATCH` explains the
   model-vs-index dims mismatch.
6. **No network when installing, updating or changing the embedder (2026-11-20, H6/H7/H9):** the user
   chooses 🔵/🟢/🟣 and, **before anything is written**, sees a typed error with the reason and the
   corrective action (connect to the network and retry). They return to the menu with the vault **identical**: with no
   half `.tepochcalli/`, no new `.bak`, no partial model. There is no "continue
   degraded" option at this point; the `rag_status` `degraded` is runtime-only.
7. **The user cancels (Ctrl+C):** the frozen rule (journey v2, §5) governs. At a **prompt**
   (menu, V-05 confirmation, V-07/V-10/V-14 selection) Ctrl+C aborts with **exit 41**
   (`UserAborted`) **with no rollback** — nothing has been written yet. During a **phase that writes
   or downloads** (V-06/V-13/V-15, or V-16), the wizard propagates the signal, stops the child work
   (`libc`/`signal-hook` keep SIGINT + `killpg`) and **discards the atomic staging**
   ([ADR-022](adr/adr-022-instalacion-staging-atomico.md)); if the compensation completes, it verifies
   that no remnants or half model remain in
   `.tepochcalli/models/`. The **rollback (V-18) warns before compensating and allows forced
   exit** (second SIGINT/Esc, `EXIT=130`; it may leave remnants); "no remnants" and a ≤15 s target
   apply only if it completes; if it takes longer, the log explains why. Cancellation message, not
   success message: the whole operation is cancelled.
   Notes, PDFs, `.obsidian/` and their configuration stay intact. Formerly the TUI button acted as the
   trigger; today Ctrl+C on the console does.

Master rule of journeys e): **no failure loses user data** — only derived/installable artifacts
are undone. See the phases diagram in
[../specs/spec-installer-wizard.md](../specs/spec-installer-wizard.md).

## 7. Journey (f) — "I chose the wrong model" — change with no reinstall (historical: D8.4/ADR-008)

Typical symptoms: slow index or memory peaks on a 4 GB host (the `BAAI/bge-m3`
`not recommended` badge was ignored), or simply "I changed my mind" after installation.

> **SUPERSEDED (Amendment 2026-12-07, ADR-023/ADR-024 Accepted 2026-12-07 — D-015/D-019).** Historical flow
> (D8.4/ADR-008, Accepted 2026-10-21): `tepochcalli config embedder` showed the state (in
> `rag_status` form) and the D7.1 menu with D8.1 transparency/D8.2 badges; the swap downloaded, passed the
> `test-embed` gate (measured peak RSS, D25) and **re-indexed inside the wizard** with the old
> index servable ("swap=full"), atomically switched `config.model` and **auto-GC'd** the
> old model (`--keep-previous` disabled it); failure ⇒ rollback with zero state change.
> Below, the current flow: no re-index or GC inside the wizard.

**Current flow (Change Embedder 2026-12-07; routes V-07 → V-10 → V-11/12 → V-05 → V-13 → V-17,
or re-entry via `uvx tepochcalli config embedder`):**

1. 🟣 Change Embedder: V-07 shows the state (model, weight, ID, execution, RAM/VRAM/CPU with
   badge `Recommendable ✅/⚠️/⛔`) → "Change Model" → V-10 → V-11 (HF ID) or V-12 (API) → V-05.
2. V-13 renders **C1 `List models`** (all of `MODEL_DIR`; the target carries badge `update` if it exists
   or `install` if not; HEAD via `hf models info`) → **C2 `Download model`**
   (`uvx --from "huggingface_hub==2.7.0" hf download` to HEAD or to the new id; models
   **accumulate** — no auto-GC, D-015) → **C3 `Write config`** (`.tepochcalli/tepochcalli.toml`).
3. V-17: warning **"index stale until `index_refresh`"** and listing of `MODEL_DIR` (name,
   directory, GB weight). Re-index belongs to the harness (b10/D-019); `--keep-previous` stops
   being needed. Returning to a previous model = edit the TOML or repeat Change.
4. Deleting a model is its own route: **V-07 → V-05 → V-09** with **D1 `List models` (badge `delete`) →
   D2 `Delete model` → D3 `Clear config`**; V-17 names the deleted one and its location and lists what
   remains (`Delete model` and Remove are the only deletion routes, D-015).

Hygiene variant (future, does not exist in v1): `uvx tepochcalli models list` /
`uvx tepochcalli models prune` to inventory and clean orphan model caches
after several model changes.

## 8. Vault navigation map (quick reference for the user)

Ownership zones (D9.1, specs/spec-vault-structure.md): agent trays = read/extract/delete OK, **do not deposit or edit**; personal library = your folders (not indexed in v1).

```text
00-resources/       → # USER ENTRY — put here everything consultable (sole indexable source; free sublevels)
01-tasks/           → # agent tray (Nezahualcóyotl: /rubric, /synthesize) — do not deposit/edit; read/extract/delete OK
01-tasks/research/  → # agent tray (Pochteca: /research) — evidence with frontmatter {agent, timestamp, sources, method}
02-drafts/          → # agent tray (Tlacuilo: /draft, /update) — do not deposit/edit; read/extract/delete OK
03-citations/       → # agent tray (Chilam: /cite) — do not deposit/edit; read/extract/delete OK
04-review/          → # agent tray (Chilam: /validate, /review) — quality reports and peer review
05-outputs/         → # agent tray (Tlacuilo: /transform) — CSV/Excel, notebooks, presentations, mind maps
10+ / 20+ / 30+     → # user's personal library — organize extracted results; NOT indexed in v1 (copy to 00-resources/ to search it)
.opencode/          → # harness agents/commands/skills (do not touch without a plan)
.tepochcalli/       → # RAG runtime (deletable/uninstallable, see SECURITY/TRD)
opencode.json       → # harness config (the wizard manages only mcp.servers)
```
