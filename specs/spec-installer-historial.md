# Spec: Installation wizard — amendment history (pre-stages)

* **Status:** Historical — amendments Accepted 2026-11-13…2026-12-04 (b10) moved here on 2026-12-08 (split TD-82/TD-83, S3); text intact, no Accepted decision re-edited.
* **Current contract:** [spec-installer-wizard.md](spec-installer-wizard.md) (stages I/U/C/D/R + Amendment 2026-12-08 S3).
* **Date:** 2026-12-08 (split; contents 2026-11-13…2026-12-04)
* **Author:** Architect (/spec interview) + docs-writer (S3 split)
* **Traceability:** `CHANGELOG.md` (S3 record 2026-12-08), [wizard-etapas-instalacion](../docs/backlog/wizard-etapas-instalacion.md) (change log), ADR-013/014/016/017/019/020/021/022

> This file custodies the pre-stages history of `spec-installer-wizard.md` — historical record, not the current contract.
> The live contract (stages I/U/C/D/R) stays in [spec-installer-wizard.md](spec-installer-wizard.md).

## Amendment 2026-11-13 — Windows support status in v1 (D-b)

**Signed decision (2026-11-13, `declared`): Windows is supported with verification pending.**
Target `x86_64-pc-windows-msvc`, `install.ps1`, layout `venv/Scripts/python.exe` (D20) and
`cfg!(windows)` branches are **declared code**: nothing on that path was executed (installer, path-5 smoke,
CI matrix ubuntu+macos; `release.yml` never ran — M6). One-by-one status in `docs/TECH_DEBT.md`
§D-b. `SUPPORTED_OS` includes Windows: the caveat is about support, not a runtime gate. It becomes `measured`
with a path-5 smoke (`--non-interactive --skip-model`) on `windows-latest` against a real release.

## Channel amendment 2026-11-13 — `cargo binstall` as the recommended channel (ADR-013)

**Owner decision (2026-11-13, `declared`, never executed — M6 open):** `cargo binstall` with
`shell`/`powershell` fallback replaced the ADR-003 channel (cargo-dist stayed as backend), in
two steps because binstall does not forward flags. **Superseded by §Amendment 2026-11-18 / ADR-014.**

## Amendment 2026-11-18 — target flow (Accepted 2026-11-19)

**Status: Accepted 2026-11-19** — approved by the owner's FTR on 2026-11-19 and was the **contract
governing Phase 6.5** (docs/WORKFLOW.md §Phase 6.5), recorded here as history. It described the **target** state of the
wizard per docs/BACKLOG.md §"Wizard de instalación: flujo destino (2026-11-18)" (H5–H11 + Codice
annex). What had been implemented up to that date remained the **current code** described in the
Accepted sections above; the phase materialized the target. **Superseded** D23 (TUI), §Versioning,
the channel of §Channel amendment 2026-11-13 and the uninstall scope of §Rollback. It depended on
**ADR-014** (channel/version, *Accepted* 2026-11-19) and **ADR-015** (embedder, *Accepted*
2026-11-19; see specs/spec-embeddings.md §Amendment 2026-11-18).

### `uvx` channel (ref ADR-014)

* The installer is published on **PyPI** as a package bundling the Rust binary (maturin
  `bindings = "bin"` pattern). One step: `uvx tepochcalli` opens the wizard directly — no
  project binary on PATH and no runtime downloads; the wheel stays in the **uv cache**
  until cleaned. This conceptually replaced the "two steps" (binstall + `tepochcalli
  install`, historical wording) of Goals/§Channel amendment and §Versioning: the binary version is managed by that
  cache, not the host.
* `cargo binstall` / cargo-dist assets (ADR-013/003) remained as the legacy/fallback channel; the
  formal supersession of channel and backend was fixed by ADR-014.
* Refresh command to show in the TUI: `uvx --refresh tepochcalli` (alternative `uvx
  tepochcalli@latest`). Inspiration: Codice (`bunx @fisherk2-dev/codice`, `bunx --fresh`).
* Flags: `--offline`, `--skip-model`, `--vault`, `--non-interactive` kept their semantics and
  travel in the same `uvx tepochcalli …` command (unlike binstall, which does not forward).

### Versioning (target)

* **Installed** version: read from `.tepochcalli/pyproject.toml` (canonical source of the target,
  ref ADR-014).
* **Wizard** version: that of the published PyPI/release package (the one `uvx` manages).
* Comparison between the two: semver via a comparator as a `domain/` service
  (Codice annex below).
* Drift resolved on 2026-11-19 (TD-45): `crates/tepochcalli/Cargo.toml` stood at
  `0.1.0-beta.1` versus `obsidian-workspace/.tepochcalli/pyproject.toml` = `0.1.0`; aligned
  to `0.1.0` before implementing.

### Full-screen TUI and H5 menu (supersedes D23 `dialoguer`)

**Real** buttons with disabled state and visible reason (library: **`ratatui` + `crossterm`**,
pinned by owner approval on 2026-11-19). H5 showed the version the wizard manages,
detected how the embedder was installed (external API key or local model in
`.tepochcalli/models/`) and offered five buttons: 🟢 Update · 🟣 Change Embedder · 🔴 Desinstall ·
🔵 Install · 🟠 Exit.

| State (installed vs wizard) | Enabled | Disabled (with visible reason) |
| --- | --- | --- |
| Not installed | 🔵 Install | 🟢, 🟣, 🔴 — "no hay instalación aún" [no installation yet]; message: directory ready to install |
| installed == wizard | 🟣, 🔴, 🟠 | 🔵 Install and 🟢 Update — "versión al día" [up-to-date version] |
| installed < wizard | 🟢, 🟣, 🔴, 🟠 | 🔵 Install — "ya existe instalación" [an installation already exists] |
| installed > wizard | only 🟠 Exit | everything else — message "refresca la caché de uvx" [refresh the uvx cache] with the exact command to copy: `uvx --refresh tepochcalli` |

The TUI also showed the repository link <https://github.com/Fisherk2/tepochcalli-opencode>
and the `dev@fisherk2.com` mail for reporting bugs/issues. The four H5 states (not installed,
equal, behind, ahead) with their enabled/disabled sets are defined by the table
above; the target transition graph lives in docs/backlog/wizard-cli-flujo-consola.md.

### Target use cases (H6–H11)

* **H6 🔵 Install.** After confirming the target directory, it went through the embedder phase per
  H9 (spec-embeddings.md §Amendment 2026-11-18, ref ADR-015) with prior requirements extraction,
  hardware detection and warning. If an API key was chosen, the key matched the **PRESET**
  provider endpoint that LiteLLM derives from the `model` prefix — the TOML
  had no endpoint field. Confirmation message of what is installed and where (including the
  `.tepochcalli/` runtime with the `cocoindex` engine and the `markitdown` converter) and a
  download-and-install progress bar.
* **H7 🟢 Update (NEW use case, nonexistent at the time).** Overwrote `.opencode/`,
  `.tepochcalli/`, `.gitignore`, `opencode.json` and `AGENTS.md`. **Superseded F3** ("merge without
  overwriting") on the Update path: **mandatory backup** of existing files
  before overwriting them + visible warning (rule fixed in docs/CODE_STYLE.md
  §Payload-specific rules, amended 2026-11-18). Showed the target directory and
  progress bar.
* **H8 🔴 Desinstall.** Removed `.opencode/`, `.tepochcalli/` and `opencode.json` — nothing more.
  **Widened the scope of the then-current uninstall** (§Rollback: only `.tepochcalli/` at the time). The binary was not
  uninstalled from the host: the wheel lived in the uv cache and was removed by cleaning that cache.
  Warning:
  * target directory + backup and progress bar.
* **H9 🟣 Change Embedder:** referred to specs/spec-embeddings.md §Amendment 2026-11-18 (device,
  presets, badges, test-embed gate — ref ADR-015). The D7.1 menu, D8.1-D8.3 transparency and
  the D8.4 swap stayed in force, presented in the full-screen TUI.
* **H10 🟠 Exit.** Unchanged: exit without materializing or modifying anything.
* **H11 Close.** After any option except Exit, the installer closed after
  confirmation by pressing any key, with a thank-you message to Tepochcalli.

### Annex — Codice → Rust module mapping (organization requirement, not a new spec)

Derived from <https://github.com/Fisherk2/codice-opencode/tree/main/src> and reproduced with its table in
docs/backlog/decisiones.md §Annex (R-016). `crates/tepochcalli/src/` already had an analogous shape (`cli/`,
`application/`, `adapters/`, `config/`, `domain/`, `ports/`); it was not a rename but the destination of each
responsibility of the new flow. The "Full-screen TUI with button states" row is re-read for the
2026-12-01 flow as "CLI prompts with option states" ([ADR-019](../docs/adr/adr-019-asistente-cli-consola.md)):
the adapter's `adapters/` location does not change. **Tepochcalli-specific difference:** embedding-model
management (selection, installation, swap, summary and bar) had no equivalent in Codice.

## Amendment 2026-11-20 — offline resilience and cancellable rollback (H6/H7/H9, ADR-016)

**Status: Accepted 2026-11-20** — direct order from Fisherk2 ("orden de Fisherk2, 2026-11-20"),
recorded in docs/BACKLOG.md §2 (US-H6/H7/H9) and §4 / D-009. Underlying decision:
[ADR-016](../docs/adr/adr-016-resiliencia-offline-y-rollback.md). **Refined**, without rewriting:
§Amendment 2026-11-18, row 6 of §Phases, the provider rollback §Semantics (D7.1),
the failure §UX and the H7/H8 backup. `uvx` channel, full-screen TUI and elective `device` intact.

### Verifiable contract

| Req | Rule |
| --- | --- |
| **R-offline-1** | Before writing any file, the wizard checked the minimum connectivity the operation needed. With no network, it cancelled with rollback and left the user's workspace exactly as it was; typed error with reason and corrective action. **No degraded mode or partial installation at install time.** |
| **R-offline-2** | During the model download (H6/H9; and H7 if the operation downloaded anything), the user could cancel at any time from the TUI and with **Ctrl+C**: the download stopped, partials were deleted and every applied change was compensated. No half model remained in `.tepochcalli/models/`. |
| **R-offline-3** | Rollback restored the managed files via the **already-existing H7/H8 backup + journal**; notes, PDFs, `.obsidian/` and the user's own configuration were never touched; after rollback it was verified that no remnants remained. |
| **R-offline-4** | The **runtime** `degraded` mode (ADR-007 / `rag_status`) did NOT change: on install/embedder change, **no network = cancellation, not degradation**. "`sin dato` si la API no responde" [no data if the API does not respond] (US-H9) applied **only to the prior estimate**, never to the real download. |

### Atomic phases and compensation

* **Phase 0 (new) — network preflight**, before phase 1 and any write: minimum
  reachability per operation (package registry / HuggingFace / LiteLLM provider). No network ⇒
  typed cancellation in band 20-29, before creating `.tepochcalli/`, before the H7 backup and
  before writing `opencode.json`. `--offline` (D7.3) kept its semantics: with a valid cache
  there was no preflight; without one, `E_OFFLINE_NO_CACHE` as then.
* **Phase 6 — model download:** the **Cancel** button and `Ctrl+C` shared a cooperative
  cancellation handler propagated to the gate (§Model materialization). The stream stopped,
  the file being written was discarded and executed phases were compensated in **reverse order**
  using the H7/H8 journal. Result: cancellation of the **complete installation**.
* **Precedence over the previous text:** row 6 of §Phases and the provider rollback §Semantics
  (D7.1) stayed in force for `E_MODEL_INVALID` (invalid model at `test-embed`) and for
  exit 5 chosen **explicitly** or `--skip-model`. **When the cause was absent network in
  H6/H7/H9, the automatic fallback to exit 5 was replaced by cancellation with rollback**: `degraded` was never
  installed for lack of network.

### Failure UX with no network and cancellation

* Typed error with phase, reason and corrective action (reconnect or use `--offline` with cache) in the
  network band 20-29; `E_CANCELLED` for user cancellation; coherent with §Failure UX and
  no free text as an error.
* The H6/H9 progress bar showed the active **Cancel** button and the `Ctrl+C` hint; after
  cancellation it reported the executed rollback and the "no remnants" verification.
* The log stayed outside the vault (`$XDG_STATE_HOME/tepochcalli/install-<ts>.log`).

### Testing required of the implementation

* **No network:** no-connectivity fixture in H6, H7 and H9 → preflight cancelled before the first
  write; assert byte-for-byte identical workspace, no new `.tepochcalli/` and typed error.
* **Mid-download cancellation:** Cancel button and `Ctrl+C` separately → stopped stream,
  zero partial in `.tepochcalli/models/`, reverse-order compensations and no installation
  marker; coherent with the D8.4 swap's interrupted-download test.
* **Integrity:** snapshot of notes, PDFs, `.obsidian/` and own config before/after →
  byte-identical; assert of the "no remnants" verification (no partial, no `.install-intent`, no
  new `tepochcalli-rag` entry in `opencode.json`).
* **No regression:** explicit exit 5 and `--skip-model` kept installing fully with
  `rag_status` → `degraded`; `sin dato` [no data] stayed only the requirements estimate.
* `declared` evidence until implementation (ADR-016 §6); this batch added no gates.

## Amendment 2026-11-24 — filesystem-agnostic installation and cwd vault (ADR-017)

**Status: Accepted 2026-11-24** — owner order; underlying decision: [ADR-017](../docs/adr/adr-017-instalacion-filesystem-agnostica.md). **Refined**, without rewriting, row 4 of §Phases, the D2 layout of spec-vault-structure and the physical location of ADR-004 §3/§4/§7. ADR-003/004/014, the MCP contract, the `uvx` channel, elective `device` and ADR-016 intact.

* **F4 — physical location:** the pinned `uv` was downloaded, SHA-256 verified, chmodded and executed from `application::failure::state_dir()` (`$XDG_STATE_HOME/tepochcalli` or `$HOME/.local/state/tepochcalli`; on Windows `%LOCALAPPDATA%/tepochcalli`). The vault received only a **Unix symlink** at `.tepochcalli/bin/uv` (Windows kept the `.exe` copy). `Phase4Report.uv`, F5, `resume.rs` and the `opencode.json` runtime path did not change. `compensate_phase4` removed `bin/` from the vault, `bin/` from the state root and `.uv-stage`, never the state root (logs). Declared limitation: without `HOME`/XDG, `state_dir()` fell back to `std::env::temp_dir()`, not guaranteed exec-capable.
* **F2 / flags / H5-H6:** `resolve_vault_dir` did not ask: no `--vault` (or blank) ⇒ absolute `current_dir()`; `--vault <dir>` still won. Help: `vault directory (default: current directory)`. H5/H6 operated on that destination with no path prompt; the "v2 sugerido" [suggested v2] caveat of §Flags was superseded.
* **Progress:** F3/F4/F5/F7 showed the existing indeterminate bar (`Ui::run_cancellable`) with the target vault in the title; F6 and the mirror kept their interactive prompts and status lines stayed off the alternate screen. Historical caveat (visual-only token) **SUPERSEDED** by §Amendment 2026-11-27: the shared token already stopped subprocesses in F3/F4/F5/F7 and `spawn_refresh`.
* **Evidence:** `measured` on the fuseblk/NTFS-3G mount (exit 0, F4+F5 green, `venv/bin/python` → CPython 3.12.14). Citations: `application/prereqs.rs:97-107`, `application/installer.rs:184-193,387-402,444-456`, `cli/install_phases.rs:150,244,266,316`.

## Amendment 2026-11-25 — responsive TUI and screen ownership

**Status: Accepted 2026-11-25** — reversible UX with no new ADR (D1-D8 intact), recorded in `docs/WORKFLOW.md` §Phase 6.9 and `CHANGELOG.md`. Superseded §TUI (D23), the H6 order and the indeterminate bar of §Amendment 2026-11-24; no tag/Release/PyPI.

* **One frame owner (C1):** the `adapters/ui_ratatui.rs` watcher painted and read; selection, input and panel were frame state with `ACTIVE_PROGRESS` (`ports/ui.rs`). `Ui::select` kept its signature; Esc/Ctrl+C cancelled and compensated with the journal. **Three zones and ETA (C2):** TOP banner/progress/spinner with ETA on the right, CENTER messages/options and BOTTOM H5 menu and contact; wrap/ellipsis and bounds for Cancel at 80×24, 40×12, 30×8 and 20×6.
* **Install order (C3):** embedder selection was the first interaction, before F3 (`run_stages`); the test-embed gate stayed after F5 and the title named `<vault>/.tepochcalli/models/` (ADR-015 intact). **Semantic banner (C4):** "listo para instalar" [ready to install] with no `.tepochcalli/pyproject.toml`; if present, the installed version via `READY_NOTICE` without touching `installed_version`, `home_view`, `MenuView` or `installed_state`. **Evidence:** `int_ui_screen_ownership`, `int_ui_layout`, `int_embedder_menu`, `int_install_f4_f5`, `e2e_install_tty` (PTY), green `just ci` and `just comment-density` ≈7.6%.

## Amendment 2026-11-27 — F6 reliability and compensated cancellation (Phase 6.10)

**Status: Accepted 2026-11-27** — Phase A agreed by the owner, recorded in `docs/WORKFLOW.md` §2,
`CHANGELOG.md` and [fix05](../docs/diagnosis/fix05-regresiones-wizard-beta4.md). **Refined** the failure
§UX, R-offline-2/3 of §Amendment 2026-11-20 and the visual-token caveat of §Amendment
2026-11-24, without rewriting ADRs. No new ADR: D1-D8, ADR-005/014/016/017 and D25 intact; `uvx`
channel, runtime degradation and detection via `.tepochcalli/pyproject.toml` unchanged. No tag,
Release or PyPI: change prepared in `0.1.0-beta.5`, unpublished.

| Touched contract | Verifiable rule |
| --- | --- |
| Gate timeout | 300→900 s; exhaustion ⇒ `WizardError::Timeout`, exit **46**, real stderr and context on the panel; never `install phase failed (compensated)`. |
| Cancellation | One `CancelToken` in F3/F4/F5/F7 and `spawn_refresh`; `is_cancelled()` between phases; live watcher with "Cancelación registrada — aplicando compensación…" [cancellation noted — applying compensation…]. |
| SIGINT and children | Ctrl+C in raw mode ⇒ same token; `process_group(0)` + `kill(-pid)` on Unix; `signal-hook` and `libc` as authorized direct dependencies. |
| HF cache | Resumable in `.tepochcalli/models/.cache/`; no `*.incomplete` at the end; no byte `%` (left for 6.11). |
| Rollback | backup + journal + `verify()` intact; parallel deletion with `install: rollback elapsed_ms=<N>` and "instalación revertida tras cancelar — inspecciona `<vault>`" [installation reverted after cancelling — inspect `<vault>`]. |

* **Phase 5 corrective pass (`4890a04`..`6eced13`, prior RED test, green `rust-ci`/`quality`):** (I-1) the expired gate's stderr was drained after `kill_group`+`wait()`, so the panel held the real cause (before, "cause: : gate timeout…"); (I-2) `.cache/` did not count as a remnant in `verify()` and resume+cancel returned 41 with zero `leftovers`; (I-3) a SIGINT during rollback no longer turned a 46 timeout into a 41 abort (reason captured beforehand); (M-1) `redact()` covered `hf_…` with a 16-character minimum so as not to erase `hf_xet`, and the gate token appeared in neither panel nor log; (A-1/A-2) the notice painted the `Notice` with "Enter = continuar" [Enter = continue] and `.wrap(Wrap { trim: true })`, legible at 40 columns; (minor) compensation errors with their own key and corrected frame comments.

**Declared limits after the corrective pass (ACCEPTED risk, unchanged):** 101,505 entries ⇒ 12,203 / 15,285 / 15,007 ms →
**median 15.0 s**, NOT <5 s; visible message with no per-entry progress and compensation outside
`work()`. No socket probing (byte-less connection up to 60 s), F3's SHA sidecar with no token (**SUPERSEDED**
as default by §Amendment 2026-12-01), Windows killed only the direct child, SIGINT handler only
in `install`; real HF download not demonstrated (demo with `CommandRunner` doubles). Banner, `k`/`j`, `📂` and Change Embedder were left for 6.11 (§Amendment 2026-11-30 closed the first three).

## Amendment 2026-11-30 — beta.6 QA round (partial Phase B)

**Status: Accepted 2026-11-30** — reversible UX and reliability, no new ADR: ADR-016 kept covering resilience, D1-D8, topology and the MCP contract intact. Recorded in `CHANGELOG.md` and `docs/WORKFLOW.md` §2; no tag, Release or PyPI. Superseded the `k`/`j`/`📂`/banner caveat of §Amendment 2026-11-27; Change Embedder and HF progress `%` stayed open.

| Touched contract | Verifiable rule |
| --- | --- |
| Vault path | `MenuView`/`HomeView` carried the resolved path; `📂 <ruta>` [path] in the bottom strip and `sin instalar` [not installed] in the header; a single banner, without the "directorio listo para instalar" [directory ready to install] placeholder. |
| Navigation | ↑/↓/Tab moved; `k`/`j` removed from the legend, menu, `dialog_key` and the port documentation; they remained text in the inputs. |
| Preflight (B1) | `network_preflight` used `probe_asset` (HEAD ~8 s, status-aware) over F3's sidecar; a 404 ⇒ exit **20** with `no existe el asset para esta versión: <url>` [no asset exists for this version] before the first write, without entering F3 or rollback. It did not enable Install without an asset: 404 verified for beta.5. **SUPERSEDED as default** by §Amendment 2026-12-01: no sidecar probing. |
| Cancellation (B2) | `Notice` responded `Cancel ⇒ Aborted`; the watcher also resolved the notice on SIGINT; multi-line body with prior `Clear`; H11 did not wait for a key on failure/cancellation. Measured dialog resolution: **300.7 ms**; "15 s" stayed the rollback median, not an SLA. |

## Amendment 2026-12-01 — payload embedded in the wheel

**Status: Accepted 2026-12-01** — owner order; corrected a drift against [ADR-014](../docs/adr/adr-014-distribucion-uvx-pypi.md) §4.2 (`:100-103`, "wizard and payload travel in the same wheel") and §2 (`:35-36`, "no runtime downloads"). Not a new decision: D1-D8, ADR-004/014 intact; *Accepted* ADRs are not re-edited.
Refined §Proposed Solution, §Versioning, §Flags, §Security and B1 of §Amendment 2026-11-30.

| Touched contract | Verifiable rule |
| --- | --- |
| Packaging | `[tool.maturin] data = "wheel-data"` in `crates/tepochcalli/pyproject.toml`; the tree was staged at `crates/tepochcalli/wheel-data/data/obsidian-workspace/` with the exclusions of `.github/workflows/release.yml:72-91` (≈2.9 MB, 974 entries). In the wheel: `tepochcalli-<ver>.data/data/obsidian-workspace/…`; after `uvx`: `<venv>/obsidian-workspace/…`. |
| F3 | Copied the embedded payload: no download and no sidecar probing. The wizard still created `00-resources/` in F3 (D22); it did not travel in the wheel. |
| Resolution | `TEPOCHCALLI_PAYLOAD_DIR` → `current_exe().canonicalize()/../..` → `CARGO_MANIFEST_DIR/../../obsidian-workspace` (development fallback). |
| Validation | Required `AGENTS.md`, `opencode.json`, `.tepochcalli/uv.lock`, `.tepochcalli/flow/` and `.tepochcalli/mcp/`; any missing ⇒ `PayloadCorrupt`, never falling back to network. |
| Compatibility | `--payload-url`, `--payload-sha256` and `installers/install.sh` were kept only for old releases, never as default. The network preflight (ADR-016) kept covering model and wheels. |

`declared` evidence: documentation-only delivery — no code, tag, Release or PyPI; `0.1.0-beta.6` unpublished.

## Amendment 2026-12-01 — console CLI wizard (ADR-019/020/021)

**Status: Accepted 2026-12-01** — owner decisions D-011/D-012/D-013 (docs/backlog/decisiones.md §4),
endorsed on 2026-12-01; **the FTR was granted by the owner on 2026-12-01**. Underlying decisions: ADR-019
([interface](../docs/adr/adr-019-asistente-cli-consola.md)), ADR-020 ([embedders and download](../docs/adr/adr-020-catalogo-embedders-sin-default.md)), ADR-021 ([config path](../docs/adr/adr-021-config-tepochcalli-toml.md)). **Unchanged**: the `uvx` channel, the 8 phases and their compensation, flags and exit codes (`domain/error.rs:89-111`).

### What changed relative to the then-current text

| Replaced anchor (this spec) | Before | After |
| --- | --- | --- |
| §TUI (D23) `:153-156` and §Full-screen TUI and H5 menu `:272-296` | `ratatui` + `crossterm` with "real" buttons (the 2026-11-18 amendment had superseded D23) | **D23 restored**: console with `dialoguer 0.12` + `indicatif` (authorized by the owner on 2026-12-01, amendment of ADR-014 §4.3; `ratatui`/`crossterm` retiring); five actions 🔵 Install · 🟢 Update · 🟣 Change Embedder · 🔴 Remove · 🟠 Exit in sequential blocks with cleanup between screens from 2026-12-04 (2026-12-04 amendment of [ADR-019](../docs/adr/adr-019-asistente-cli-consola.md), repealing natural scroll); `--non-interactive` still "fails with a typed error if an answer is missing" — hence a `custom_code` with no TTY blocks (ADR-020 §4.4) |
| H11 Close `:316-317` | "se cierra previa confirmación pulsando cualquier tecla" [closes after confirmation by pressing any key] | no key wait: printed block and return to the menu; `wait_key` dies (call sites in `cli/home.rs`) |
| §Amendment 2026-11-25 C1/C2 `:399` and §Amendment 2026-11-30 Navigation/Cancellation `:434,436` | one frame owner (watcher `adapters/ui_ratatui.rs`), three zones, bounds 80×24/40×12/30×8/20×6; `dialog_key`, `Notice` with prior `Clear` (B2, 300.7 ms) | a single drawer by construction: no frame, zones or bounds; `DialogKey`/`Dialog`/`Notice`/`Clear` die and the notice is printed text — **the B2 bug class stops being reproducible** |
| §Amendment 2026-11-27 Cancellation/SIGINT/HF cache `:414-416` | live watcher; "Caché HF Reanudable" [resumable HF cache] in `models/.cache/`; no byte `%` | same `CancelToken`, `process_group(0)` and `kill_group` (`libc`/`signal-hook` **stay**); **no cross-process resume** ([ADR-020](../docs/adr/adr-020-catalogo-embedders-sin-default.md) §4.6) and `%` comes out of `dry_run` |
| §Phases row 6 `:79`, §Re-entry `:163-172`, §Security `:204-211`, §Rollback `:212-214` | exit 1 preselected MiniLM; key in `config/tepochcalli.toml`; only `uninstall` exists (`main.rs:44`, `UNINSTALL_SPEC` in `cli/commands.rs:38-43`) | **no preselection**; `revision` ALWAYS a SHA; key in `.tepochcalli/tepochcalli.toml` with `600`; **canonical `remove` from `0.1.0-beta.7` (new work, not a rename)**; `uninstall` and `desinstall` (H5 label, never argv) stayed as deprecated aliases with a warning through the whole `0.1.0-beta.x` series and **expire in stable `0.1.0`** |

### Measurable acceptance criteria

* Zero uses of `Clear`/`EnterAlternateScreen`/`wait_key` in `crates/tepochcalli/src`; in slice 2 **no reference** to `ratatui`/`crossterm` remained outside `Cargo.toml` (physical crate deletion was in **S7**, debuting `0.1.0-beta.7`); `indicatif` declared (owner go-ahead 2026-12-01); full `just ci` ran **at phase close**, not per slice (CONTRIBUTING §5).
* Ctrl+C at an open prompt ⇒ exit **41** with no rollback; in a writing/downloading phase ⇒ **non-cancellable** V-18 rollback + "no remnants" verification. Gate: `tests/int_architecture.rs` (`application_has_no_infra_imports:173`, `FORBIDDEN` at `:186-192`) extended to the interface crates and proven RED→GREEN.
* `install` + `remove` left the vault with no `.tepochcalli/config/`; the backup and its messages named `.tepochcalli/tepochcalli.toml`; `remove --help` and the `uninstall`/`desinstall` aliases showed a warning with the canonical name and its expiry (`0.1.0-beta.7` → argv removal in stable `0.1.0`); budget: **7 slices**, each with its own test, in [ADR-019](../docs/adr/adr-019-asistente-cli-consola.md) §4.4.

### Impact table (previous inventory → destination)

| path:line | what it did | destination with this amendment |
| --- | --- | --- |
| `specs/spec-installer-wizard.md:79,153-156,163-172,179-182,204-211,212-214,272-296,316-317,399,414-416,434,436` | full-screen TUI, preselection, `uninstall`, "resumable" cache | replaced by the rows above (the Accepted text stays as history) |
| `crates/tepochcalli/src/adapters/ui_ratatui.rs` (493) · `adapters/ui_selection.rs` (405) · `ports/ui.rs:106-364` · `adapters/ui.rs` (468) | watcher, dialogs, `Ui` port with keys, `TtyUi` forked by `is_terminal()` | 898 lines die; 832 are rewritten; `dialoguer` becomes the canonical path |
| `crates/tepochcalli/src/adapters/std_proc.rs:29-58,103,124-131` and `domain/error.rs:89-111` | `SigintGuard`, `process_group(0)`, `kill_group`, exit codes | **intact**: they sustained the non-cancellable rollback and the exits |
| `crates/tepochcalli/tests/int_architecture.rs:173,186-192` · `Cargo.toml:21-23` | gate not vetting interface crates; `ratatui`/`crossterm`/`dialoguer` declared | gate extended and proven RED→GREEN in slice 2; **physical deletion of both crates in S7** (debuting `0.1.0-beta.7`); `indicatif` in (authorized 2026-12-01), `dialoguer` stays |
| `crates/tepochcalli/tests/{int_ui_screen_ownership,int_ui_progress,int_ui_layout,int_ui_menu,int_progress_spec,int_failure_frame_contract,int_cancel_compartido,int_cancel_scopes,int_embedder_menu,int_gate_cancel,e2e_install_tty,e2e_progress_no_tty}.rs` | 77 UI, progress and cancellation tests | rewritten or retired; ~45 agnostic ones survive |

## Amendment 2026-12-02 (Accepted)

**Status: Accepted 2026-12-02** — owner decision in C4.5, recorded in `CHANGELOG.md`; it prevailed over row 4 of §4.4 and over the mermaid where they said "no cancelable" [non-cancellable] (previous text kept as history).

* **V-18:** before `rollback_install` it printed `install: no cierres la terminal durante la compensación (V-18)` [do not close the terminal during compensation (V-18)]; a second SIGINT/Esc allowed **forced exit** (`register_conditional_shutdown(SIGINT, 130, …)`, `EXIT=130` demonstrated) which could leave remnants — discouraged, not prevented; "no remnants" and `elapsed_ms ≤15 s` applied only to completed compensation (**630 ms measured**).
* **V-05:** confirmation before running the task; leaving that screen did nothing ⇒ exit **41**, no rollback and byte-identical vault; embedder selection in `run_stages` was V-10/V-11, not V-05.

C6 (S6, **in progress**): the `custom_code`/`auto_map` guard denied by default and only an explicit **Yes** —after the warning listing the `.py` files, repo+SHA and the risk of running third-party code in the vault venv— activated `--trust-remote-code` and wrote the record into `.tepochcalli/tepochcalli.toml` (root, ADR-021); under `--non-interactive` it blocked with typed error 43-45 without writing a model and without inheriting the grant for a new download. The `probe-custom-code --model <id> --revision <40-hex sha>` probe was **metadata-only**: it downloaded no weights and made no network beyond the configured mirror; with `revision=None` it could not probe. No cross-process resume ([ADR-020](../docs/adr/adr-020-catalogo-embedders-sin-default.md) §4.6).

## Amendment 2026-12-03 — V-10 chooses execution mode; the ID is typed (Accepted)

**Status: Accepted 2026-12-03** — owner order over the snapshot
[`docs/backlog/wizard-cli-flujo-consola.md`](../docs/backlog/wizard-cli-flujo-consola.md);
it prevailed over any earlier row describing V-10 as a model selector.

V-10 **offered no models**. It offered execution mode, in this order:

| Row | Effect | Note |
| --- | --- | --- |
| `CPU — usar procesador` [use CPU] | local path, V-11 asked for the ID, `device = "cpu"` | |
| `CUDA — usar GPU` [use GPU] | same, `device = "cuda"` (prior `cuda:N` kept) | **omitted if the probe saw no GPU** |
| `API Key — usar OpenAI's Embeddings API` [use OpenAI's Embeddings API] | V-12: provider ID + API key | |
| `Configurar después (sin índice, RAG degraded)` [configure later (no index, degraded RAG)] | `provider = none`, `E_NO_EMBEDDER` ([ADR-020](../docs/adr/adr-020-catalogo-embedders-sin-default.md) §4.1/C5.5) | |
| `Cancelar` [Cancel] | exit **41**, no writes | `Esc` equivalent |

* **No row preselected** (`NO_DEFAULT`); the ID example lived in the V-11/V-12 prompt text,
  never as a row.
* **The ✅/⚠️/⛔ badge was kept and recomputed**: when the ID was typed, the wizard read the
  HuggingFace metadata (`ram_mb`, `disk_mb`, `gated`, `embedding_tag`) and classified **that** model against the
  host hardware with the D8.2 thresholds (≥1.5× ⇒ ✅, ≥1× ⇒ ⚠️, below ⇒ ⛔, no data ⇒
  `Unknown`); D8.3 intact (⛔ warned, did not block). The classification was shown in the
  **pre-download confirmation**, and a "No" aborted with exit **41** without downloading or writing
  config.
* **The embedded `presets.toml` catalog was removed** together with `Preset`/`catalog_rows` and
  `EmbedderChoice::{PresetDefault, PresetLarge}`; the `README.md` tiers were **compatibility
  documentation**, not wizard options. TD-81 closed with no rename.
* **A local pick without a 40-char SHA wrote no config**: typed failure (band 43-45 if the reason was the
  model, the network exit if it was the network) and `tepochcalli.toml` stayed untouched. Writing
  `provider = "local"` without `revision` degraded the runtime to `none` while the panel said `local`.
* Device was **not asked again** on the local path: the V-10 row decided it. `H9`/ADR-015
  was satisfied by that row; the `config embedder --device` re-entry kept `cuda:N`.

## Amendment 2026-12-04 (Accepted) — atomic staging, English UI, Esc and download size

**Status: Accepted 2026-12-04** — owner order after testing wheel `0.1.0b8`, recorded in
`CHANGELOG.md` and `docs/WORKFLOW.md` §2 (b9 wave). Underlying decisions:
[ADR-022](../docs/adr/adr-022-instalacion-staging-atomico.md) (staging) and
[ADR-019](../docs/adr/adr-019-asistente-cli-consola.md) §Amendment 2026-12-04 (2) (language and Esc).
**Replaced** the anchors saying "backup obligatorio" [mandatory backup], "journal" or `.bak` in §Phases (row 8),
§Target use cases (H7/H8), §Amendment 2026-11-20 (R-offline-3), §Amendment 2026-11-27 (Rollback
row) and §Amendment 2026-11-25 (C1, "Esc/Ctrl+C cancela y compensa con el journal" [Esc/Ctrl+C cancels and compensates with the journal]); those passages
are kept as history. The rest of the contract (8 phases, R-offline-1 preflight, typed
R-offline-2 cancellation with exit 41, the R-offline-4 boundary with `degraded`, `uvx` channel, flags, exit
codes and MCP contract) stayed intact.

| Touched contract | Verifiable rule |
| --- | --- |
| **Atomic staging** | Install/Update materialized and validated each managed entry in `.tepochcalli-staging/` (vault root, same filesystem) and published with atomic per-entry `rename`; single-file writes via `<fichero>.tmp` + `rename`. **No journal, no `.bak` and no `.tepochcalli-backup-<ts>/`.** |
| **Remove** | Deleted directly, with no prior copy: renamed the managed entries into staging and deleted the staging; a cancellation left the staging to delete on the next run. Did not touch `AGENTS.md` or `00-resources/`. |
| **Cancellation and error** | The staging was deleted and the destination stayed intact; exit **41** (SIGINT/Ctrl+C) with no changes. Leftover staging was deleted at the start of the next operation. |
| **Declared atomicity** | `rename` was atomic **per entry**, not a global vault commit: a published entry was complete, never half; the rest stayed at its previous version until its `rename`. |
| **Staging security** | While it existed, the staging held `.tepochcalli/tepochcalli.toml` with the `api_key`; the payload's `deny` rules had to cover `.tepochcalli-staging/**` just like the live config. |
| **English interface** | Everything user-visible —screens V-01…V-18, menus, prompts, confirmations, progress, errors and `--help`— was written in **English**; repository documentation stayed in Spanish at the time (historical; since [ADR-032](../docs/adr/adr-032-documentation-in-english.md), in force, documentation is in English except BACKLOG.md). |
| **Esc in text boxes** | `Esc` in an `input`/`secret` (V-11 ID, V-12 API key) **returned to the main menu without cancelling the installation** and with no writes; `Ctrl+C` stayed the global cancellation (exit 41 at a prompt; V-18 rollback in a writing/downloading phase). In menus and operation views `Esc` kept its per-screen role. |
| **Size before confirming** | V-14 and V-11/V-12 showed, **before confirmation**, the model download size —real `dry_run=True` bytes filtered by `allow_patterns` (ADR-020)— and the free space needed, counting the operation's staging (≈2× the downloaded size). **Size was derived on each screen from the selected model + revision metadata**, filtered by the excluded formats: **no model, size or file list could be a constant** in code or documentation; a measured figure could only be cited as a reference measurement, never as a contractual value. If the metadata probe failed: `unknown (offline)`. **Never** an invented value or a default model. |
| **Milestones and logs** | H6/H7/H8 and the model download emitted per-subphase milestones (name, start/end, `elapsed_ms` and bytes/files when known) to the log outside the vault. Target: **≤15 min** to install the recommended model (4.06 GB repo), **pending measurement**; no figure was promised. |

* **V-05 kept** the warning telling the user to make their own vault backup; the wizard no longer created a
  named backup of its own.
* **`declared` evidence** until implementation: cancelling Update/Remove left the destination
  byte-identical and only the staging pending; `grep` with no `journal`/`.bak`/`tepochcalli-backup` in
  `crates/tepochcalli/src` (except the user-backup warning); the log showed per-subphase
  milestones; size was shown before confirmation or `unknown (offline)`.

## Amendment 2026-12-04 — b10: F7 without indexing and structural F8

**Status: Accepted 2026-12-04** — owner order after the real `0.1.0b9` installation; delivered
in six `fix/tui-issues` commits (`039bd3f`, `8cb53dc`, `4d63990`, `54712d0`, `7a98d14`,
`ab18b0b`), recorded in `CHANGELOG.md`. **Refined** rows 7-8 of §Phases and §Failure UX,
without rewriting ADRs. Unchanged: the MCP contract, the `uvx` channel, the 8 phases, the
preflight/cancellation (ADR-016) and staging (ADR-022).

| Touched contract | Verifiable rule |
| --- | --- |
| **F7 does not index** | Launched no Python and imported no `cocoindex`/torch: wrote `.tepochcalli/db/index-meta.json` (`{model, dims}` from `Phase6Report`, temp+rename) and showed `Index step skipped — the harness builds the index on demand (index_refresh)`. Exit 5 wrote no sidecar. `index-meta.json` meant "embedder configured", **not** "index built": `search` with no index answered `INDEX_EMPTY` guiding to call `index_refresh()`, and the MCP rebuilt from scratch (idempotent). `resume` (F7 done ⇔ sidecar), rollback, `reindex` and `swap` unchanged. |
| **Re-index warning** | F6's `Embedding OK` panel and the `config embedder` success warned that changing model required `index_refresh` from the harness (historically also `tepochcalli reindex`). |
| **Failure panel** | Published `status:` (exit code or `killed by a signal (no exit code)`) and `detail:` (tail of stderr, 20 lines/4 KB, or unreadable-stdout snippet). `PhaseFailed` no longer said `(compensated)`: the compensation result was published by rollback when measured. |
| **Summary** | Painted only with exit code 0; after compensation there was no success sentence or path list. |
| **Compensation** | Published `rollback: removing <dir> (n/total entries · N%)`; a failed deletion reported `<ruta>: <causa>` [path: cause]. |
| **Incremental log** | `state_dir()/install-<pid>.log` existed from startup: one `[unix +elapsed_ms] …` line per milestone and sub-milestone (F1, F2, bar, uv, embedder, F7 —also on failure— and F8); the failure panel published that path. |
| **F8 without Python** | Verified in Rust: managed `opencode.json` entry, executable venv interpreter, `tepochcalli_mcp` in `site-packages`, `tepochcalli.toml` with `provider` and a readable `index-meta.json` (optional). Real importability was covered by F5 (`import markitdown, tepochcalli_mcp.tools.search`). |

* **Measured reasons (b9):** install from 22:36 until failing at F7 + 4:24 of compensation; F7 paid
  a second import of the ML stack (~250 s) and loaded the model with 0 files; F8 imported
  `lancedb`+`pyarrow` before checking whether the DB existed (>300 s versus a 120 s timeout: a healthy install
  could fail after writing everything and compensating it all). F8 now measured **1.1 s**.
* **Time target (declared, unmeasured):** model <10 min and complete first installation
  <15 min; b10 estimate = F5 2–5.5 min + F6 5–7.5 min + F8 ~1 s ⇒ 7.3–13.5 min. The real b10 run
  remained pending measurement; no b10 figure was published until it existed.
