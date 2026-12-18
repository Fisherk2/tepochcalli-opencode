# tasks/plan.md — beta.20

## Phase 6.14 (beta.20) — Pins-first: total refresh, bounded API batching, honest 429 and Update with no deferred flip

> Source: full report of the multi-agent-systems-architect, transcribed in this section, on the
> beta.19 field diagnosis ([docs/diagnosis/beta19-field-report.md](../../docs/diagnosis/beta19-field-report.md)).
> Decisions frozen in the report: closed order **S-pins → S-batch → S-gate429 → S-update →
> S-close**; native API batch **64** of the op, approved by the owner at CP-B20-2 (SP1 green: Go
> accepts 128; SP4: fixed internal `max_batch_size=64`, no parameter); ADR-029 is born *Proposed* at T10 and only becomes *Accepted* by owner FTR at CP-B20-2;
> SP1 is executed **only by the owner, with his key**, and does not block. Permanent rules: Justfile-first,
> `CARGO_TARGET_DIR` under `/tmp/opencode/`, nothing in the background, commit ≤72 columns + trailer,
> an *Accepted* ADR is not re-edited, no tag, no Release, no PyPI and no `push` in this phase.
>
> This plan **does not authorise execution**: it describes, breaks down and verifies. Execution stays blocked
> at **CP-B20-2** (with no owner FTR on ADR-029/FZ-1…FZ-4 there is no relock, T11) and at **CP-B20-6**
> (with no express OK: neither README, nor tag, nor Release, nor PyPI, nor `push`). The executable list lives in
> `tasks/todo.md` §beta.20.

### §0 — Verified data

| Piece | Datum | Consequence in the plan |
| --- | --- | --- |
| `specs/spec-rag-engine.md` | 494 lines | <500 band: FZ-2 first contracts ≥ amendment lines + ≥10 margin; `wc -l` <500 in the same task |
| `specs/spec-mcp-server.md` | 487 lines | <500 band: FZ-1 first contracts ≥ amendment lines + ≥10 margin; `wc -l` <500 in the same task |
| `specs/spec-embeddings.md` | 493 lines | <500 band: FZ-3 first contracts ≥ amendment lines + ≥10 margin; `wc -l` <500 in the same task |
| `specs/spec-installer-wizard.md` | 493 lines | <500 band: FZ-4 first contracts ≥ amendment lines + ≥10 margin; `wc -l` <500 in the same task |
| `specs/spec-vault-structure.md` | 321 lines | Out of FZ: the marker lives in the existing `.tepochcalli/`, no layout change |
| `app_chunks.py` | 499 lines | S-batch adds no net lines: helper to a new module or contract <480 |
| `app.py` | 813 lines | 701–1000 band with warning: prefer new module `latency_gate.py` |
| `config.py` | 669 lines | 501–700 band: only punctual mappings (T22), no growth beyond the band |
| `installer_venv.rs` | 1226 lines | >1000: **DO NOT grow**; the marker lives in the new module `installed_extra.rs` |
| beta.19 mirror bump | 16 exact files | T25's exact list comes from `413c5f9`; diagnosis histories are not touched |
| ADR-029 | Does not exist | Created *Proposed* at T10; *Accepted* only by owner FTR at CP-B20-2 |

### Dependency graph and parallelisms

```mermaid
graph TB
    SP1["SP1 probe batch gateway (owner only, with his key)"]
    SP2["SP2 real pin cancellation (scratch)"]
    SP3["SP3 num_retries=0 on pinned litellm (scratch)"]
    SP4["SP4 cocoindex 1.4.0 private imports (scratch)"]
    SP5["SP5 torch 2.15 indexes and CC ranges (scratch)"]
    SCRATCH["T00 scratch harness /tmp/opencode (repo untouched)"]
    SCRATCH --> SP2
    SCRATCH --> SP3
    SCRATCH --> SP4
    SCRATCH --> SP5
    SP2 --> FZ1["FZ-1 spec-mcp-server (429 gate and search)"]
    SP3 --> FZ1
    SP2 --> FZ2["FZ-2 spec-rag-engine (batch and gate bound)"]
    SP4 --> FZ3["FZ-3 spec-embeddings (hub 2.x, litellm, torch)"]
    SP5 --> FZ3
    SP5 --> FZ4["FZ-4 spec-installer-wizard (marker, V-19, HF_PIN, uv)"]
    SP4 --> FZ5["FZ-5 ADR-029 Proposed (refines ADR-011/018/020/027/028)"]
    SP5 --> FZ5
    FZ1 --> CPB["CP-B20-2 owner accepts ADR-029 (blocks the relock)"]
    FZ2 --> CPB
    FZ3 --> CPB
    FZ4 --> CPB
    FZ5 --> CPB
    CPB --> PINS["S-pins T11-T19 (uv in a separate commit at the end)"]
    PINS --> BATCH["S-batch T20 (native batch 64, Python)"]
    PINS --> GATE["S-gate429 T21-T22 (Python, after S-batch: shares app.py and embedder.py)"]
    PINS --> UPD["S-update T23-T24 (Rust, independent in parallel)"]
    SP1 -.-> B64["SP1 green (Go accepts 128): native batch 64 approved at CP-B20-2"]
    BATCH --> CLOSE["S-close T25-T27"]
    GATE --> CLOSE
    UPD --> CLOSE
```

Parallelisms:

* SP2 ∥ SP3 ∥ SP4 ∥ SP5 (distinct seams, scratch worktree each); SP1 asynchronous from the owner, does not
  block.
* FZ-1…4 in parallel per file; FZ-5 after SP4/SP5 and FZ-1…4; CP-B20-2 blocks S-pins.
* S-update Rust ∥ S-batch→S-gate429 (Python) after S-pins: zero common files; S-batch→S-gate429
  sequential (they share `app.py` and test-engine).
* `uv` in a separate commit at the end of S-pins (T19, after T11–T18 green).

### Tasks T00–T27

Per-task format, like §4's slices: objective/instructions, acceptance, verification and
files. Checkpoints CP-B20-1…6 appear between the closing groups.

#### T00 — Scratch harness spikes

**Objective/Instructions.** Worktree `/tmp/opencode/beta20-<SPn>` @`da21160`, `just` recipes from
scratch, raw `uv`/`cargo`/`python` forbidden in the main repo, no reading a TOML with `api_key`
(dummy via env), remove the worktree on close. **Acceptance:** empty status. **Verification:**
empty `git status --porcelain`. **Files:** no versioned files.

#### T01 — SP2 real pin cancellation

**Objective/Instructions.** Fake embed sleeping beyond the window (18276 ms class); `wait_for(threshold)`
over the gate's `await` (`app.py:275-295`, op `app.py:222-225`); measure whether it cancels the HTTP or abandons the
wait (contrast `shield` at `embedder.py:369-380`); binary verdict recorded (execution bound
vs response bound); repeat the micro-measurement after the relock to 1.4.0 at T17/T21.
**Verification:** in scratch, `just python-test-file` with the spike's pattern. **Files:** only
scratch, no versioned files.

#### T02 — SP3 `num_retries=0` on pinned litellm

**Objective/Instructions.** Read op `backend.py:268-273` (`timeout=120`) with `num_retries=0` via
`LiteLLMEmbedder` kwargs, fake 429: does `RateLimitError` emerge on the first attempt? On litellm 1.110.4
**and** on target 1.113.5; eligibility 3a/3b by version; if 3a fails on target, FZ-1 freezes 3b
(probe-type direct `embedder_probe.rs:63-90`, resilience loss + D59 exception). **Files:**
scratch only.

#### T03 — SP4 private imports cocoindex 1.4.0

**Objective/Instructions.** In scratch, rise only `cocoindex` (`just payload-lock` + `python-sync`),
import the flow (`app.py:62-63` `DeadlineExceededError`/`default_env_loop`) and run the gate/breaker
suites. **Acceptance:** the paths exist, or exact list of new paths for FZ-3/ADR-029/T17.
**Files:** scratch only (lock discarded upon worktree removal).

#### T04 — SP5 torch indexes

**Objective/Instructions.** Query `download.pytorch.org/whl/{cpu,cu126,cu130,rocm7.14}` without
downloading wheels; extra→version table (expected divergent: `cpu`/`rocm714` 2.15.0, `cu126`/`cu130`
stay 2.14.1) + compute-capability ranges for FZ-3. **Files:** scratch only; the table travels to
FZ-3/FZ-5 as data, not as a file.

#### T05 — SP1 gateway batch probe (owner only)

**Objective/Instructions.** Batch 64/128 probe against the gateway **with the owner's key**, which
returns only accepts/rejects; agents never run it nor see the credential; it does not block (the
start is native batch 64). **Files:** none; the noted result is accepts/rejects, no secret.

**CP-B20-1** · spike report with no secrets · SP1 green (Go accepts 64/128; OpenRouter 429 inconclusive) · empty `git status
--porcelain` · worktrees removed · no commit.

#### T06 — FZ-1 `spec-mcp-server` (487 lines today)

**Objective/Instructions.** Contract first; single-shot gate amendment,
`cause ∈ {latency_gate, rate_limited}` with no new `E_*`, bound per the declared SP2 verdict,
`search` 3a/3b per SP3, and remove the falsified D-GATE2 claim (`:430`). **Acceptance:** `wc -l`
<500 and the amendment names SP2/SP3. **Verification:** `just md-lint` + `wc -l`. **Files:**
`specs/spec-mcp-server.md`.

#### T07 — FZ-2 `spec-rag-engine` (494 lines today)

**Objective/Instructions.** Contract first; native batch 64 over the op's batcher
(fixed internal `max_batch_size=64`, no parameter), `max_inflight=4` intact, breaker/digest/
`_EmbedPhaseError` preserved, breaker counts batches W=3, local intact, gate bound (`:482`)
corrected; batch 64 approved by the owner at CP-B20-2 (SP1 green, Go accepts 128). **Acceptance:**
`wc -l` <500. **Verification:** `just md-lint` + `wc -l`. **Files:** `specs/spec-rag-engine.md`.

#### T08 — FZ-3 `spec-embeddings` (493 lines today)

**Objective/Instructions.** Contract first; litellm 1.113.5 (ADR-029), hub 2.7.0 in venv + `HF_PIN`
(`hf_cli.rs:30`), divergent torch per SP5, mypy 2.4.1 `--strict`, sentence-transformers 6.3.0 /
transformers 5.27.1, cocoindex 1.4.0 conditioned on SP4, declared gateway risk as unverified.
**Acceptance:** `wc -l` <500. **Verification:** `just md-lint` + `wc -l`. **Files:**
`specs/spec-embeddings.md`.

#### T09 — FZ-4 `spec-installer-wizard` (493 lines today)

**Objective/Instructions.** Contract first; persisted effective extra (marker in `.tepochcalli/` or
derived from the present torch; re-probe if missing or mismatched), U5 reuse, V-19 announces the flip, re-probe
only on Install/explicit change, `config embedder` TOML/marker only (never venv sync), uv
0.13.16 in a separate commit with quirk re-verification. **Acceptance:** `wc -l` <500.
**Verification:** `just md-lint` + `wc -l`. **Files:** `specs/spec-installer-wizard.md`.

#### T10 — FZ-5 ADR-029 *Proposed*

**Objective/Instructions.** Create `docs/adr/adr-029-refresco-pins-beta20.md` with the repo's
template (diagnosis §D context, target table per surface, torch divergence from SP5, cocoindex
conditioned on SP4, OSV/toolchain gaps, triggers); *Proposed* row in the Decision Index of
`docs/ARCHITECTURE.md`; refines ADR-011/018/020/027/028 without re-editing them; no pin touched.
**Verification:** `just md-lint`. **Files:** the new ADR + `docs/ARCHITECTURE.md` (the row only).

**CP-B20-2 ⛔** · green `just md-lint` · `wc -l` <500 ×4 specs · **question to the owner: does he accept
ADR-029 (Proposed→Accepted) and FZ-1…FZ-4?** With no FTR there is no T11; acceptance is recorded in the ADR
(date + FTR) in the documentary batch's closing commit.

#### T11 — maturin 1.16.0 ×3

**Objective/Instructions.** Pin at the three sites (`crates/.../pyproject.toml:9`, `Justfile:463`,
`wheels.yml:69`) in a single commit; re-probe the `Justfile:458-462` shortcut twice (note
the later removal if it no longer fails, not in this commit). **Verification:** `just rust-wheel-verify` +
`just rust-ci`. **Files:** `crates/tepochcalli/pyproject.toml`, `Justfile`,
`.github/workflows/wheels.yml`.

#### T12 — hub 2.7.0 venv + `HF_PIN`

**Objective/Instructions.** Via sentence-transformers 6.3 / transformers 5.27 (constraint
`hub>=2.4,<3` if resolving asks for it), `HF_PIN` of `hf_cli.rs:30` (+ `:4,78`, tests `:337,359,379`) to
2.7.0; re-verify `snapshot_download`/CLI against the 2.x doc (Context7 `huggingface_hub`).
**Verification:** `just python-sync`, `just payload-lock-check`, `just rust-test-filter
model_download`, `just quality`. **Files:** payload lock, `crates/tepochcalli/src/adapters/
hf_cli.rs`.

#### T13 — ruff 0.17.7 double pin

**Objective/Instructions.** `Justfile:47` (uvx) + dev in `pyproject.toml` in the same commit; the
findings are corrected in the commit or the pin is reverted, never a lone pin. **Verification:**
`just python-lint` + `just python-fmt-check`. **Files:** `Justfile`, `pyproject.toml` (dev).

#### T14 — divergent torch per SP5

**Objective/Instructions.** `cpu`/`rocm714` → 2.15.0, `cu126`/`cu130` stay 2.14.1, rocm 7.14.1;
only the `cpu` extra is verifiable on this machine (gap declared in the commit and in ADR-029).
**Verification:** `just payload-lock` (full diff inspected), `just python-sync`,
`just bench-smoke`, `just test-engine`. **Files:** payload lock (torch extras).

#### T15 — litellm 1.113.5 + floors

**Objective/Instructions.** litellm `>=1.113.5,<1.114` + `filelock`/`soupsieve>=4`/
`otel>=1.45.2`/`pillow>=13` floors at §D's latest versions (authorised by *Accepted* ADR-029).
**Verification:** `just payload-lock` diff, `just python-sync`, `just test-mcp-tools`,
`just test-mcp-wire`. **Files:** payload lock.

#### T16 — dev: mypy 2.4.1 + pytest/coverage/xdist

**Objective/Instructions.** `mypy==2.4.1` + pytest/coverage/xdist at their latest versions; if
`--strict` breaks, correct annotations in the same commit (no overrides) or revert mypy leaving
a record in ADR-029; never relax the gate. **Verification:** `just python-typecheck` +
`just python-test-unit`. **Files:** `pyproject.toml` (dev) and, only if it breaks, annotations in
`flow/` + `mcp/`.

#### T17 — cocoindex 1.4.0 + markitdown 0.1.10

**Objective/Instructions.** SP4's paths at `app.py:62-63` if applicable; transitive lancedb/pyarrow
inspected; mcp 2.3.0 is kept; re-run SP2's micro-measurement on 1.4.0.
**Verification:** `just quality`, `just test-converter`, `just test-engine`, `just test-mcp-tools`,
`just test-mcp-wire`. **Files:** payload lock, `app.py` only if SP4 demands it.

#### T18 — Rust crate by crate

**Objective/Instructions.** One `just rust-update <crate>` per call watching the delta: signal-hook
0.4.6 (SIGINT-route test exit41), sha2 0.11.3 (uv SHA, eliminates the duplicate), sysinfo 0.40.5,
ureq 3.6.0 (+rust-smoke), the rest in range touching no `Cargo.toml` (dialoguer/tar/tracing*/flate2/
serde_json/zip); majors in their own commit with a targeted test. **Verification:** `just rust-ci` per
major + close `just rust-ci`, `just rust-smoke`, `just third-party`. **Files:** `Cargo.toml` +
`Cargo.lock` per crate; each crate singly revertible.

#### T19 — uv 0.13.16 in a separate commit

**Objective/Instructions.** After T11–T18 green: wizard download pin + comments
`Justfile:23-27,41-42`; re-verify the `UV_PROJECT_ENVIRONMENT` quirk (remove it only with evidence,
in the same commit). **Verification:** `just quality`, `just rust-ci`, `just rust-smoke`.
**Files:** wizard pin + `Justfile`.

**CP-B20-3** · `just quality` · `just test-converter` · `just test-engine` · `just rust-ci` ·
`just rust-wheel-verify` · `just payload-lock-check` · `just bench-smoke` · `just third-party`
with no residual diff.

#### T20 — S-batch (native batch 64)

**Objective/Instructions.** At `app_chunks.py:276-277`: launch `embed()` with no immediate await and
harvest in chunk order; prior breaker (`:252-254`), digest (`:280-284`), `_EmbedPhaseError`
(`:297-298` / `app.py:508-523`) and `max_inflight=4` intact; the breaker counts batches; 64-windows
over the op's internal batcher (fixed `max_batch_size=64`, no parameter); extract helper to a new
module or contract (do not exceed 500 without justification); local intact. **Acceptance:** sequential-vs-batched
golden (shuffled fake) with identical payloads/order/digest + fake requests =
`ceil(n/64)`; the pin's batcher runs the first `embed` of each window inline and groups the rest
(golden measurement `[1,63]` per window; 150 chunks ⇒ 6 requests); `requests` field ≤~160 tokens with
intact token invariants. **Verification:** `just python-test-file embed` (new test
`test_batch_embed_beta20.py` or extension of `test_embed_breaker_beta19.py`), `just test-engine`,
`just quality`, `just bench-smoke`. **Files:** `app_chunks.py` (+ new module if the helper exits).
**Rollback:** commit revert.

#### T21 — S-gate429 single-shot gate

**Objective/Instructions.** At `app.py:249-295`: a 429 on the first attempt aborts with
`cause=rate_limited` consuming no slowness attempts; `wait_for` per the SP2 verdict (if it only
abandons the wait, declared response bound and residual HTTP in log, never silence); slowness,
3 attempts ≤30 s + declared overhead; mandatory fakes: in-flight 18276 ms and immediate 429 with 1
attempt and 0 files (the current fake of `test_latency_gate_beta18.py:56-62` is insufficient);
prefer new module `latency_gate.py` (`app.py` has 813 lines). **Acceptance:** `attempts_ms`
never exceeds the bound. **Verification:** `just python-test-file latency_gate`,
`just test-mcp-tools`, `just test-mcp-wire`, `just quality`. **Files:** `app.py` or the new
module `latency_gate.py`.

#### T22 — S-gate429 `search` 3a/3b

**Objective/Instructions.** 3a: `num_retries=0` passthrough (`embedder.py` / `backend.py:268-273`) if
SP3 enables it, and `provider_cause_token` (`config.py:385-399`) maps `rate_limited`; otherwise, 3b
probe-type direct (`__main__.py:464-468` / `embedder_probe.rs:63-90`) with the declared
resilience/D59-exception loss; no new `E_*` (`INTERNAL` + `details.cause`).
**Acceptance:** fake 429 ⇒ `rate_limited` in seconds (assertion on attempts) and bit-identical success.
**Verification:** `just python-test-file search`, `just test-mcp-tools`,
`just test-mcp-wire`, `just quality`. **Files:** `embedder.py`, `backend.py` or the 3b route,
`config.py`.

**CP-B20-4** · `just quality` · `just test-engine` · `just test-converter` · `just test-mcp-tools` ·
`just test-mcp-wire` · green golden · separate T20/T21/T22 commits.

#### T23 — S-update effective-extra marker

**Objective/Instructions.** New module `crates/tepochcalli/src/application/installed_extra.rs`
with the deep seam `effective_extra(vault)` / `record_sync(vault, extra)`: persists the installer's sync
extra under `.tepochcalli/` **or** derives it from the present torch; missing or incoherent marker
⇒ re-probe; `update.rs:379` (U5) consumes `effective_extra`; Install
(`cli/install_venv_deps.rs:125`) records the marker; do **NOT grow** `installer_venv.rs` (`sync_extra
:84-103` stays as a mere call). Optional fixture: reuse
`crates/tepochcalli/tests/e2e_desinstall_large_venv.rs` (large/divergent venv) with no new file.
**Acceptance:** Update with no embedder change ⇒ 0 uninstall/install of torch. **Verification:**
`just rust-test-filter update`, `just rust-ci`, `just rust-smoke`. **Files:** the new module,
`update.rs`, `cli/install_venv_deps.rs` (the call only). **Rollback:** delete the marker ⇒ re-probe,
or commit revert.

#### T24 — S-update V-19 visible flip

**Objective/Instructions.** If the effective extra ≠ desired, show «cu126 → cpu: the environment is
reinstalled» + qualitative cost before U5 (`update.rs:328-329`, panel `installer_venv.rs:876-898`);
`config embedder` TOML/marker only (grep: sole callers of `run_deps_sync` = Install and U5);
vendor/CC re-probe only on explicit change or invalid marker (`update.rs:332-334,376-378`).
**Acceptance:** test with fake `Ui` capturing the panel (pattern `:729,847-898`). **Verification:**
`just rust-test-filter update`, `just rust-ci`. **Files:** `update.rs`, panel in `installer_venv.rs`.

**CP-B20-5** · `just rust-ci` · `just rust-smoke` · §A field acceptance (Update on a divergent vault
with no embedder change ⇒ 0 torch flip).

#### T25 — Mirror bump `0.1.0-beta.20`

**Objective/Instructions.** Exact list of `413c5f9` (16 files):
`.github/ISSUE_TEMPLATE/bug_report.yml`, `.github/workflows/release.yml`, `CHANGELOG.md`,
`CONTRIBUTING.md`, `Justfile` (incl. `:564`), `THIRD-PARTY.md` (via `just third-party`),
`crates/Cargo.lock` (via `just rust-lock`), `crates/Cargo.toml`,
`crates/installers/install.ps1`, `install.sh`, `src/adapters/embedder_v12.rs`, `ui_progress.rs`,
`src/application/installer_venv.rs` (the literal only), `tests/e2e_progress_pty.rs`, payload
`pyproject.toml`, `uv.lock` (via `just payload-lock`). Diagnosis histories are not touched.
**Acceptance:** `git grep beta.19` only in histories. **Verification:** `just payload-lock-check`.

#### T26 — CHANGELOG §`[0.1.0-beta.20]`

**Objective/Instructions.** New section in `CHANGELOG.md`; README only if CP-B20-6 expressly authorises
it (2 literal insertions from the diagnosis's §Benchmarks); otherwise, deferred `[!]` non-blocking.
**Acceptance:** tag == `Cargo.toml` == CHANGELOG guard with no tag created. **Verification:**
section `grep`, `just md-lint`. **Files:** `CHANGELOG.md` and, only with OK, `README.md`.

#### T27 — Review and local close

**Objective/Instructions.** `code-reviewer` review with no blockers → full local `just ci`
(20:58–45m49s measured, foreground and chunked) → once `just coverage` (≥95 %) → `just md-lint` +
`just mermaid-check`. Nothing published.

**CP-B20-6 ⛔** · ci/coverage green locally · **questions to the owner: does he authorise README? Express OK of
publication (contractual tag or PyPI-only via `just pypi-publish-beta`) or deliver unpublished?**
With no express OK: neither tag, nor Release, nor PyPI, nor `push`.

### Assignment: subagents, skills and tools

All tasks: `AGENTS.md` + `docs/CODE_STYLE.md` conventions + FZ specs; external resources:
PyPI, crates and indexes quoted in diagnosis §D. «sec» = sequential; «∥» = in parallel.

| Task | Subagent / mode | Key skills | Tools / resources |
| --- | --- | --- | --- |
| T00 | `git-workflow-manager` · sec | `git-workflow-and-versioning` | scratch worktrees, `git status --porcelain` |
| T01 | `python-pro` + `test-engineer` ∥ | `debugging-and-error-recovery`, `doubt-driven-development` | Context7 `cocoindex`; `just python-test-file` in scratch |
| T02 | `python-pro` ∥ | `source-driven-development`, `error-handling-patterns` | Context7 `litellm` |
| T03 | `dependency-manager` → `python-pro` ∥ | `dependency-audit` | payload-lock in scratch |
| T04 | `dependency-manager` ∥ | `dependency-audit` | PyTorch indexes (`download.pytorch.org`) |
| T05 | THE OWNER ∥ asynchronous | — | his gateway key; agents never see it |
| T06–T09 | `docs-writer` ∥ per spec | `documentation-and-adrs`, `spec-driven-development` | `just md-lint`, `wc -l` |
| T10 | `docs-writer` + `dependency-manager` · sec | `documentation-and-adrs`, `spec-driven-development` | repo ADR template; Decision Index |
| T11 | `rust-engineer` | `rust-best-practices` | `just rust-wheel-verify`, `just rust-ci` |
| T12 | `dependency-manager` + `rust-engineer` | `source-driven-development` | Context7 `huggingface_hub`; `just payload-lock-check` |
| T13 | `dependency-manager` | `clean-code` | `just python-lint`, `just python-fmt-check` |
| T14 | `dependency-manager` | `dependency-audit` | `just payload-lock` (diff), `just bench-smoke`, `just test-engine` |
| T15 | `dependency-manager` | `dependency-audit`, `security-and-hardening` | `just payload-lock` diff; `just test-mcp-tools`, `just test-mcp-wire` |
| T16 | `python-pro` | `test-driven-development` | `just python-typecheck`, `just python-test-unit` |
| T17 | `dependency-manager` → `python-pro` | `source-driven-development` | `just test-converter`, `just test-engine`; Context7 `cocoindex` |
| T18 | `rust-engineer` + `test-engineer` (majors) | `rust-best-practices`, `error-handling-patterns` | `just rust-update` one per crate; `just rust-ci`, `just rust-smoke`, `just third-party` |
| T19 | `dependency-manager` / `rust-engineer` | `bash-defensive-patterns` | `just quality`, `just rust-ci`, `just rust-smoke` (own commit) |
| T20 | `python-pro` + `test-engineer` | `test-driven-development`, `error-handling-patterns`, `observability-and-instrumentation` | `just python-test-file embed`, `just test-engine`, `just bench-smoke` |
| T21 | `python-pro` + `test-engineer` | `test-driven-development`, `doubt-driven-development` | `just python-test-file latency_gate`; `just test-mcp-tools`, `just test-mcp-wire` |
| T22 | `python-pro` | `error-handling-patterns`, `security-and-hardening` | `just python-test-file search`; `just test-mcp-tools`, `just test-mcp-wire` |
| T23 | `rust-engineer` ∥ | `rust-best-practices`, `api-and-interface-design` (seam) | `just rust-test-filter update`, `just rust-ci`, `just rust-smoke` |
| T24 | `rust-engineer` + `test-engineer` | repo conventions | `just rust-test-filter update`, `just rust-ci` |
| T25 | `git-workflow-manager` | `git-workflow-and-versioning` | `just payload-lock-check` |
| T26 | `docs-writer` | `changelog-generate` | `just md-lint`, section `grep` |
| T27 | `code-reviewer` → `git-workflow-manager` | `code-review-and-quality` | `just ci`, `just coverage`, `just md-lint`, `just mermaid-check` |

### Risks and mitigations

| Risk | Mitigation in the plan |
| --- | --- |
| The gateway rejects arrays <64 (SP1 green measured 64/128: Go accepts 128) | Native batch 64 approved at CP-B20-2; on rejection, native op fallback and the rejection is visible, never silent |
| cocoindex 1.4.0 moves private paths | SP4 is measured before the relock (T03); revert by commit at T17 |
| mypy 2 breaks `--strict` | Correct annotations in the same commit or revert the pin with a record in ADR-029; never relax the gate |
| CUDA/ROCm torch unverifiable on this machine | SP5 fixes versions by indexes; gap declared in ADR-029 and at T14 |
| Stale marker after a GPU change | Derived from the present torch and re-probed if missing or mismatched (T23) |
| `wait_for` abandons instead of cancelling | The response bound is declared in FZ-1 per the SP2 verdict (T01/T21) |
| Relocked-tree OSV unverified | Gap declared in ADR-029 §D; no OSV coverage that was not measured is claimed |

### Interface seat

`installed_extra` is a deep module behind the `effective_extra` / `record_sync` seam, with two
adapters (persisted marker, derived from the present torch); the test crosses the same interface as
`update.rs` without opening `installer_venv.rs`. The op's batcher is the existing adapter (Adapter
pattern): S-batch changes how it is invoked, it creates no new transport. The single-shot gate (T21/T22)
is the guard aborting at the first 429 with `cause=rate_limited`, with no new `E_*`.
