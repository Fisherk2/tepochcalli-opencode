# Implementation Plan — Tepochcalli v1

**Date:** 2026-10-21 | **Author:** Architect (interview /spec) | **Methodology:** Specification-driven, phases with gates (doc for `/plan`)

> Each phase has: objective, deliverables, dependencies, closure metrics and **gate** — the next
> phase does NOT start without a green gate. Contracts (specs) are frozen in Phase 0; changing
> a contract mid-flight requires an ADR, not just code.

**Status:** each phase's closure is in the completed-phases table of §2. The GitHub Actions gate
has run since 2026-11-24 (`gitleaks`/`python`/`rust` green). Later phases
were closed locally.

## 1. Phase Overview

| Phase | Name | Objective | Gate (exit criterion, measurable) |
| --- | --- | --- | --- |
| 0 | Foundations | Specs/ADRs approved and frozen | APPROVAL: user confirms this set of docs; D1-D9 unchanged; ADR-001..008 Accepted |
| 1 | Engine + Flow | CocoIndex flow indexes a real vault incrementally | `cocoindex update` over a vault shows: Δ <30s; queryable rows in LanceDB with `{source_path,heading,char_start,char_end}`; PDF-exclusion bench documented |
| 2 | MCP Server | `tepochcalli-rag` connects to OpenCode with D6 contracts — 4 tools: `search`, `index_refresh`, `add_source`, `rag_status` *(historical: today there are 7 — see §2)* | opencode lists tools; `search` returns cited chunks <500ms on a fixture; token-budget asserts (≤1600 payload) in tests; `E_*` taxonomy + `INDEX_EMPTY` precedence covered (D7.3 contract tests) |
| 3 | Wizard | Atomic Rust installer end-to-end | Clean VM (no Python/Node) → installed vault + initial index + validated `mcp.servers`; idempotence (2 runs); embedder menu (D7.1) in 5 exits *(installer channel since superseded by [ADR-014](adr/adr-014-distribucion-uvx-pypi.md))* |
| 4 | Agent workflow design (blueprint) | `specs/spec-payload-vault.md` to Approved: 5 agent prompts, YAML permissions, 9 command templates, 9×4 table + conflict matrix vs the real skills inventory — pure documentation | BLUEPRINT APPROVED (SPEC.md index → Approved); matrix = 100% of inventory; zero invented skills; no legacy V2 permission fields |
| 5 | Payload + Skills audit (execution) | Literal execution of the Approved blueprint over `obsidian-workspace/` | Payload generated from blueprint; md+PDF samples; Annex A actions executed; canonical `00-resources/` (TD-8); D9 validation: permission fixtures green, methodology e2e deferred (D-P5-10/TD-31) |
| 6 | E2E Acceptance | Validate the 7 BACKLOG.md criteria on the complete system | Acceptance: evidence of the 7 criteria in docs/acceptance/ (criterion 6 with TD-36 caveat) on minimum HW (8GB CPU-only) and 10k/1k corpus; aligned product docs |
| 6.5 | Target wizard flow (H5-H11) | Installer's target state: uvx channel, full-screen TUI, version from pyproject, extended Update/Remove, device/embedder selection | **COMPLETED 2026-11-19** — ADR-014/015 + 2026-11-18 amendments Accepted; wheel via `uvx --from`, H5 on real TTY, install/update/remove e2e, `just ci` exit 0. Caveats: `uvx` from PyPI untested, Windows TTY (TD-52), Change Embedder e2e, checkout payload (TD-53) |
| 6.8 | Visible failures, bounded desinstall and honest progress | Fix 3 bugs and add 3 UX improvements ahead of `beta.3`, without deploying | **CLOSED LOCALLY 2026-11-25 — GO, undeployed** — gate: C8–C12 green + `just rust-ci` and `just quality`; bump and tag deferred to release prep |
| 6.9–6.10 | — | *(gaps — phases finished 2026-11-25/27; see §2)* | — |
| 6.12 | Console CLI wizard (7 slices S1–S7) | Retire the full-screen TUI (`ratatui`/`crossterm`) for the console (`dialoguer` + `indicatif`): V-01…V-17 menu, honest progress, scoped Ctrl+C, embedder with no preselection, `.tepochcalli/tepochcalli.toml` config, canonical `remove` | **CLOSED 2026-12-02** (ADR-019/020/021 Accepted); beta.7 prepared 2026-12-03, unpublished; detail in §2 |
| 6.14 | Model lifecycle, hot-session swap and observable failures (beta.25 field) | 2 GiB GPU: local writes never keep a model in the long-lived MCP process; swap lands in a hot session; typed, actionable failures incl. `E_INSUFFICIENT_VRAM` | **CLOSED LOCALLY · 2026-12-23/24** (beta.26 published PyPI-only 2026-12-26; no tag/Release) — CPU suites green (TD-97 flake, §2) + GTX 1050 2048 MiB GPU smoke recorded; detail in §2 and [spec-model-lifecycle](../specs/spec-model-lifecycle.md) |
| 6.15 | beta.26 field fixes and 0.1.0 release prep | Mismatch/device-failed `index_refresh()` rebuilds (ADR-034) or typed `E_INSUFFICIENT_VRAM`; large PDFs on a 2 GiB CUDA card or per-file `embed_failed`; offline snapshot pick in `Change Embedder`; MCP first-open after update; payload `permissions` on update | **COMPLETED 2026-12-29 (prepared only; no tag/Release/publish)** — S1–S6 with per-slice `just quality`/`just rust-ci`/`just md-lint` green; unified `0.1.0` in [CHANGELOG.md](../CHANGELOG.md); detail in §2 |

## 2. Phase Breakdown

> The 7 criteria of `docs/BACKLOG.md` and the additional D9 gate are documented with their evidence
> in `docs/acceptance/` and in `docs/BACKLOG.md`; the only bound FAIL is criterion 6 (TD-36).

### Completed and finished phases

| Phase | Gate or issue found | Result or solution (reference) |
| --- | --- | --- |
| 0 · completed 2026-10-21 | Clean gate: user approval | ADR-001..008 *Accepted*; frozen specs; D1-D9 unchanged |
| 4 · completed 2026-11-09 | Clean gate: BLUEPRINT APPROVED by owner freeze | 5 specs *Approved*; 40 skills; `obsidian-workspace/` intact (`cf17f31`/`2e62e60`) |
| 1 · finished | Frozen spec vs pre-1.0 cocoindex API; p95 with n=10 = maximum; splitter measures bytes; Docling estimate missed | Facts re-verified vs `cocoindex==1.0.25` (D11, no ADR/rewrite); publish n + method; TD-2 ([spec-rag-engine](../specs/spec-rag-engine.md)) |
| 2 · finished | F-T7-2 PDF bug from Phase 1; 1590-token formula vs literal JSON ~1740 | Fixed; `just ci` green; F-T7-1: formula prevails, wrapper ≤200 tested (9 fixes `d68f978`..`b21e6af`) |
| 3 · finished | Swap did not re-index; timeouts/env/RAM/permissions; F4 reported `DiskFull` with network down | 5-axis review: 29 commits, 311 passed (`b4ecaeb`); `map_fetch_error` classifies transport errors as `NetDownload` |
| 3.5 · finished | `TEPOCHCALLI_TOP_K` outside `[1,20]` broke `search`; rebased merge golden; SSRF guard in converter prefetch | Edge validation + `problems` in `rag_status.config` (`95082be`); TD-30; byte cap + timeout |
| 5 · finished | 2nd install failed in F5 (`uv venv` over existing venv; compensation deleted it); D9 e2e deferred (D-P5-10) | `uv venv --clear` + RED→GREEN (`int_install_f4_f5.rs`); TD-31 |
| 6 · finished | Criterion 6: 6.17× vs 2× bound (Δ p95 15 695 ms at 100% vs 2 543 ms at 10%); criterion 7 gaps (`url`/`.doc`/`.ppt`/scanned PDF) | Bound FAIL recorded (TD-36; [acceptance/scale-ratio.json](acceptance/scale-ratio.json)); GAP declared, margin published ([acceptance/format-matrix.json](acceptance/format-matrix.json)) |
| 6.5 · finished | Windows/`uvx` from PyPI untested; Change Embedder e2e not run; full checkout payload 19m10s | Fakes `e2e_swap`/`int_ui_menu`; caveats TD-52/TD-53 |
| 6.6 · finished | No per-file journal in the install; cumulative journal over pre-existing vault; real TTY/Ctrl+C/Windows unmeasured | Reuses `.install-intent`/`.bak`/marker/snapshot (ADR-016); limitation declared |
| 6.7 · finished | `zip` 2.6.1 with CVE-2026-115905; no wheel/binaries (TD-71); workflow never run (TD-72) | Updated to 9.8.2 ([CHANGELOG.md](../CHANGELOG.md)); caveats declared |
| 6.8 · finished | F6 degraded with no panel; `E_MODEL_INVALID` flattened causes; slow `remove_dir_all` (~51k entries), wavy bar | Panel + log + real cause (exit 0, `none_config`); bottom-up helper, 8 workers ([fix02](diagnosis/fix02-wizard-gate-modelinvalid-y-f6-silencioso.md), [fix03](diagnosis/fix03-desinstall-lento-por-venv.md); C8–C12) |
| 6.9 · finished | Double TTY owner in F6; ETA in spinner; k/j untypeable in dialogs; invisible focus | Single-watcher owner, 3 responsive zones, no-echo secrets; beta.4 bump; `just ci` 9/9 + real PTY, no deploy ([fix04](diagnosis/fix04-tui-f6-solapamiento-y-eta.md); [CHANGELOG.md](../CHANGELOG.md)) |
| 6.10 · finished | F6 deadline flattened the cause; Esc/Ctrl+C orphaned `uv`; sequential rollback took minutes | 900 s + `WizardError::Timeout` (exit 46); shared `CancelToken` + `kill(-pid)`; resumable HF cache; parallel rollback (median 15.0 s, not <5 s); beta.5 bump, gates green, no deploy ([fix05](diagnosis/fix05-regresiones-wizard-beta4.md)) |
| 6.11 · closed locally 2026-11-30 (beta.6, undeployed) | 6.10 leftovers (banner, k/j, path strip); asset 404 exhausted the download timeout; cancel waited for a key | Path strip + header state; ↑/↓/Tab navigation; `probe_asset` HEAD ~8 s (404 = exit 20, pre-write); cancel with no key wait (300.7 ms); `just rust-ci` green (565 tests); Change Embedder + HF `%` still open ([fix05](diagnosis/fix05-regresiones-wizard-beta4.md)) |
| 6.12 · closed locally 2026-12-02/04 (beta.7/beta.8 prepared, unpublished) | Full-screen TUI + preset catalog + MiniLM default vs ADR-019/020; download inherited `trust_remote_code`; unreadable config deleted on aborted swap; post-beta.7 screens stacked like a log | S1–S7: console V-01…V-18, `ratatui`/`crossterm` retired, `%` only over a real total, canonical `remove`, no-default embedders, `600` config; then common block + cleanup per transition (ADR-019 amendment 2026-12-04); `just ci` exit 0, coverage 96% ([CHANGELOG.md](../CHANGELOG.md)) |
| b9 · closed locally 2026-12-04 (beta.9 prepared, unpublished) | Spanish UI; ambiguous `Esc`; no download size/weights upfront; mute bar on pipe; journal+backup rollback (Remove >1 min) | [ADR-022](adr/adr-022-instalacion-staging-atomico.md) atomic staging, no journal/backup; English UI, filtered download, live stderr; `just ci` exit 0 (1h05m39s, TD-38 stretches noted); wheel verified — detail in [CHANGELOG.md](../CHANGELOG.md) |
| b10 · closed locally 2026-12-04 (beta.10 prepared, unpublished) | Install 22:36 + compensation 4:24; F7 without useful index; panel hid the cause; Summary overclaimed; progress/log froze; `test-engine` 300 s timeouts | Delivery by function: F7 no-index, causal panel, honest Summary, logged compensation, `VERIFY_TIMEOUT_S = 900` calibration; `just ci` exit 0 (42m48s); ≤15 min target still unmeasured — detail in [CHANGELOG.md](../CHANGELOG.md) |
| 6.13 · closed locally 2026-12-08 (beta.11 target, unpublished) | F1–F8 → per-operation `Stage` I/U/C/D/R + plural `MODEL_DIR`; HF-CLI download; auto-GC retired; leveled log + visible CUDA | S1–S7 (MODEL_DIR+payload, `uvx hf`, Install/Update/Change/Delete/Remove stages); TD-82/83/84/85 closed; per-slice `rust-ci`/`quality` green; no tag/publish — detail in [CHANGELOG.md](../CHANGELOG.md) |
| b12–b15 · closed 2026-12-10/11 | Publish betas by express owner order, no tag/push/Release | PyPI-only (b12 2026-12-10; b13–b15 2026-12-11); tag protocol (`publish.yml`/`release.yml`) intact; gates/wheels in [CHANGELOG.md](../CHANGELOG.md) |
| beta.17–beta.26 field cycles · 2026-12-15/26 | Per-cycle field observations: MCP/API reliability, latency gate + breaker (ADR-034 lineage), PDF `[extraction]` limits, TOML migration (ADR-031), `config.extraction` ceiling (ADR-030), EN docs/codebase (ADR-032/033), swap wipe-rebuild, model lifecycle (ADR-035/036, row below) | Published PyPI-only per cycle, no tag/Release (`just ci`/`coverage` omitted by owner decision from b20); per-cycle scope, verification, wheels/sha256 and residuals in [CHANGELOG.md](../CHANGELOG.md) §0.1.0, `diagnosis/fix07-beta16-field-report.md` … `fix18-beta26-field-observations.md`, and [TECH_DEBT.md](TECH_DEBT.md) |
| 6.14 · closed locally 2026-12-23/24 (in beta.26) | `embed_failed` swallowed the cause; swap not landing in the long-lived MCP (parent held the old model; rebuild preflight OOMed before wipe); opaque logging | [ADR-035](adr/adr-035-model-lifecycle-vram-y-modelo.md) + [ADR-036](adr/adr-036-retune-vram-precision-fp16.md) *Accepted*; [spec-model-lifecycle](../specs/spec-model-lifecycle.md): child-owned writes, VRAM preflight + `E_INSUFFICIENT_VRAM`, FP16 — GPU smoke GTX 1050 2048 MiB: warm search 55 ms, hot swap landed, typed refusal; TD-97 flake (green solo) |

### Pending phases

Phase-summary editing protocol:

1. When one or more new phases are established, they are written here with their summary: objective, deliverables, dependencies and gate.
2. On finishing or completing a phase, a row is added to the finished-phases table (§2) and afterwards its entry and summary are removed from this section, leaving the corresponding gap.
3. No "Closure of phase X" sections or phase summaries are created at the end of the document: the row in the finished table is the only closure record.

Template for a pending phase's summary (copy the row; it is not a real phase):

| Phase | Name | Objective | Deliverables | Dependencies | Gate (exit criterion, measurable) |
| --- | --- | --- | --- | --- | --- |
| `<N>` | `<name>` | `<objective>` | `<deliverables>` | `<dependencies>` | `<measurable gate>` |

## 3. Testing Strategy per Phase

| Phase | Tool | Scope | Success |
| --- | --- | --- | --- |
| 1–6 · completed | pytest + cocoindex runtime / fixture vault · cargo test + VM matrix · ls+grep + review · e2e smoke + D9 fixtures · TRD §6 suite | flow, MCP contracts/budgets, rollback/idempotence, blueprint, payload, criteria 1–7 | Per-phase evidence in [acceptance/](acceptance/README.md); gates in §1 |
| 6.14 | pytest fakes + structural invariants (CI CPU-only) + env-gated GPU smoke (`TEPOCHCALLI_GPU_SMOKE=1`, never CI) | local/external lifecycle, VRAM preflight, observability, hot-session swap, same-dims retention (TD-98); no `slow` markers | Closed 2026-12-23/24 (TD-97 flake, green solo) — detail in §2 |
| 6.15 | pytest fakes + stub seams (CI CPU-only) + `just rust-ci` (`int_`/`e2e_`) | gate ordering, local-CUDA OOM down-shift, offline snapshot pick + TOML preservation, first-open timeout, permissions merge | **COMPLETED** — `just quality`/`just rust-ci`/`just md-lint` green; no tag/publish; detail in §2 |

`just typecheck` (mypy `--strict`) runs in CI between `ruff format --check` and `pytest`; surface: `flow/` in Phase 1 and `flow/` + `mcp/` from Phase 2 ([CODE_STYLE.md](CODE_STYLE.md)).

### Measured time and when to run it

| Recipe | When | Measured time (reference) | Result / note |
| --- | --- | --- | --- |
| `just quality` | tactical gate, every change | 66–72 s (710 Python tests) | lint + fmt + typecheck + unit |
| `just python-test-file <pattern>` | a single test or debugging | seconds (no published measurement) | replaces the whole suite if cancelled |
| `just test-mcp-tools` | iteration on MCP tools | 13:23 (82 tests) | >10 min, informative (**TD-38**) |
| `just test-mcp-wire` | iteration on the stdio wire | 7:09 (28 tests) | within the 10 min cap |
| `just test-engine` | iteration on the flow | 15:03 (80 tests) | >10 min, informative (**TD-38**) |
| `just test-converter` | iteration on the converter | 1:15 (12 tests) | within the cap |
| `just test-acceptance` | acceptance gate | 2,3 s (10 tests) | also runs in CI |
| `just rust-ci` | every Rust change and CI | 2m45s warm (506 passed / 4 ignored) | clippy `-D warnings` + tests |
| `just bench-smoke` | integration gate | Δ 1,18 s < 10 s (cold index 39,1 s) | PASS |
| `just ci` | phase close / release prep | 20:58–45m49s; last on 2026-11-25: 1428 tests | **forbidden in CI** |
| `just coverage` | once at phase close | 50m46s / 97 % | local, absent from `ci`; `fail_under = 95` |
| GitHub Actions CI | PR + push to `develop`/`main` | gitleaks 8–11 s · python 1m45–2m11 · rust 2m35–3m45 | `timeout-minutes: 10` per job |

Module suites only report their time (with no failing gate); `mcp-tools` and `engine` exceed the informative 10 min cap (**TD-38**). Do not mark tests `slow`: the cost is spread between integration and e2e.

### Coverage

`just coverage` is the only honest figure: it instruments subprocesses (`refresh`, `verify`) via `sitecustomize` + `[tool.coverage.run] parallel`; bare `pytest --cov` under-measures. Scope: `source = ["tepochcalli_flow", "tepochcalli_mcp"]`. **Local only**, once at phase close — never in `ci` or GitHub Actions ([TECH_DEBT.md](TECH_DEBT.md) Q-2).

## 4. Formal Technical Reviews (FTRs)

| Gate | Date | Result | Effect / caveats |
| --- | --- | --- | --- |
| Phase 0→1 | 2026-10-23 | Green: D1-D9 coherent, 95 links, 12 mermaid, lint 420→420 | `spec-rag-engine`/`spec-embeddings` *Approved*; user approval |
| Phase 2→3 | 2026-10-27 | Green: 4 wire contracts, 5 `E_*`, recorded e2e | `spec-mcp-server`/`spec-markitdown` *Approved* |
| Phase 3→4 | 2026-10-28 | Green: CP-A..D (6/6) + local suite | `spec-installer-wizard` *Approved*; caveats: no CI matrix/release, Windows untested |
| Phase 4→5 | 2026-11-04 / 2026-11-09 | Green + freeze 40 (`cf17f31`/`2e62e60`) | 5 payload specs *Approved*; payload intact |
| Phase 5→6 | 2026-11-09 | Checklist with D-P5-10 caveat | Methodology e2e deferred (TD-31) |
| Phase 6.5 | 2026-11-19 | Entry and closure gates met | Local wheel and H5 on a real TTY; TD-52/TD-53 caveats, `uvx` from PyPI untested |
| Phase 6.6–6.8 | — | No formal FTR | 6.6/6.7 with internal checkpoints; 6.8 with C8–C12 and local GO undeployed |

## 5. Risk Management

| Risk | Prob | Impact | Mitigation | Contingency |
| --- | --- | --- | --- | --- |
| Broken cocoindex/lancedb bump | med | high | pins, CI with lock, thin layer TD-1 | downgrade pin; target migration (ADR-002) |
| Criterion 3 fails on minimum HW | med | critical | per-stage budget (spec-mcp-server), ANN tuning | default top_k 3 + light re-ranking; review ADR-006 (dimension) |
| Complex multi-OS wizard | med | high | early CI matrix (Phase 3), `--resume` | Windows in v1.1 if it blocks (Linux/macOS first) |
| Skills audit touches now-forbidden `.opencode/` | low | medium | design (Phase 4) proposes via blueprint; execution (Phase 5) authorized; never in the parent repo | keep the current inventory + TD-7 note |
| Phase renumbering introduces cross-reference staleness | med | low | per-wave grep audit (D10 tax; rev. 3 applies it); refs in frozen ADRs are REPORTED, not edited | fix refs in the same wave; record in `CHANGELOG.md` |
| Invalid/wrong custom HF model chosen (D8) | med | medium | test-embed gatekeeper + D8.2 badges + warn-never-block (D8.3) | fast swap via `uvx tepochcalli config embedder` (D8.4) with no reinstall |

## 6. Progress Metrics

* Refresh Δ-time p95, search latency p95, tokens/query p95 — post-installation on fixtures, trend per release.
* Done per layer: flow (correct rows) → server (contract) → wizard (clean VM) → design (Approved blueprint) → payload (golden e2e) → acceptance (docs/acceptance/).

## 7. Schedule and Milestones

* Milestones: M0 (approved specs) → M1 live index → M2 agent cites → M3 one command installs everything → M4 workflow blueprint Approved (design) → M5 clean payload → M6 v1.
* No committed dates (individual project); dependency order as the Phases graph above.

## 8. Change Control and Lessons Learned

* Any deviation from a contract = new ADR (Accepted immutability).
* Scope changes only with user approval; recorded at the end of this document.
* Lessons learned: bench failures, platform surprises and gate closures, consolidated below.

### Lessons learned (consolidated)

| Phase / date | Lesson learned | Application / reference |
| --- | --- | --- |
| Contract vs reality (Phase 1, D10/D11) | A frozen spec can drag a dead pre-1.0 API; pre-D10 "Phase 5" meant today's Phase 6 | Re-verify API facts vs the pinned version even with the contract frozen (D11: `cocoindex setup` does not exist, read `cocoindex update`); *Accepted* ADRs are not re-edited |
| Measured, not estimated (Phase 1, 3.5) | Estimates miss real cost; unmeasured items read as measured | Hierarchy `measured > estimated > declared`; publish n + method; write unmeasured as unmeasured (TD-2; ADR-011 diet figures, TD-30) |
| Gates and benches by design (Phase 1) | A gate cannot depend on a later task; p95 with n=10 is the maximum; `RecursiveSplitter` measures bytes (1536/192) | Put the test where its dependency exists (demonstrated RED); separate measurement from `slow` |
| Platform/tooling surprises (Phase 1) | fuseblk/NTFS drops the execute bit and `edit` may report success with no persistence; ruff field is `extend`, not `extends`; a hermeticity flag must be checked as set | Re-read after editing; invoke with `python -m` (D17); `extend-exclude` of `.opencode/`; 6.x cache slug in `model_cache.py` |
| Verify independently (Phase 3) | A subagent's green report does not replace one's own verification | Re-run on a clean target (clippy E0432, 7 call sites; `b4ecaeb`) |
| Fixture integrity (Phase 3.5) | A rebased fixture turns a test into a tautology (merge golden compared the payload with itself) | TD-30; a golden must diff against a known-good baseline |
| Closure discipline (Phase 3.5) | — | An approved FTR closes the phase (ADR-009/010/011 *Accepted*; 4 specs definitive) |
