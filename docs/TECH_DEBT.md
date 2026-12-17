# Technical Debt Register — Tepochcalli v1

**Date:** 2026-10-21 | **Author:** Architect (interview /spec) | **Status:** Active.

Known debt accepted when designing the system. Each entry: description, why it exists, cost if ignored, and action/oracle to pay it.

> Status at 2026-12-11: **60 pending** and **31 completed**. Measured recount over the `| TD-` rows of each section; debt marked "Bounded" or partially paid counts as pending. The pending table is ordered from highest to lowest complexity (L → M → S).

## Completed technical debt

| ID | Debt | Closure (date and evidence) |
| --- | --- | --- |
| TD-1 | Own flow+MCP glue with contract tests and golden vault | 2026-10-27 Phase 2: "Paid"; 404 tests, thin layer via `ChunkReader` |
| TD-2 | PDF/docx cost outside the 30 s Δ | 2026-11-12 T2: CLOSED A+B; 335 pages = 50,6 s; progress on `stderr` |
| TD-3 | Model change requires re-index; detection and command | 2026-10-28 T17: closed; real `reindex --confirm`, 16 e2e tests |
| TD-8 | Folder alias `00-Resources`/`01-Tasks` vs canonical | 2026-11-13: extended and resolved; exact case in flow/payload/wizard |
| TD-13 | Citation not re-verified against the live file | 2026-11-13 T7: CLOSED; `--spot-check` 6/6, exit 1 on edit |
| TD-15 | No retrieval-relevance eval | 2026-11-12 T3: CLOSED; recall@5 = 1.00 (10/10), 20 notes |
| TD-16 | Read path with no retries on LiteLLM failure | 2026-11-03 T6: CLOSED; `LiteLLMEmbedder` with backoff (D56) |
| TD-18 | Duplicated config/JSON readers in the wizard | 2026-10-29: PAID; single set in `text.rs`, +692/−836 |
| TD-26 | D42: index roots travelled per call | 2026-11-03: Closed; persistent `INDEXER_DIR`, `index_refresh()` with no args |
| TD-27 | D54: PDF with no heading hierarchy | 2026-11-13 T10: CLOSED; reaffirmed, 0/6 303 citations with heading |
| TD-28 | `embedder_menu.rs` at 894 lines | 2026-11-13 T11-a: CLOSED; 298 + 4 flat modules, 178 literals |
| TD-29 | `require_local_model` only saw a non-empty directory | 2026-11-13 T11-b: CLOSED; `snapshot_defect`, 4 tests |
| TD-30 | Rebased merge fixture (compares the payload with itself) | 2026-11-09: CLOSED; synthetic merge D-P5-9, 875-file idempotence |
| TD-33 | Revised payload format (ADR-012) undocumented | 2026-11-11: paid in the wave; ADR-012 + 4 specs + SPEC.md |
| TD-45 | One-version divergence Cargo vs pyproject | 2026-11-19 T1: CLOSED; both at canonical `0.1.0` |
| TD-46 | ADR-014/015 Proposed and deps unapproved | 2026-11-19 T0/T1: CLOSED; Accepted + maturin/ratatui/crossterm |
| TD-47 | `device` drift: presets with no field and swap overwrites it | 2026-11-19 T4: CLOSED; `Preset.device`, preserved, 386 tests |
| TD-48 | `update`/`desinstall` nonexistent or with reduced scope | 2026-11-19 T5: CLOSED; `.bak` backup, 0,293 s / 1,44 s |
| TD-49 | Full-screen TUI with buttons (ratatui+crossterm) | 2026-11-19 T8: CLOSED; verified on a real 80×24 TTY |
| TD-50 | Loader anti-exfiltration guard with no test | 2026-11-19 T6: CLOSED; `test_config.py:412`, 707 tests |
| TD-51 | cargo-dist retirement materialized not executed | 2026-11-23 Phase 6.7: CLOSED; `dist.toml` deleted, `release.yml` 1 job |
| TD-54 | `e2e_swap.rs` at 1068 lines | 2026-11-23 `c2bad3c`: CLOSED; 4 files, 24 identical tests |
| TD-59 | Empty directories after the rollback | 2026-11-23 `8e7ba72`: CLOSED; `compensate_phase3` prunes ancestors |
| TD-68 | ENOSPC mapped as `PermissionDenied` | 2026-11-23 `8b329c3`: CLOSED; `StorageFull`→`DiskFull` (30) |
| R6 | `pyproject.toml` omits the `tepochcalli_mcp.tools` subpackage | 2026-10-28 T9: closed; import verified in F5, re-check in T20 |
| D-b | Windows out of matrix and untested | 2026-11-13: CLOSED signed as "declared"; verification in TD-52/55 |
| M6 | Release never executed (CI and release with assets) | 2026-11-24 CI run `45316624910`; beta.1/beta.2 tags with tar+sha256; PyPI wheels 0.1.0b1/b2 |
| `opencode_payload_before_t9.json` | Pre-T9 fixture ageing with the payload | 2026-11-09 (TD-30): replaced by `opencode_payload_synthetic.json` (verified) |
| TD-63 | `split_once('\0')` with no exerciser after bounding | 2026-12-03 (`c5744f2`): CLOSED; `swap::unpack_external` is the sole reader of the `model\0api_key` pair |
| TD-67 | `payload.rs` 759 lines; duplicated walker ~25-30 lines | 2026-12-03 (`fbc77df`): CLOSED; `walk_tree` + `EntryPolicy` with the three guards in one place; 606 lines |
| TD-74 | The claim "resumable HF cache" is false in `huggingface_hub` 1.33.0 | 2026-12-03 (`ffd2fb7`): CLOSED; `model_store.py:16` and `embedder_gate.rs:303` deny cross-process resumption |
| TD-81 | `EmbedderChoice::PresetDefault` named "default" what was the catalog's first row, against ADR-020 | 2026-12-03 (`88a1e74`): CLOSED with no rename; the catalog and the variant are retired and V-10 goes on to choose the execution mode (2026-12-03 Amendment of ADR-020) |
| TD-84 | Canonical payload MODEL_DIR (ADR-023 §4.3, ADR-024 §4.1): plural in both `opencode.json` files, staging `edit` deny (global 324) and 2 P5 lines in the `.gitignore` template | 2026-12-08 (S1 Phase 6.13): CLOSED; `config.py` (`MODEL_DIR_ENV` + `resolve_models_dir` + `ModelDirError`), `diagnostics.py` (`KNOWN_ENV` + `model_dir_problems`), relative `rag_status` with `ValueError`→`VALIDATION_ERROR`; `payload_permissions` 143 + `model_dir` 17 + `opencode_payload_registration` 2 green, `quality` and `md-lint` 0 issues |
| TD-82 / TD-83 / TD-85 / TD-85-part-S3 | Split of `specs/spec-installer-wizard.md` (>500 lines), stages I/U/C/D/R amendment, `Stage` rename (F1–F8 → I/U/C/D/R, legacy `.install-state` mapped) and auto-GC retirement | 2026-12-08 (S3/S5 Phase 6.13): **CLOSED** — current contract 365 lines + history 375 (both <500) with re-indexed links; 323 tests to `Stage`; `swap.rs` (925) and `embedder_gc.rs` (139) deleted with dead `--keep-previous` (`gc/keep` grep empty in `crates/tepochcalli/src`, `F[1-8]` grep commented-historical only); `int_embedder_stages.rs` (9 tests), `just rust-ci` (60 targets), `just quality` (771) and `just md-lint`/`mermaid-check` green |
| TD-7 | Skills inventory misaligned with `spec-payload-skills.md` | 2026-12-09: CLOSED; spec amended to **40** (+ `latex-document-skill`, `197d534`) and its 81 `examples/` previews retired (`8f298a9`) |

## Pending technical debt

| ID | Debt | Complexity | Next action |
| --- | --- | --- | --- |
| TD-4 | Index obsolescence with external editors; no watcher | L | Decide opt-in `auto_refresh` in a new spec (breaks ADR-002) |
| TD-5 | LEANN migration not executed (97 % less storage) | L | Review in 2027-04 with a bench under the ADR-005 contract |
| TD-6 | MCP-first in an editable prompt; open plugin/tool tracker | L | Verify the rule in prompts and decide on a Phase 6+ plugin |
| TD-11 | Symlink/hardlink TOCTOU with no fd re-check | L | Re-check on read if the connector exposes `O_NOFOLLOW` |
| TD-22 | OfficeCLI as a supported converter/path: integrate the self-contained binary (release v1.0.164, 2026-12-07, Apache-2.0) and its native `officecli mcp opencode` MCP; official installation `curl -fsSL https://raw.githubusercontent.com/iOfficeAI/OfficeCLI/main/install.sh \| bash` (Windows `install.ps1`); sha256 digests per asset and `SHA256SUMS` **already ship in the release**; retirement of 6 skills and of the `excel` MCP entry | L | Implement Office CLI support as a Tepochcalli converter/path (not checksum "plumbing", already provided upstream): <https://github.com/iOfficeAI/OfficeCLI> · <https://api.github.com/repos/iOfficeAI/OfficeCLI/releases/latest> · <https://raw.githubusercontent.com/iOfficeAI/OfficeCLI/main/install.sh> |
| TD-31 | D9 run of the 9 commands deferred to QA | L | Run the runbook with a transcript and final tree; amend if it fails |
| TD-35 | English FTS over an ES corpus: 4/7 inflected pairs | L | Measure 3 options with `fts_probe.py` and write an ADR |
| TD-36 | Criterion 6: Δ ratio 6,17× (15,7 s vs 2,5 s) | L | Decide an ADR on the walk; measure with `bench_scale_ratio.py` |
| TD-37 | 1600-token ceiling is an estimate: 1789 real, 5 margin | L | Lower the ceiling to ~1500 or reformulate with an ADR over ADR-005 |
| TD-43 | Deferred structural refactors (run_phases 10 params, matches) | L | Dedicated refactoring pass, unmixed with features |
| TD-44 | Ten unfixed security suggestions (http, secrets, @latest) | L | Batch hardening; start with (a) http downgrade and (j) DNS |
| TD-52 | TTY/uvx smoke on Windows never exercised | L | windows-latest runner with a real console, walk the 4 H5 scenarios |
| TD-55 | Ctrl+C and rollback under `uvx` on Windows untested | L | Cancel midway through a download on Windows and verify the rollback |
| TD-57 | F3 residue with no intent: indistinguishable copies | L | Per-file journal or F3 tree snapshot for deletion |
| TD-65 | Real bar except H6: no byte feed for F3–F8 | L | Add a byte feed to the flow contract for F3–F8 |
| TD-71 | Published channel incomplete: OIDC and binary decision | L | Migrate `publish.yml` to Trusted Publishing and decide on binaries |
| D6-4 | API failures inside the cocoindex update come out as `INTERNAL` | L | Hook into cocoindex retries/batching or accept as a limit |
| CR-6 | SDK responds with invalid types in free text | L | Adopt canonical validation/hook if MCP v2 publishes it |
| TD-77 | Wheel path unverified on Windows: embedded-payload resolution (`TEPOCHCALLI_PAYLOAD_DIR` → `current_exe().canonicalize()/../..`) does not run on Windows; PyPI publishes `0.1.0b15` as `manylinux` only (beta.15, 2026-12-11). There is no specific macOS TD: Windows/macOS remain **build-from-source**, with no published wheels for those platforms | L | Verify on the TD-52 windows-latest runner (do not duplicate: TD-52/55 already cover console and Ctrl+C); macOS remains a declared risk, with no own TD |
| F-T20 | Approved wizard spec untested against the §6.3 table | L | Run the §6.3 table; divergences ⇒ ADR or mapping note |
| TD-14 | Citation rule and `/validate`/`/cite` with stale evidence | M | Re-verify the rule in prompts and refresh the evidence |
| TD-17 | `E_API_AUTH` names only the env var, not the toml | M | Write a source-less message; sync docstring/spec/test |
| TD-19 | Four copied CLI flag loops in `main.rs` | M | Extract a parser with a spec table and a new test |
| TD-20 | `map_io`/`map_fs_err` blanket vs `http.rs` classification | M | Apply V-6 bands with a per-`ErrorKind` test |
| TD-21 | Hand-rolled JSON mini-parsers with `serde_json` available | M | Migrate with a byte-by-byte fixture audit |
| TD-23 | Dead `WizardError::ModelMismatch` variant | M | Decide on a real guard or document it as MCP-reserved |
| TD-24 | F5 import-check: second python spawn outside `flow_cli.rs` | M | Adopt `run_flow_cli` with `extra_env=&[]` or document it |
| TD-25 | `swap.rs` swallows `unwrap_or(("", ""))` in litellm with no NUL | M | `ok_or(Internal)?` + test `litellm with no NUL → Err` |
| TD-32 | `installer.rs` 795 and `int_phase_f8_mcp_merge.rs` 854 lines | M | Extract to <500 and `RecordingProc` to `tests/common/` |
| TD-38 | ML stack startup cost in the gates: `test-mcp-tools`/`test-engine` remain over the 600 s soft cap (beta.15: **821 s**/**854 s**); the stack import with 3 xdist workers costs ~250 s. F1 verdict (beta.15, no code change): the first `index_refresh` takes **251 s** vs **13 s** warm — in-process inherent cost (CocoIndex lifespan once per process, lazy torch/model import + CUDA warmup, first LMDB/table creation), amplified on NTFS/fuseblk; `bench_delta` measures p95 **warm by design**. It is not a bug: the owner ordered not to fix it in F1; evidence in `CHANGELOG.md` (`[Unreleased]`) | M | Optimize the ML stack import in the `test-embed` gate (a light start already exists in `embed-check`): re-baseline with the same procedure and decide whether to share the write/read process; the 600 s limit remains informative |
| TD-39 | Second `os.walk` + per-file lstat in `walk_skips` | M | After reseating tests, iterate `scandir` `DirEntry`s |
| TD-40 | `index_models()` materializes ~100-200k dicts per `search` (**measured 2026-12-03**: 36,5 ms of a 97 ms p95, 38 %; O(chunks), threatens the `<500 ms` and 10k-note scale criteria) | M | Cache by mtime/`table.version()` + `to_arrow().unique()` |
| TD-41 | Two-phase extraction retains up to 2 GiB in RAM | M | Stream to the stage when the payload nears the cap |
| TD-42 | Unreachable `{ok:false}` arm of `parse_refresh` on the wire | M | Reseat 4 tests to the real shape or document the defence |
| TD-53 | Checkout `--payload` drags a 2,1 GB `venv/` | M | Exclude the runtime in `LocalPayload` or validate and abort |
| TD-56 | Progress bar verified only on `TestBackend` | M | Smoke on a real TTY capturing 2 separate frames |
| TD-58 | Byte-identical `db/`, `bin/`, `venv/` after re-execution | M | Compare derived trees or exclude from the contract |
| TD-60 | Panel says "no network" although the host is unreachable | M | Distinguish unreachable host from no network + e2e |
| TD-61 | `mirror_pending` with no probe after the console prompt consent (`dialoguer`; formerly "TUI consent" — ADR-019 Accepted 2026-12-01) | M | Post-consent probe with a simulated TTY |
| TD-62 | Nondeterministic already-dead-child race in `run_inner` | M | Injectable port/clock for the watcher verdict |
| TD-64 | Test #9 Linux-only: depends on `setsid` | M | Portable substitute or measure it on Windows (TD-55) |
| TD-69 | `ureq` redirects with no scheme re-validation per hop | M | Decide the threat model; use `https_only` per request |
| TD-70 | `update` with no consent panel and fixed `https_only` | M | Resolve a single payload between `install` and `update` |
| D6-3 | `verify.py` ignores the provider and always embeds locally | M | Reuse the `tepochcalli_mcp.embedder` factory from `verify.py` |
| CR-1 | `_scrub` only deletes the secret's exact string | M | Normalize known encodings (URL, JSON escapes) |
| CR-7 | Multiuser `O_EXCL`/retry in `_write_atomic` | M | Only if a multiuser case appears (TD-11/R5) |
| CR-8 | `db_size_bytes` still with recursive `rglob` of `db/` | M | 1-level `os.scandir` or per-session cache |
| TD-75 | Vault permission GAP: global `read * allow` (`obsidian-workspace/opencode.json:1506`) makes `tepochcalli.toml` with a plaintext `api_key` readable by the 5 agents (`tests/unit/test_payload_permissions.py:51,208` document it as a GAP) | M | Global `deny` rule on the new path with exclusions (e.g. `tepochcalli.toml.example`) and allow-GAP-to-deny test — ADR-021 §Impact c; the owner writes the rule in spec-payload-permissions + payload |
| TD-76 | Loading of `mistralai/Mistral-Multimodal-Embed-1B` (`custom_code`/`auto_map`) with the pinned `sentence-transformers` **unmeasured**: ADR-020 §Open questions 3 was **resolved by the owner on 2026-12-02** — Mistral/Qwen are only **prompt examples**, not promoted to `presets.toml`, **the ~2,48 GB are not downloaded** and the `test-embed` gate decides on the user's ID | M | **No measurement planned**: the limit stays declared in [ADR-020](adr/adr-020-catalogo-embedders-sin-default.md) §Resolved open questions; no example ID is promoted to the catalog |
| TD-9 | `get_sentence_embedding_dimension` `FutureWarning` untriggered | S | Run the Phase 1 suite before accepting bumps |
| TD-10 / TD-12 | **RAG/MCP pin review and duplicate elimination.** Direct lines of `obsidian-workspace/.tepochcalli/pyproject.toml:8-27`: `cocoindex[lancedb,sentence-transformers,litellm]==1.0.25`, `mcp==2.3.0`, `markitdown[docx,pptx,xlsx,xls,pdf]==0.1.9`; `uv.lock` = **210 packages**. There are no duplicated direct dependencies: `lancedb`/`pyarrow`/`litellm`/`sentence-transformers` arrive via cocoindex extras and `beautifulsoup4`/`markdownify`/`requests`/`openpyxl`/`python-pptx`/`pdfminer-six` via markitdown extras. Upstream: cocoindex **1.4.0**, markitdown **0.1.10** (2026-12-03), mcp **2.3.0** (current). ADR-011 keeps cocoindex + markitdown as the only two libraries | S | Trim extras/constraints, **do not** delete the direct lines. The jump to cocoindex 1.4.0 is API-significant: verify code and benchmarks before acting; `uv.lock` oracle + delta suite at each bump. Sources: <https://pypi.org/pypi/cocoindex/json> · <https://pypi.org/pypi/markitdown/json> · <https://pypi.org/pypi/mcp/json> |
| TD-34 | Payload skill/subagent refs unverified | S | `ls .opencode/skills` + load grep in QA (TD-31) |
| TD-66 | Exhausted script and Ctrl+C both `UserAborted` | S | Add usage context if a diagnosis is needed |
| TD-72 | `release.yml` run; guard evidence archiving missing | S | Archive release+asset+`sha256sum -c` of the guard |
| TD-73 | `THIRD-PARTY.md` with no full license texts | S | Generate a notice with texts before a GA release |
| R5 | Slug TOCTOU in `add_source`, accepted single-user | S | Evaluate `O_EXCL`/retry if multi-process arrives |
| D6-6 | First litellm indexing: extra dims call | S | Watch that cocoindex does not add it per pass |
| F-T7-4 | Spec asks for `took_ms` <500 asserts in CI (anti-flake) | S | Amend §Testing: local bench, not CI |
| FIX_OFFLINE_NO_CACHE | `fix_hint` literal with no spec anchor | S | Pin the literal in a spec or test with an external source |
| Q-2 | 4 margin points: `refresh_lock` 83 %, `verify` 94 % | S | Cover lock and `verify.py` branches |
| Q-3 | `VALIDATION_ERROR > E_NO_EMBEDDER` precedence with no test | S | Pair test when touching `add_source` |
| CR-2 | `INDEXED_FIELDS` with no `Final` | S | Add `Final` when touching `add_source` |
| CR-3 | Pending `_meta_seam` rename in `rag_status` | S | Rename with the next `rag_status` wiring |
| CR-4 | Shadowing of `effective_top_k` in `search.py` | S | Rename the variable in the next pass over `search` |
| TD-78 | `parsers.py:225` (`model = "" if config is None else model_id(config)`) is the only branch that can stamp `model: ""`, and no test pins its downstream semantics: the read path compares against non-empty `model_id(config)` and would read those rows as `E_MODEL_MISMATCH`. Its sole production caller (`app.py:295`) always passes config | S | Delete the branch (require config) or cover it with a test declaring the expected semantics |
| TD-79 | Three `io::Error → WizardError` mappers with disagreeing defaults: `payload.rs` (else→30), `maintenance.rs` (else→31) and `swap::map_fs_err`, which discards the whole kind. Unifying them with `From<std::io::Error>` **changes codes 30↔31** | M | Decide the canonical mapping, unify it and pin the code per case |
| TD-80 | Flake in the two `#[cfg(test)]` tests of `TEPOCHCALLI_PAYLOAD_DIR`: they share the env var and `EnvGuard` restores the neighbour's value, so one can observe the other's `remove_var` (~1 in 40 runs) | S | Serialize both tests with a module `Mutex` |
| TD-86 | The `models()` cache in `backend.py:31-46` (`_models_generation`) is only invalidated with `invalidate_models_cache()`, which the process's refresh handlers call; an external writer (flow/`index_refresh()` in another process) does not see it until the next refresh → `rag_status` may report a stale count/model | M | Decide a multi-writer contract: detect `table.version()`/mtime or document the single-writer invariant and the explicit `invalidate` |
| TD-87 | `phase7.rs`, `phase8.rs` and `phase8_verify.rs` keep the F7/F8 names although they implement I5 (index-meta) and I1 (`mcp.servers` merge); the rename to `Stage` stopped at the enum and the runner | M | Rename modules and their `mod`/paths when a pass touches the Install flow (high cost: import/test churn) |
| TD-88 | `embedder_pick.rs:29-33` packs the API key into `Phase6Report.model` with a `\0` separator (`format!("{}\u{0}{key}", preset.model)`), a single pre-existing path | S | Document the `model\0api_key` pair contract or migrate to a dedicated field when touching the picker |
| TD-89 | `adapters/logging.rs` measures 667 lines with ~6 responsibilities (subscriber, writers, redactor, trail, rotated file, flush); it falls in the justified 501–700 stretch, but is a split candidate | M | Split by seam (redactor / writers / trail) in a dedicated refactor pass |
| TD-90 | `map_fs` (`maintenance.rs:202-207`) maps `EXDEV` to `PhaseFailed` with the errno in `detail` instead of giving it its own error code | S | Add a dedicated variant/code if a third call-site needs to distinguish the filesystem crossing |
| TD-91 | `logs-prune` (`Justfile:823-869`) has no automated test: 35 lines of destructive bash (`rm -f`) whose only endorsement is the manual self-check recorded in `CHANGELOG.md` | S | `tests/support/test_logs_prune.py` in `test-acceptance`: `tmp_path` as `XDG_STATE_HOME` (105 `.log` + decoys), runs the recipe with `just --justfile`, asserts 100 `.log`/correct deletions/silent second run; `skip` with no GNU `find -printf` |
| TD-92 | CUDA `cu130`/`cu126` variants and ROCm/AMD runtime with no end-to-end smoke on real GPUs of their classes: `cu130` verified only at lock level (S3/ADR-026 `c3d16de`, `--device` gate with fakes); `cu126` (5.0 ≤ CC < 7.5, ADR-027 `f16aa7f`) likewise, with no real run — the first field one is the owner's GTX 1050 (sm_61), whose failure with `cu130` in beta.13 (rollback at ~24 min, snapshot kept) motivates both; no Install with `device=cuda*` has synced `--extra cu130`/`cu126` or run `SentenceTransformer(device=...)` on CUDA hardware. The CPU-retry orchestration after a gate failure (`558bcb3`: `E_DEVICE_UNSUPPORTED` precheck + `offer_cpu_retry` in Install) lacks e2e: only unit tests of the helper/prompt | M | Trigger: owner's field runs — full Install with `device=cuda` on the GTX 1050 (sync `cu126` + V-20 gate unskipped, times and errors) and, when there is a CC ≥ 7.5 GPU, the `cu130` equivalent; and a real AMD Linux run (sync `rocm714` + HIP gate unskipped) when AMD hardware is available; CPU-retry e2e seam (gate forced to fail ⇒ prompt ⇒ persists `device=cpu` with no re-download; abort ⇒ rollback); the ROCm variant (`rocm714`, ADR-028) adds the missing real install+HIP-gate run on AMD Linux (field pending; on Windows/macOS AMD rows are blocked by design, with no ROCm wheels); until then the three variants are declared verified only at lock/unit level |
| TD-93 | `embedder_presence` (`crates/tepochcalli/src/application/installed.rs:41-54`) declares `LocalModel` as long as `.tepochcalli/models/` has a first entry, including `HF_HOME` junk (bookkeeping foreign to a pinned snapshot) that the Change C1 scan already filters with `list_snapshots` (`1133fbe`, `f464096`); the Home header may claim a local model with no valid snapshot | S | Reuse filtered `list_snapshots` (pinned name + directory) as soon as `installed.rs` is touched; test: models with junk only ⇒ `None` |
| TD-94 | **Alpha publication — future proposal, NOT implemented.** Turn `just pypi-publish-beta` into `just pypi-publish-alpha` for `alpha` prereleases; betas and full releases go through the tag-driven protocol of `CONTRIBUTING.md` (tag == Cargo.toml == CHANGELOG guard and `release` environment). The `Justfile:570` regex already accepts `alpha`, so only the recipe name/default and the version carriers would change when implemented. **This order does not touch the Justfile** | S | With express authorization of the owner: rename the recipe + default and align version carriers in the same change; with no touch to `CONTRIBUTING.md` or the Justfile in this documentation pass |

## Unaccepted debt (avoided by design)

* RAG from scratch (BACKLOG.md explicitly forbids it) → mitigated by ADR-001.
* Index or MCP daemon/port → avoided by ADR-002/005, verifiable in bench.
* Python on the user's host → avoided by ADR-004 (uv manages CPython).
* Unpinned dep versions → pyproject + uv.lock (TRD §4).
