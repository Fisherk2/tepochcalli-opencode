# CLI Wizard — console flow (2026-12-01)

> Index and sources: [docs/BACKLOG.md](../BACKLOG.md) · visual norm:
> [wizard-cli-vistas.md](wizard-cli-vistas.md). Stories derived from the owner's paste
> of 2026-12-01 (screens **V-01…V-18** + `**Workflow**` block).
> Replaces **in the interface** the target TUI flow of
> [wizard-flujo-destino.md](wizard-flujo-destino.md): D-011 replaces D-006; the non-interface
> decisions (D-005 `uvx` channel, D-007 version, D-008 scope, D-009 resilience) survive and
> adapt to the console keyboard. New decisions:
> [decisiones.md](decisiones.md) D-011/D-012/D-013, with ADR-019/ADR-020/ADR-021 in
> `docs/adr/` **Accepted 2026-12-01** (FTR granted by the owner on 2026-12-01).
> Status of the US-V: `accepted` as an owner requirement of 2026-12-01; implementation remains
> gated by those ADRs; the dependencies are already approved (§Dependencies). Clarifications of
> 2026-12-02 (V-05/V-18) in [ADR-019](../adr/adr-019-asistente-cli-consola.md) §Amendment 2026-12-02.
>
> **Aligned to [wizard-cli-vistas.md](wizard-cli-vistas.md) (2026-12-07, visual norm per D-020):**
> V-19 included; per-operation stages per ADR-023/ADR-024 (**Accepted 2026-12-07**); the owner's
> 2026-12-01 snapshot was **DELETED** by owner order (Q7) — references to the file are retired.

## Cross-cutting rules of the console flow (owner requirement 2026-12-01)

They apply to the 19 screens (V-01…V-19); the per-screen sections do not repeat them.

* **Interface:** inline-prompt CLI wizard with `dialoguer 0.12` + `indicatif` (D-011).
  Screens as **sequential blocks with cleanup between screens**: each V-* transition
  clears the previous one in the same terminal (`\x1b[H\x1b[2J\x1b[3J`), with no alternate-screen or
  key wait; no-op on pipe or with `NO_COLOR`. It repeals the “natural scroll / no Clear” of the
  original derived flow by owner order of **2026-12-04**
  ([ADR-019](../adr/adr-019-asistente-cli-consola.md) §Amendment 2026-12-04 (Accepted));
  implemented in commits `df0a502`…`198a3f8` of `fix/tui-issues`.
* **Language:** everything visible to the user (screens, menus, prompts, progress, errors and `--help`)
  is written in **English**; the repo documentation remains in Spanish and the Spanish quotes of
  this document are a gloss of the requirement, not UI literals
  ([ADR-019](../adr/adr-019-asistente-cli-consola.md) §Amendment 2026-12-04 (2)).
* **Keyboard:** ↑/↓/Tab move the selector (`->`), Enter chooses; Esc = cancel/exit depending on the
  screen: in menus and inputs ⇒ return to the main menu **without cancelling the installation** (in text
  boxes, 2026-12-04); in operation views (V-06/V-09/V-13/V-15/V-16) ⇒ cancel towards
  rollback V-18. **V-19 (Accepted 2026-12-07):** Esc ⇒ cancel towards V-18 (not to the menu), per the
  notes of [wizard-cli-vistas.md](wizard-cli-vistas.md) and the graph below.
* **Ctrl+C:** at an open prompt —including the V-05 confirmation— ⇒ aborts with **exit 41** and no
  rollback; during a phase that writes or downloads ⇒ it triggers rollback V-18, which **warns before
  compensating** and admits **forced exit** by a second SIGINT/Esc (`EXIT=130`, may leave remnants;
  owner decision 2026-12-02, [ADR-019](../adr/adr-019-asistente-cli-consola.md) §Amendment
  2026-12-02).
* **Common header:** `Tepochcalli <wizard version> · Installed version <version of
  `.tepochcalli/pyproject.toml`> · embedder: <state>`. The installed version is read ONLY from the
  `pyproject.toml` inside `.tepochcalli/` (owner note V-02/V-03). `embedder:` shows
  model and execution mode (`cuda`/`cpu`/`api`) if configured; otherwise, the ⚠️ warning of the
  paste (“Not configured, select Change Embedder…”).
* **Common block:** ASCII separator under the header; key-help line;
  `📂 <absolute path of the target vault>`; footer with `⭐ https://github.com/Fisherk2/tepochcalli-opencode`
  and `✉️ dev@fisherk2.com` on every screen (requirement R-017: repository link and contact
  info, inherited from US-H5).
* **Visible blocks:** every unavailable option is shown **blocked with the reason visible**
  on the same line (H5 inheritance adapted to console: atomic line, not a disabled button).
* **Nomenclature:** `🔴 Remove` is the canonical menu term and subcommand; the aliases
  `uninstall`/`desinstall` remain **deprecated** and respond with a substitution warning.
  **Open (noted by the owner):** today's real subcommand in `cli/` is `uninstall`;
  `desinstall` was never a subcommand, only the H5 menu label.
* **Config and models:** `tepochcalli.toml` is generated at `.tepochcalli/tepochcalli.toml` — the
  `config/` directory disappears from the layout (D-013) — with the provider's `api_key` **in
  plaintext, `600` permissions, gitignored per file**; the downloaded model lives in
  `.tepochcalli/models/` (D-012/D-013). **Alignment 2026-12-07 (D-015, ADR-023 Accepted 2026-12-07):** the
  model destination is `MODEL_DIR` of `opencode.json` (block
  `mcp.servers["tepochcalli-rag"].environment`), default `.tepochcalli/models`.
* **Embedders with no default (D-012):** there is no preselected model; the user types the
  HuggingFace ID or chooses an API. The catalog **only suggests** (V-11); `presets.toml` stops imposing
  a default.
* **Download (D-012):** `huggingface_hub` 1.33.0 **in-process** (no `hf` subprocess), **no
  cross-process resume** (R-019): if the process dies, a new process resumes from the
  beginning. The % total comes from `dry_run=True` — never from the preset's `size_mb` (the full
  MiniLM repo is 4,62 GB versus ~470 MB of the weight, R-020).
  **(SUPERSEDED 2026-12-07:** download via subprocess `uvx --from "huggingface_hub==1.33.0" hf
  download` — ADR-023 (Accepted 2026-12-07); no resume, % from `--dry-run` and R-018/R-020 intact**)**

## User stories US-V01…US-V19 (console flow 2026-12-01; US-V19 Accepted 2026-12-07)

Same column scheme as US-H5…US-H11 in §2 of
[historias-base.md](historias-base.md).

| Story | Role | Capability | Benefit | Priority | Size | Status |
| --------- | ----- | ---------- | ---------- | ---------- | ------- | --------- |
| US-V01 | user | main menu with no installation detected | see only 🔵 Install operative and the rest blocked with a reason | high | M | accepted |
| US-V02 | user | main menu with an old installed version | see Update towards the wizard version and Remove of the installed one | high | S | accepted |
| US-V03 | user | main menu with the current version | see Update/Install blocked and manage embedder or Remove | high | S | accepted |
| US-V04 | user | main menu with a future version | refresh `uvx` or downgrade without Update being blocked | mid | M | accepted |
| US-V05 | user | confirmation with a summary of changes before running the task | decide informed; “No” returns to the menu touching nothing; exiting the prompt ⇒ 41 with no rollback and a byte-identical vault | high | M | accepted |
| US-V06 | user | view of Update in progress | follow %, speed, ETA and logs; Esc triggers rollback | high | M | accepted |
| US-V07 | user | Change Embedder screen with state and hardware | choose to change model, change execution or delete the local one | high | M | accepted |
| US-V08 | user | CPU/CUDA execution-mode change | move the local model to another device with no re-download | mid | S | accepted |
| US-V09 | user | local model deletion view | see what is deleted with progress; Esc triggers rollback | mid | S | accepted |
| US-V10 | user | change-model screen (CPU/CUDA/API Key) | reconfigure the embedder with no preselected default | high | S | accepted |
| US-V11 | user | HuggingFace model ID input filtered by tags | install only embedding models, with suggestions and their warnings | high | M | accepted |
| US-V12 | user | API input (OpenCode Go) with secret and key path | rotate the key knowing where it is stored | high | M | accepted |
| US-V13 | user | model download view | see % over the real total (`dry_run`); no cross-process resume | high | L | accepted |
| US-V14 | user | Install screen with files, hardware and embedder mode | install by choosing execution with no preselection | high | M | accepted |
| US-V15 | user | installation-in-progress view | follow the payload progress; Esc triggers rollback | high | L | accepted |
| US-V16 | user | Remove-in-progress view | see the exact list to delete with progress | mid | M | accepted |
| US-V17 | user | final summary with modified files | confirm the result and exit or return to the menu with no key wait | mid | S | accepted |
| US-V18 | user | rollback with warning and forced exit | recover the installation and the documents in ≤15 s if it completes, or explain it; forced exit may leave remnants | high | L | accepted |
| US-V19 | user | dependency gate before creating/updating the venv | decide informed; “No” ⇒ V-18 keeping the already-downloaded model (P2); with no TTY ⇒ implicit yes with WARN (P3) | high | S | **proposed 2026-12-07** |
| US-V20 | user | opt-in gate of the embedder before running `embed-check` | decide whether to pay for the test (up to 30 min by default); Skip ⇒ continues unverified and V-17 warns; with no TTY ⇒ omitted | high | S | **accepted 2026-12-10** |

## Acceptance criteria per screen

Each screen also meets the cross-cutting rules (header, separator, help, `📂`, footer).

### US-V01 — Main menu · no `.tepochcalli/`

* Header with `not installed · embedder: not configured` and line `✅ Directory ready to install`.
* Blocked with the reason “no installation yet”: 🟢 Update, 🟣 Change Embedder, 🔴 Remove;
  available 🔵 Install and 🟠 Exit.
* V-01…V-04 are **one same menu with four version states**, not four menus: the state is
  derived from the presence of `.tepochcalli/` and the semver comparison (D-007).
* Demoable: in a directory with no `.tepochcalli/` the menu renders in a single block, with
  prior cleanup of the screen per the 2026-12-04 amendment (no repaint inside the block).

### US-V02 — Main menu · old installed version

* Header with `Installed version <pyproject.toml>` lower than the wizard's; line
  `🔃 Directory ready to update to <wizard version>`.
* 🟢 Update available with the wizard's target version; 🔵 Install blocked; 🔴 Remove
  available labelled with the installed version.
* 🟣 Change Embedder shows the embedder state; with no model configured ⇒ ⚠️
  “No Embedder model”.

### US-V03 — Main menu · current version

* Installed version == wizard version ⇒ line `✔️ The directory has the latest installed
  version <version>`; 🟢 Update and 🔵 Install blocked; 🟣 Change Embedder and 🔴 Remove
  available.

### US-V04 — Main menu · future installed version

* Installed > wizard ⇒ header with ⚠️ on the wizard version and ❌ refresh message with
  the two exact commands of the paste: `uvx --refresh tepochcalli` or `uvx tepochcalli@latest`.
* **Update is NOT blocked** (owner requirement 2026-12-01): it remains available labelled with
  ⚠️ and the wizard version, to allow downgrading; 🔵 Install blocked.
  (It replaces the “all buttons disabled except Exit” of US-H5 in this state.)

### US-V05 — Confirmation

* Summary of the changes with the **list of files/directories that will be made/touched** by the
  operation in progress; question “Do you want [Action]?” with Yes/No.
* **No ⇒ return to the main menu writing nothing** (owner note); exiting V-05 does not
  compensate either: **exit 41, with no rollback and a byte-identical vault** (owner decision 2026-12-02). V-05
  confirms **before** running the task; embedder selection in `run_stages` is **V-10/V-11**,
  not V-05.
* Warning “⚠️ Back up your vault in case of file corruption”.
* Reused on five paths of the graph: Install (after V-11/12), change model (after V-11/12),
  delete model (from V-07), Update and Remove (from the menu).

### US-V06 — Update in progress

* List of files/directories that “will be replaced and updated”; bar with **%**,
  speed, **ETA**, elapsed timer from `00:00`, spinner and installer logs
  (`indicatif`).
* Scope inherited from D-008: overwrites `.opencode/`, `.tepochcalli/`, `.gitignore`,
  `opencode.json` and `AGENTS.md` with atomic staging (ADR-022; no journal or prior backup).
* Visible warning: “If you decide to cancel with ESC, the installer will enter rollback mode…”;
  Esc/Ctrl+C ⇒ V-18.
* **Stages (Amendment 2026-12-07, Accepted 2026-12-07 — ADR-023):** V-06 paints
  `U1 Backup configs → U2 Refresh managed config → U3 Copy payload → [V-19] → U4 Update venv →
  U5 Update dependencies`; U1 creates `.tepochcalli-backup-<UTC>/` at the vault root and the scope is
  only the 3 managed entries (D-017). Cancellation in U4/U5 or “No” at V-19 ⇒ V-18 **keeping the
  model snapshot** (P2).

### US-V07 — Change Embedder

* Current embedder state (“[is NOT configured/is configured]”) with: Model, Weight (MB),
  ID (HuggingFace), Execution (API/CUDA/CPU), total host RAM, GPU VRAM, host CPU and
  badge `Recommended ✅/⚠️/⛔` derived from the model weight and the hardware (H9 inheritance: figures
  labelled `declarado`/`estimado`/`medido`).
* Options: “Change Model - Local or API Key” (→ V-10), “Change execution mode - CUDA or
  CPU” (→ V-08), “Delete Local Model - `<name>`” (→ V-05), “Cancel” (→ menu).
* **Blocks with a visible reason:** “Change execution mode” and “Delete Local Model” are
  blocked if there is no locally configured model.
* Backup warning; Esc ⇒ menu.

### US-V08 — Change execution mode

* Shows the current mode (“configured as [CPU/CUDA]”) and the US-V07 state block.
* Options: CPU - Use processor · CUDA - Use GPU · Cancel (→ menu).
* It only rewrites `[embedding].device` of `.tepochcalli/tepochcalli.toml`; it does not download or
  re-index; flow V-07 → V-08 → V-17 (with no V-05: it deletes and downloads no files).
* CUDA with no GPU detected ⇒ blocked option with a reason (H9 inheritance; auto-selection remains
  rejected).

### US-V09 — Local model deletion in progress

* List of affected files/directories; %, speed, ETA, timer, spinner and logs bar;
  rollback warning on Esc (⇒ V-18).
* Destination: the model snapshot in `.tepochcalli/models/` and its reference in
  `.tepochcalli/tepochcalli.toml`; it never touches notes, PDFs or `.obsidian/` (R-offline-3).

### US-V10 — Change model · local or API

* Options: CPU - Use processor · CUDA - Use GPU · API Key - Use OpenAI's Embeddings API ·
  Cancel (→ menu). **With no preselected default** (D-012): no option comes chosen.
* Literal preserved from the paste “Use OpenAI's Embeddings API”; the requirement decided on
  2026-12-01 for the API branch is the OpenCode Go mode of US-V12 (noted in
  [decisiones.md](decisiones.md) D-012 as a detail to close in ADR-020).
* CPU/CUDA ⇒ V-11 (HF ID input); API Key ⇒ V-12.

### US-V11 — HuggingFace model ID input

* Single-line text prompt: “Enter the HuggingFace embedder model ID
  (recommended: ibm-granite/granite-embedding-311m-multilingual-r2)”; Accept/Cancel (Cancel ⇒
  menu; owner note 2026-12-02). The example is **only a suggestion in the prompt text**:
  it preselects no row, adds no new catalog entry and the user keeps typing the ID.
* The input is **sanitized/validated against the embedding tags** set by the owner:
  `other=embeddings`, `text-embeddings-inference`, `text-embeddings`, `embedding`.
  **Declared limit:** the tag filter **is not a security guard** — it is a UX
  requirement; functional validation continues with the `test-embed` gate (H9 inheritance, ADR-020 Accepted 2026-12-01).
* The catalog **suggests**, with no preselection (D-012; owner amendment 2026-12-02):
  `ibm-granite/granite-embedding-311m-multilingual-r2` — **recommended model**, standard sentence-transformers
  with no `custom_code`, 311 M params, 768 dims, multilingual; SHA
  `44399559930365213510b1ee2eb15ded83374f0e`. It is recommended as prompt text to avoid
  compatibility surprises; the user keeps typing the ID and the `test-embed` gate decides.
  `Qwen/Qwen3-Embedding-8B` — 7.567.295.488 params BF16 ⇒ ~15,1 GB in 4 shards; tag
  `text-embeddings-inference`; 4096 dims ⇒ **full re-index** upon adopting it; **exceeds the
  RAM ≥ 8 GB prerequisite (F1, historical nomenclature)** ⇒ ⛔/⚠️ badge depending on hardware
  (warning, never a block —
  D8.1/8.3 inheritance).
* After accepting, the flow continues via V-05 (confirmation) with a requirement estimate from the HF
  API (R-020); API with no response ⇒ `sin dato`, with no failure (H9 inheritance, estimate only).
* **Before confirmation** the model's **real download size** is shown (bytes of
  `dry_run=True` filtered by `allow_patterns`) and the **needed free space**, counting the
  operation's staging (≈2×); if the metadata probe fails, `unknown (offline)`. Never an
  invented value nor a default model (2026-12-04 amendment of `spec-installer-wizard`).

### US-V12 — API input (OpenCode Go)

* ID prompt “from your OpenAI API (e.g. qwen3-embedding-8b)” + single-line **secret** prompt
  for the provider's API Key; Accept/Cancel (Cancel ⇒ menu).
* **API mode = OpenCode Go** (R-021): endpoint `https://opencode.ai/inference/go/openai/v1/embeddings`,
  `Bearer $OPENCODE_API_KEY` authentication; models `text-embedding-3-small`,
  `qwen3-embedding-8b`, `gemini-embedding-2`. The `qwen3-embedding-8b` example **is a Go ID,
  not a HuggingFace one** (owner clarification 2026-12-01).
* The screen must say **where the key is stored so it can be rotated**: the paste's warning
  “your secret will be stored in [configuration directory]” materializes at
  `.tepochcalli/tepochcalli.toml` (D-013), `api_key` in plaintext with `600` permissions and gitignored
  per file; the key travels neither to logs nor to the wire.
* Paste warning: “Only models dedicated to embedding are accepted; if any error occurs
  in document processing, change the model”.

### US-V13 — Model download in progress

* Operation view: **%** bar + speed + **ETA** + timer from `00:00` + spinner +
  logs; rollback warning on Esc (⇒ V-18).
* Download with `huggingface_hub` 1.33.0 in-process towards `.tepochcalli/models/`;
  **NEW REQUIREMENT 2026-12-01:** no cross-process resume (R-019) — it corrects the
  “resumable HF cache” premise of beta.5 (2026-11-27, corrected; history is not rewritten).
* The % of the total is computed with `dry_run=True` over the repo's real files (R-018/R-020),
  **never** with the preset's `size_mb`.
* Cancellation (Esc/Ctrl+C) ⇒ V-18; if the process dies with no cancellation, re-entry restarts
  the download from scratch (no resume).
* **Stages (Amendment 2026-12-07, Accepted 2026-12-07 — ADR-023):** V-13 paints
  `C1 List models (badge update/install) → C2 Download model → C3 Write config` — C2 uses the
  `hf download` CLI at HEAD of the id or at the new id, models **accumulate** (no auto-GC, D-015);
  re-index is NOT the wizard's (D-019, V-17 warns “stale index until `index_refresh`”). The
  deletion paints `D1 List models (badge delete) → D2 Delete model → D3 Clear config` on V-09.
  Cancellation ⇒ V-18 with P2 compensation (only this run's partials are purged).

### US-V14 — Install · embedder-mode choice

* List of “the files that will be installed in the vault” + `💻 Available hardware:` block
  (RAM, VRAM, host CPU).
* Question “How do you want to run the embedder model?” with CPU / CUDA / API Key / Cancel
  (→ menu); **with no preselected default** (D-012); CUDA blocked with a reason if the probe does not
  detect a GPU (H9 inheritance).
* The flow downloads nothing yet: CPU/CUDA ⇒ V-11 → V-05; API Key ⇒ V-12 → V-05.
* **Before confirmation** it shows the model's **real download size** (bytes of
  `dry_run=True` filtered by `allow_patterns`) and the **needed free space** with staging
  (≈2×); if the probe fails, `unknown (offline)` (2026-12-04 amendment of
  `spec-installer-wizard`).

### US-V15 — Installation in progress

* Operation view (%, speed, ETA, timer, spinner, logs) over the list of
  installed files/directories; rollback warning on Esc (⇒ V-18).
* Network pre-flight before the first write and compensation via **atomic staging** (ADR-022;
  no journal or backup): R-offline-1..3
  (D-009) adapted to console — visible progress is sequential text, not a repaint.
* It materializes the wheel's payload (embedded default, §Amendment 2026-12-01 of
  `spec-installer-historial`) including `.tepochcalli/pyproject.toml`, the source of the installed
  version (D-007).
* **Stages (Amendment 2026-12-07, Accepted 2026-12-07 — ADR-023):** V-15 paints
  `I1 Copy workspace → I2 Download model → I3 Write config → [V-19] → I4 Create venv →
  I5 Install dependencies` (UI labels in English; preflight/prereqs and destination = unnumbered preamble
  before V-05; the `mcp.servers` merge lives in I1, which defines `MODEL_DIR` before
  I2; the pinned `uv` is a sub-step of I4; `test-embed` gate + `index-meta.json` (with a
  `revision` field) + structural verification close I5). Cancellation in I4/I5 or “No” at V-19 ⇒ V-18
  **keeping the complete model snapshot** (P2, express exception to R-offline-3; only
  partials are purged).

### US-V16 — Remove in progress

* List of “the files/directories that will be deleted from your vault” and operation view with
  %, ETA, timer, spinner and logs; Esc ⇒ V-18.
* Canonical scope D-008: removes `.opencode/`, `.tepochcalli/` and `opencode.json` — **not**
  `AGENTS.md`; it never touches notes, PDFs or `.obsidian/`.
* Nomenclature: menu and subcommand `🔴 Remove`; deprecated `uninstall`/`desinstall` with a warning
  (§Cross-cutting rules).
* **Stages (Amendment 2026-12-07, Accepted 2026-12-07 — ADR-023, P6):** V-16 paints
  `R1 List models (badge delete) → R2 Remove harness → R3 Remove models → R4 Remove runtime`.
  In Remove there is no restore: the V-18 promise is rewritten — cancellation leaves the staging and the
  menu offers `Finish removal` (P6, honest V-18 semantics).

### US-V17 — Final summary

* List of the files/directories “that were modified” + “🎉 You performed the
  [Update/Install/Remove/Change Embedder] successfully 🎉” + “Thank you for using Tepochcalli”.
* Options `-> Exit` / `Go to menu`; with no key wait (H11 inheritance, replaced by the
  close on 2026-12-01).
* It replaces US-H11's “confirmation by pressing any key”: the screen is a final
  block with a selector.

### US-V18 — Cancellation rollback

* View “⚠️ Rollback ⚠️” with the list of files/directories “discarded from staging”,
  %, timer, spinner and logs bar.
* **Warning and forced exit:** before `rollback_install` it prints
  `install: do not close the terminal during compensation (V-18)`; a second SIGINT/Esc allows
  **forced exit** (`register_conditional_shutdown(SIGINT, 130, …)`, `EXIT=130` demonstrated).
  Forced exit **may leave remnants**: it is discouraged, not prevented (owner decision
  2026-12-02).
* Target **≤15 s** and “no remnants” verification **only for completed compensation**
  (**630 ms measured**; beta.5 reference: median 12.203 / 15.285 / 15.007 ms ⇒ **15,0 s**); if it
  takes longer, **the log must explain why** during the run.
* Warning “⚠️ In case of corruption, restore the vault with your backup”; upon finishing, automatic
  return to the main menu (V-01…V-04 per state).
* R-offline-3 integrity: discards the atomic staging (ADR-022), with no remnants, without touching the user's
  content.

### US-V19 — Dependency gate (Accepted 2026-12-07)

* Lists the dependencies of `.tepochcalli/uv.lock` by scanning the `[[package]]` entries (no
  new TOML parser; shortcut: per-package sizes omitted — no network `HEAD`; added when
  the Accepted spec requires them).
* “Yes” ⇒ continues I4/I5 (Install) or U4/U5 (Update) and the operation view **resumes** (V-15 or
  V-06) at the stage that was left waiting.
* “No” or Esc ⇒ V-18 with the **P2** exception: it keeps this run's complete `<slug>@<sha>` snapshot
  and purges only the partials, with the literal
  `Kept: embedding model <id>@<sha> — reused on next install`.
* With no TTY (`--non-interactive`) ⇒ **implicit** acceptance with WARN in the log (P3).
* `--skip-model` does **not** skip the gate: the MCP needs the venv for `rag_status`.
* Sources: [wizard-etapas-instalacion.md](wizard-etapas-instalacion.md) §7 ·
  [spec-installer-wizard.md](../../specs/spec-installer-wizard.md) §Amendment 2026-12-07 ·
  ADR-023/ADR-024 (**Accepted 2026-12-07**).

### US-V20 — Opt-in embedder-gate gate (Accepted 2026-12-10)

* Screen `🧪 Test Model Embedder 🧪` inside the operation view (V-15 in
  Install, V-13 in Change Embedder · change model), just before spawning the
  `embed-check` gate. Options `Skip` (default, index 0) / `Test Embedded
  Model`; the announced duration comes from the gate's real budget
  (`TEPOCHCALLI_GATE_TIMEOUT_SECS`, 1800 s = 30 min by default).
* **Skipping is not a failure:** Install continues with `dims: null` in the meta and
  structural verification runs anyway; Change applies the new config with no
  verification. In both flows V-17 (or the closing panel) warns “model
  unverified”.
* Esc ⇒ cancel towards V-18 (lifecycle rollback), never skip.
* With no TTY (`--non-interactive`) ⇒ gate always omitted, with the log milestone
  `gate omitted: non-interactive`.
* Update has **no** V-20 (its gate was already validated upon installation).

## Transition graph

**Current workflow (views 2026-12-07, updated 2026-12-10 with V-20)** — copied literally from
[wizard-cli-vistas.md](wizard-cli-vistas.md) §Appflow (it adds V-19 to Install and Update, and V-20 to
Install and Change Embedder · change model):

```text
🔵 Install: V-14 -> V-11/12 -> V-05 -> V-15 -> V-19 -> V-15 -> V-20 -> V-15 -> V-17
🟣 Change Embedder (change model): V-07 -> V-10 -> V-11/12 -> V-05 -> V-13 -> V-20 -> V-13 -> V-17
🟣 Change Embedder (delete model): V-07 -> V-05 -> V-09 -> V-17
🟣 Change Embedder (change execution): V-07 -> V-08 -> V-17
🟢 Update: V-05 -> V-06 -> V-19 -> V-06 -> V-17
🔴 Remove: V-05 -> V-16 -> V-17
```

Derived views (the per-screen notes of the same paste): V-01…V-04 are the menu per state;
the “No” of V-05 and the “Cancel” items of V-07…V-12 return to the menu; Esc/Ctrl+C on V-06/V-09/V-13/
V-15/V-16 leads to V-18 and V-18 ends at the menu if it compensates in full —a second SIGINT/Esc forces exit with 130—; V-17 offers `Exit` or `Go to menu`.
**V-19 (2026-12-07):** Esc/Ctrl+C or “No” ⇒ cancel towards V-18 (it keeps the already
downloaded model snapshot, P2); “Yes” resumes V-15 (I4) or V-06 (U4). The V-07 → V-09 edge exists via V-05.
**V-20 (2026-12-10):** inside V-15 (I5) or V-13 (C2); `Skip` resumes the operation with no gate
(warning on V-17), `Test Embedded Model` runs the gate, Esc ⇒ V-18.

```mermaid
graph TD
    MENU["Main menu · V-01…V-04 per version state"]
    V05["V-05 Confirmation"]
    V06["V-06 Update in progress"]
    V07["V-07 Change Embedder"]
    V08["V-08 Change execution"]
    V09["V-09 Deleting model"]
    V10["V-10 Change model"]
    V11["V-11 HF model ID"]
    V12["V-12 API Key"]
    V13["V-13 Downloading model"]
    V14["V-14 Install"]
    V15["V-15 Installing"]
    V16["V-16 Remove in progress"]
    V19["V-19 Dependency management"]
    V20["V-20 Test Model Embedder (opt-in)"]
    V17["V-17 Summary"]
    V18["V-18 Rollback with warning and forced exit"]

    MENU -->|"🔵 Install"| V14
    V14 -->|"CPU or CUDA"| V11
    V14 -->|"API Key"| V12
    V11 --> V05
    V12 --> V05
    V05 -->|"Yes · Install"| V15
    V15 --> V17
    MENU -->|"🟣 change model"| V07
    V07 --> V10
    V10 -->|"CPU or CUDA"| V11
    V10 -->|"API Key"| V12
    V05 -->|"Yes · change model"| V13
    V13 --> V17
    MENU -->|"🟣 delete model"| V07
    V07 -->|"Yes on V-05 after deleting"| V05
    V05 -->|"Yes · delete"| V09
    V09 --> V17
    MENU -->|"🟣 change execution"| V07
    V07 --> V08
    V08 --> V17
    MENU -->|"🟢 Update"| V05
    V05 -->|"Yes · Update"| V06
    V06 --> V17
    MENU -->|"🔴 Remove"| V05
    V05 -->|"Yes · Remove"| V16
    V16 --> V17
    V05 -->|"No"| MENU
    V06 -->|"Esc or Ctrl+C"| V18
    V09 -->|"Esc or Ctrl+C"| V18
    V13 -->|"Esc or Ctrl+C"| V18
    V15 -->|"Esc or Ctrl+C"| V18
    V16 -->|"Esc or Ctrl+C"| V18
    V15 -->|"Install · before I4"| V19
    V06 -->|"Update · before U4"| V19
    V19 -->|"Yes · I4-I5"| V15
    V19 -->|"Yes · U4-U5"| V06
    V19 -->|"No or Esc/Ctrl+C"| V18
    V15 -->|"Install · before the I5 gate"| V20
    V13 -->|"Change · after downloading C2"| V20
    V20 -->|"Skip or Test · Install"| V15
    V20 -->|"Skip or Test · Change"| V13
    V20 -->|"Esc or Ctrl+C"| V18
    V18 -->|"complete"| MENU
    V17 -->|"Go to menu"| MENU
```

*The `V-07 → V-05 (delete)` edge reflects the order of the owner's graph (`V-07 -> V-05 -> V-09`):
the deletion confirmation is V-05 itself.*

## Declared dependencies

* **Dependencies authorized by the owner on 2026-12-01** (repo dependency policy —
  SPEC.md §Boundaries; ADR-019/ADR-020 **Accepted**): `indicatif` (console bars/spinner) and
  `huggingface_hub` 1.33.0, which moves to direct wizard use (today it is transitive in the lock);
  `dialoguer 0.12` is already declared in `crates/tepochcalli/Cargo.toml` (primary interface with
  D-011). None remains “subject to approval”.
* **2026-12-07:** `tracing 0.1.44` + `tracing-subscriber 0.3.23` (+ `tracing-appender 0.2.5`)
  authorized by the owner (D-018) for the beta/release leveled log; `huggingface_hub` 1.33.0
  moves to consumption via `uvx --from` (`hf` CLI), the `[cli]` extra **does NOT** exist (erratum 2026-12-07).
* **In retirement:** `ratatui 0.30`/`crossterm 0.29` go unused in the interface with D-011; their
  real removal from the crate is part of ADR-019 (Accepted 2026-12-01). **Closed 2026-12-01:** physical
  deletion in **S7**, release target **`0.1.0-beta.7`** (record 2026-12-01);
  if the phase crosses betas, the retirement commit names the real version.
* **Formalization (Accepted 2026-12-01):** ADR-019 (console interface), ADR-020
  (catalog with no default + download), ADR-021 (config at the runtime root) in `docs/adr/`;
  **Accepted 2026-12-01** amendments to `spec-installer-wizard`, `spec-embeddings`, `spec-vault-structure` and
  `spec-mcp-server` (drafting in progress by another agent on 2026-12-01).
* **Surviving from the target flow:** `uvx` channel (D-005; V-04 commands), canonical version by
  `.tepochcalli/pyproject.toml` (D-007), Update/Remove scope (D-008), offline resilience
  R-offline-1..4 (D-009/ADR-016) adapted to Esc/Ctrl+C, `test-embed` gate and hardware
  detection with badges (US-H9), contact footer (US-H5 → R-017), close with no key wait
  (US-H11 → US-V17).
* **Code organization:** the R-016 annex of [decisiones.md](decisiones.md) remains
  materialized as a requirement with the real names `cli/`, `application/`, `domain/`,
  `adapters/` (verified in `crates/tepochcalli/src/`); V-01…V-04 live as states of one
  same menu in `application/` with rendering in `adapters/`.
* **New sources:** R-018…R-022 in [referencias.md](referencias.md) (huggingface_hub 1.33.0,
  no-resume PR, live HF API, OpenCode Go docs; dev-solve guide **discarded**).

## Appendix — owner's 2026-12-01 snapshot

It was the owner's original paste (screens V-01…V-18 + `**Workflow**` block, 495 lines),
preserved in full and byte by byte in a separate file. **DELETED 2026-12-07** by owner order
(Q7); the visual norm is [wizard-cli-vistas.md](wizard-cli-vistas.md).
