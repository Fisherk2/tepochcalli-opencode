# Installation wizard: target flow (2026-11-18) — US-H5…US-H11

> Index and sources: [docs/BACKLOG.md](../BACKLOG.md). Canonical table of these stories:
> §2 in [historias-base.md](historias-base.md). US-H5…US-H11 rows with `deferred` status.
>
> **Replaced in the interface (2026-12-01):** the full-screen TUI of this block (D-006) was
> replaced by the console CLI wizard: screens V-01…V-18 and formal stories
> US-V01…US-V18 in [wizard-cli-flujo-consola.md](wizard-cli-flujo-consola.md), with
> D-011/D-012/D-013 in [decisiones.md](decisiones.md) and ADR-019/020/021 **Proposed**
> (2026-12-01). The block is NOT deleted: it preserves the source requirement and remains in force in what does not
> concern the interface (`uvx` channel D-005, canonical version D-007, Update/Remove scope D-008,
> offline resilience D-009), adapted to the console keyboard (Esc / Ctrl+C instead of
> buttons).

## Installation wizard: target flow (2026-11-18)

Target state of the installation wizard (`tepochcalli`), documented as TARGET — not as current code. The channel, interface and scope decisions that follow are requirements of these stories and remain pending formalization: they are neither implemented nor approved here.

- **Single `uvx` channel (Fisherk2 decision, 2026-11-18):** the installer is published on PyPI as a Python package that bundles the Rust binary as a script (maturin `bindings = "bin"` pattern). The user runs `uvx tepochcalli` and the wizard opens directly: no project binary on PATH and no runtime downloads. The wheel remains in the uv cache until it is cleaned. `cargo binstall` / cargo-dist are retired as the recommended channel. The refresh command to show in the TUI is `uvx --refresh tepochcalli` (alternative `uvx tepochcalli@latest`). Inspiration: Codice uses `bunx @fisherk2-dev/codice` and `bunx --fresh @fisherk2-dev/codice`.
- **Future ADR-014 (dependency, NOT created here):** this flow requires an ADR-014 that supersedes the ADR-013 channel (which rejected uv/PyPI) and the ADR-003 backend (cargo-dist), plus an amendment to `specs/spec-installer-wizard.md`. It is written down as a pending requirement, not as an approved decision.
- **Full-screen TUI (dependency):** real buttons with disabled states (e.g. `ratatui`) replace the current line-based `dialoguer` (D23). Every block is shown as a disabled button with a visible reason. Requires a future spec/ADR amendment (not done in this batch).
- **Version:** the installed version is detected by reading `.tepochcalli/pyproject.toml`; the wizard version is that of the published package/release (managed by `uvx`). Semver comparison. Today they diverge (`Cargo.toml = 0.1.0-beta.1` versus `pyproject.toml = 0.1.0`): they must be aligned before implementing.
- **Target scope of `Update` / `Desinstall`:** `Update` overwrites `.opencode/`, `.tepochcalli/`, `.gitignore`, `opencode.json` and `AGENTS.md`; `Desinstall` removes `.opencode/`, `.tepochcalli/` and `opencode.json`. This extends the scope versus the current code (F3 does not overwrite; uninstall today only `.tepochcalli/`) and requires a future amendment.

## US-H5 — Wizard start: version, state and navigation

As a user I want the wizard to show me the version it manages, the state of my installation and my available options before acting.

- Show the latest available version and that the wizard is managing that version.
- Detect the installed version in `.tepochcalli/pyproject.toml`; detect how the embedder is installed — external API key or local model in `.tepochcalli/models/` — and show it in the TUI.
- If NOT installed: message that the directory is ready to install; disabled buttons 🟢Update, 🟣Change Embedder and 🔴Desinstall; the only available one 🔵Install.
- If ALREADY installed, compare installed vs wizard (latest release):
  - equal ⇒ disabled 🟢Update and 🔵Install;
  - installed < wizard ⇒ disabled 🔵Install;
  - installed > wizard ⇒ **all buttons disabled except 🟠Exit**, with a message telling the user to refresh the `uvx` command cache to get the latest version and the exact command to copy in the TUI: `uvx --refresh tepochcalli`.
- Show contact info and repository link <https://github.com/Fisherk2/tepochcalli-opencode> and the email `dev@fisherk2.com` to report bugs/issues.
- Every block is presented as a disabled button with a visible reason (full-screen TUI; see spec/ADR dependencies in the preamble).

## US-H6 — 🔵 Install

As a user I want to cleanly install the payload in my target Obsidian workspace.

- After confirming the target directory, go through the embedding model installation phase with the already established options (see H9), applying the requirements extraction, hardware detection and H9 warning before continuing. If an API key is chosen, the key corresponds to the provider's preset endpoint that LiteLLM derives from the `model` prefix; the TOML has no endpoint field.
- Confirmation message of what is installed and where, including the `.tepochcalli/` runtime with the `cocoindex` engine and the `markitdown` converter.
- Download and installation progress bar.

**Edge case 2026-11-20 (ADR-016, decision §4 D-009):**

- **R-offline-1 (preflight):** Before writing any file, the wizard checks the minimum connectivity the operation needs. If there is no network, it cancels the operation with rollback and leaves the user's workspace exactly as it was; it shows a typed error with reason and corrective action. There is no degraded mode or partial installation at installation time.
- **R-offline-2 (in-progress cancellation):** During the model download, the user can cancel at any time from the TUI and with Ctrl+C. Cancellation stops the download, removes partial artifacts and compensates every change already applied (rollback), cancelling the full installation. No half-finished model remains in `.tepochcalli/models/`.
- **R-offline-3 (integrity):** Rollback **discards the atomic staging** of the operation (`.tepochcalli-staging/`; no journal or backup) and leaves the destination intact ([ADR-022](../adr/adr-022-instalacion-staging-atomico.md), Accepted 2026-12-04; the original backup + journal mechanism is preserved as history in [ADR-016](../adr/adr-016-resiliencia-offline-y-rollback.md) §Amendment 2026-12-04). Notes, PDFs, `.obsidian/` and the user's own configuration are never touched. After rollback it is verified that no remnants remain.

## US-H7 — 🟢 Update

As a user I want to update a workspace that already has an older version.

- Overwrite `.opencode/` and `.tepochcalli/`; warn that `.gitignore`, `opencode.json` and `AGENTS.md` will also be overwritten and that the user must back them up if needed.
- Show the target directory; after confirming, update with a progress bar.
- Target scope (extends the current code: F3 does not overwrite) — requires a future amendment (see preamble).

**Edge case 2026-11-20 (ADR-016, decision §4 D-009):**

- **R-offline-1 (preflight):** Before writing any file, the wizard checks the minimum connectivity the operation needs. If there is no network, it cancels the operation with rollback and leaves the user's workspace exactly as it was; it shows a typed error with reason and corrective action. There is no degraded mode or partial installation at installation time.
- **R-offline-2 (in-progress cancellation):** During the model download, the user can cancel at any time from the TUI and with Ctrl+C. Cancellation stops the download, removes partial artifacts and compensates every change already applied (rollback), cancelling the full installation. No half-finished model remains in `.tepochcalli/models/`.
- **R-offline-3 (integrity):** Rollback **discards the atomic staging** of the operation (`.tepochcalli-staging/`; no journal or backup) and leaves the destination intact ([ADR-022](../adr/adr-022-instalacion-staging-atomico.md), Accepted 2026-12-04; the original backup + journal mechanism is preserved as history in [ADR-016](../adr/adr-016-resiliencia-offline-y-rollback.md) §Amendment 2026-12-04). Notes, PDFs, `.obsidian/` and the user's own configuration are never touched. After rollback it is verified that no remnants remain.

## US-H8 — 🔴 Desinstall

As a user I want to clean the workspace by removing only the installer's artifacts.

- Remove `.opencode/`, `.tepochcalli/` and `opencode.json` — nothing else.
- Warn before continuing and show the target directory; after confirming, uninstall with a progress bar.
- Target scope (today uninstall only `.tepochcalli/`) — requires a future amendment (see preamble).

## US-H9 — 🟣 Change Embedder

As a user I want to reinstall or change the embedder model without reinstalling the workspace.

- When choosing a local model, the wizard catalog (`presets.toml`, D7.2) **presents rows with no preselection** (correction 2026-12-02, [ADR-020](../adr/adr-020-catalogo-embedders-sin-default.md)): example IDs such as `paraphrase-multilingual-MiniLM-L12-v2` (~470MB) or `BAAI/bge-m3` (~2300MB, GPU recommended), with no default mark. The user types an HF ID or chooses an API; the catalog is data and can be extended without touching the UI.
- Also offer a free HuggingFace ID option: the user enters the ID of the embedder model to download into `.tepochcalli/models/`. The wizard estimates the weight via the API and applies the already established `test-embed` gatekeeper (test-phrase download, response validation, dimensions and name; rejection of non-embedding models), with an optional `HF_TOKEN` field for gated models.
- The external API branch remains available: API key for the provider's preset endpoint (no local download). No endpoint is requested or written: LiteLLM derives the provider and its default endpoint from the `model` prefix (e.g. `openai/` → `https://api.openai.com/v1`). `env_name_api_key` is the NAME of the environment variable and `api_key` the literal key; the loader blocks URLs inside `model` as an anti-exfiltration measure. A custom endpoint (Ollama/vLLM/proxy) is declared as a LiteLLM environment variable in `opencode.json`, outside the TOML and the wizard.
- Extract and show, BEFORE the user chooses, the requirements of each local option: 💾 disk in MB, 🧠 required RAM and 🎮 GPU state. Each figure is labelled with its provenance — `declarado` (catalog `presets.toml`), `estimado` (public HuggingFace API for free IDs) or `medido` (peak RAM sampled by the `test-embed` gatekeeper when exercising the model) — so as not to present an estimate as a promise.
- For a free HuggingFace ID, the pre-download estimate queries the model API (parameters, blob size, `gated` field and embedding tags) and computes resident RAM as parameters × 4 bytes × 1,3 (fp32). If the API does not respond, `sin dato` is shown without failing the installation.
- Detect the device hardware: total RAM and free disk, and GPU presence by optional probe (`nvidia-smi`/`rocm-smi`; silent absence = no GPU). With that, a badge per option is computed: `recomendado` (fits with ≥50% margin), `viable` (fits with a low margin) or `no recomendado` (exceeds the available RAM or requires a GPU and there is none). If probing fails, only the declared values are shown, with no verdict, and the installation continues.
- After detecting the hardware and before the summary, offer the explicit choice of inference device for local models: `cpu` (preselected) or `cuda`/`cuda:N` when the probe has detected a GPU. The choice is written to `[embedding].device` of `tepochcalli.toml` and applies both to indexing and to searches, which share the same embedder.
- GPU detection does NOT select the device automatically: the GPU option is presented disabled with the reason `GPU no detectada` when the probe does not find it (runtime auto-selection is rejected in spec-embeddings because of index non-determinism). If the user forces it and the device is unavailable, a warning is issued with `medido` provenance, never a block; the effective failure would occur when loading the model, not when configuring.
- The device change is also offered in the `uvx tepochcalli config embedder` re-entry, preserving the existing value as preselection so as not to overwrite a manual choice. Dependency: this step extends the current contract (the `Preset` catalog has no `device` field, the wizard does not ask and the re-entry today writes `device = "cpu"`), so it requires an amendment to `specs/spec-embeddings.md` and a new ADR, without reopening the already rejected automatic auto-selection decision.
- A `no recomendado` badge is a WARNING, never a block: before continuing the user is informed and invited to choose a model more appropriate for their hardware; if they accept the risk, they can confirm the installation of the chosen model. The prior summary includes the memory/disk figures and the resulting badge (D8.1-D8.3).
- Summary of the chosen options before applying.
- Installation/reinstallation with a progress bar.

**Edge case 2026-11-20 (ADR-016, decision §4 D-009):**

- **R-offline-1 (preflight):** Before writing any file, the wizard checks the minimum connectivity the operation needs. If there is no network, it cancels the operation with rollback and leaves the user's workspace exactly as it was; it shows a typed error with reason and corrective action. There is no degraded mode or partial installation at installation time.
- **R-offline-2 (in-progress cancellation):** During the model download, the user can cancel at any time from the TUI and with Ctrl+C. Cancellation stops the download, removes partial artifacts and compensates every change already applied (rollback), cancelling the full installation. No half-finished model remains in `.tepochcalli/models/`.
- **R-offline-3 (integrity):** Rollback **discards the atomic staging** of the operation (`.tepochcalli-staging/`; no journal or backup) and leaves the destination intact ([ADR-022](../adr/adr-022-instalacion-staging-atomico.md), Accepted 2026-12-04; the original backup + journal mechanism is preserved as history in [ADR-016](../adr/adr-016-resiliencia-offline-y-rollback.md) §Amendment 2026-12-04). Notes, PDFs, `.obsidian/` and the user's own configuration are never touched. After rollback it is verified that no remnants remain.
- **R-offline-4 (critical distinction):** The **runtime** degraded mode (ADR-007 / `rag_status`) does not change: in installation/embedder change, **no network = cancellation, not degradation**. The current text of this US-H9 “If the API does not respond, `sin dato` is shown without failing the installation” applies **only to the prior requirements estimate**, not to the real download: if the estimation API fails, `sin dato` is shown and the flow continues, but if there is no network during the real download the operation is cancelled with rollback (R-offline-1).

## US-H10 — 🟠 Exit

As a user I want to leave the wizard without any change being made.

- Leave the wizard with nothing else; nothing in the workspace is materialized or modified.

## US-H11 — Close

As a user I want the installer to close in a confirmed and friendly way after the operation.

- After any option except 🟠Exit, close the installer after user confirmation by pressing any key.
- Thanks to Tepochcalli in the closing message.
