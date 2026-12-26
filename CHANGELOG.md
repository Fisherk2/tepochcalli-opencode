# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- **Confirmed PyPI publications** (facts exclusive to the deleted `docs/BACKLOG.md` §8): `0.1.0b6` (wheel 6.180.208 B, 836 payload files), `0.1.0b12` (14.027.278 B, `upload_time` 2026-12-10T22:44:45), `0.1.0b13` (14.040.504 B, 2026-12-11T03:00:00), `0.1.0b14` (14.065.386 B, 2026-12-11T09:38:29) and `0.1.0b15` (14.067.949 B, 2026-12-11T21:59:55). All with `just pypi-publish-beta` EXIT 0 (`CONFIRMADO: 0.1.0bN con 1 fichero(s)`) and the first `uvx --refresh --from` probe failed by index propagation, corrected on the retry (EXIT 0); **no tag, no push, no GitHub Release** in any of them. Those of b12–b15 came from unpublished local preparations (`ca35616`, `bbbe1c5`, `fd247f0`, `9fc9e74`) with a one-version bump and their own section in this CHANGELOG.
- **Local wheels and preparation gates** (§8): b12 14.027.280 B (12 sequential foreground stretches, all EXIT 0: `payload-lock-check` 163 packages, `md-lint` 0/84, `python-sync`, `quality` 792, `test-mcp-tools` 82, `test-mcp-wire` 33, `test-engine` 80, `test-converter` 12, `test-acceptance` 10, `bench-smoke` Δ1071 ms, `rust-ci`, `rust-wheel-verify`) · b13 14.027.494 B and 14.040.501 B after the visual corrector (9 stretches: `quality` 794, `rust-ci` 748/4 ignored, `test-mcp-wire` 33, `test-mcp-tools` 82, `test-engine` 80, `test-converter` 12, `test-acceptance` 10, `bench-smoke` Δ896 ms, `md-lint` 0/84) · b14 14.049.432 B and 14.065.386 B after ROCm (10 stretches: `quality` 800, `rust-ci` 755, `payload-lock-check` 180→210 packages/1.055.228 B, `test-mcp-wire` 33, `test-mcp-tools` 82, `test-engine` 80, `test-converter` 12, `test-acceptance` 10, `bench-smoke` Δ970 ms; re-gate 9 stretches `quality` 804, `rust-ci` 759) · b15 14.067.950 B (9 stretches: `quality` 806, `rust-ci` 762, `payload-lock-check` 210, `test-mcp-wire` 33, `test-mcp-tools` 82, `test-engine` 80, `test-converter` 12, `test-acceptance` 10, `bench-smoke` Δ1401 ms). All four with 952 payload files = `git ls-files -- obsidian-workspace`, margin below the 20 MiB ceiling and probe `uvx --from <wheel>` → version; `test-mcp-*` and `test-engine` exceed the 600 s soft cap (**TD-38**, informative).
- **Full local suite of 2026-12-10** (§8, tree `9ea0381`): `python-sync` 22 s · `quality` 790 (672 s) · `test-mcp-tools` 82 (1.725 s) · `test-mcp-wire` 33 (828 s) · `test-engine` 80 (1.882 s; the first attempt failed by running it in parallel and exhausting `VERIFY_TIMEOUT_S = 900`, repeated alone in 30:29) · `test-converter` 12 · `test-acceptance` 10 · `bench-smoke` EXIT 0 · `rust-ci` EXIT 0 · `md-lint` 0/83 · `rust-wheel-verify` EXIT 0.
- **Debt counts of the migrated record** (§8): TD-91 (log pruning with no automated test) ⇒ 58 pending / 34 completed; TD-92 (`cu130`/`cu126`/ROCm with no real GPU run) ⇒ 59/34 and afterwards 60/34; TD-93 (`HF_HOME` counted as `LocalModel`) ⇒ 60/34. The F1 verdict on the first cold indexing **is not duplicated**: it is already in the beta.15 section.

### Changed

- **Documentation cleanup (2026-12-11, owner order):** four superseded ADRs moved to `docs/adr/deprecated/` (003→014, 006→020, 013→014, 026→027/028) with **byte-for-byte frozen bodies** and an index in `deprecated/README.md`; the “MCP-first” claim removed from `AGENTS.md` (it was not a vault rule); technical debt consolidation; alpha publication recipe **only as a future TD proposal**, not implemented; `SPEC.md` 205→181, `AGENTS.md` 123→124 (the authorization rule replaces that of §8), `docs/BACKLOG.md` 189→112 and deletion of its `## 8. Change log`, migrating the evidence to this `## [Unreleased]`; `wizard-cli-vistas.md` 591→499 and `wizard-cli-flujo-consola.md` 507→494. No code, commit, tag, Release or PyPI.

## [0.1.0-beta.26] - 2026-12-25

<!-- markdownlint-disable-next-line MD024 -->
### Added

- **VRAM preflight and the new `E_INSUFFICIENT_VRAM` wire code (phase 6.14, 2026-12-23/24; ADR-035, `78e8d8c`):** before loading a local model — and before the ADR-034 wipe — the flow child compares the required size (disk weights + two named reserves) against `torch.cuda.mem_get_info()` free memory; when the model does not fit it answers typed and actionable (`details.cause`/`free_mib`/`required_mib` plus a remedy hint: free the GPU, choose a smaller model, or set `device = "cpu"`) and the previously built index is never touched. The one new additive wire code; `search` (1600) and criterion 4 untouched.
- **`[embedding] precision` key (ADR-036, CP-B26-6 adoption of arm A4b; `f9880b4`):** opt-in `fp16` loads local models in half precision at dtype-at-load on CUDA (write and read alike; ignored off-CUDA); default `fp32`, and an invalid value warns and falls back to `fp32`. Measured on MPNet: load allocation 545 vs 1069 MiB at FP32, no `half()` transient.
- **`[embedding] idle_unload_seconds` key (ADR-035; `8188ed4`):** default 300 s, `0` disables; the read model unloads after the idle TTL and reloads lazily on the next `search`.
- **Flow refresh CLI flags (`8188ed4`):** additive `refresh --root` / `--no-latency-gate` on `python -m tepochcalli_flow refresh` for the child seam; the no-arg wizard invocation is unchanged (no Rust change).
- **Criterion-2 child-seam bench (`41250c0`):** `tests/benchmarks/bench_child_seam_beta26.py` + `just bench-child-seam` measure the local-write `index_refresh` through the ADR-035 child seam on the reference GTX 1050 (granite 311m, n=20): cold-inclusive p95 `elapsed_ms` 38 351 ms, steady-state rounds 5–20 (n=16) p95 25 281 ms, `wall_ms` p95 49 877.8 ms, locked floor median 4 813.7 ms; `docs/diagnosis/beta26-criterion2-bench.md` and the ADR-035 Amendment 2026-12-24 record the numbers (`12c9146`, `fd5acea`).

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **Published only on PyPI** (2026-12-26, by owner order, `just pypi-publish-beta` channel): wheel `tepochcalli-0.1.0b26-py3-none-manylinux_2_39_x86_64.whl` (14,976,345 B, `upload_time` 2026-12-26T00:40:53.337744Z, sha256 `411d0868a5b2be9aa6ed7ab2c2fd7e978a4a7eabae8e648dd90705750e411c15`); no tag, no GitHub Release and no push; `rust-wheel-verify` OK inside the publish recipe (payload 960 = `git ls-files`, local probe → `tepochcalli 0.1.0-beta.26`) and the publish script confirmed `0.1.0b26` with 1 file on PyPI; full `just ci` and `just coverage` omitted per the beta.20–25 PyPI-only practice established with the owner, declared as an accepted residual.
- **Local writes are child-owned (phase 6.14; ADR-035, `8188ed4`):** normal-Δ `index_refresh` and local `add_source` run in a fresh `tepochcalli_flow refresh` child that exits (`mcp/refresh_child.py`); the long-lived MCP parent never builds or holds the local write embedder, releases the read model before spawning the child, and reloads it lazily on the next `search`; the API (`litellm`) path stays in-process. Counters/`locked`/`files[]` contract unchanged.
- **VRAM estimate retune O2 (ADR-036, CP-B26-6; `f9880b4`):** `weights_mib` counts only the preferred loaded format from the snapshot root (duplicate onnx/openvino/tf copies never count) and the reserves drop 384+512 → **192+512** MiB, so both field-proven models fit a clean 2 GiB card exactly once (MPNet required 1764) while a retained parent model still refuses typed. Arm A5 (truncation) deferred; A2/A6/A7/O3 rejected.
- **Phase 6.14 contract closed (ADR-035 *Accepted* by anticipated owner FTR, ADR-036 *Accepted* by owner CP-B26-6; `74c5c0c`, `9362875`):** the model lifecycle, VRAM preflight and FP16 precision are frozen in `specs/spec-model-lifecycle.md`, and the GPU field smoke on the GTX 1050 2048 MiB is recorded in `docs/diagnosis/beta25-field-observations.md` (granite warm search 55 ms; hot-session swap landed via the normal-Δ child; mismatch-rebuild refusal typed with rows/sidecar intact).
- **Criteria 2 and 3 measurement amended (2026-12-25, owner decision):** criterion 2 excludes the cold start exactly like criterion 3 (warm-up rounds discarded; steady-state p95 25 281 ms n=16, cold-inclusive 38 351 ms retained in the diagnosis; TD-106 tracks acceleration); criterion 3 gains its cold note (14 372 ms cold vs 55 ms warm) since every local write and the 300 s idle TTL release the read model; recorded in `docs/TRD.md`, `specs/spec-model-lifecycle.md`, ADR-035 and `docs/diagnosis/beta26-criterion2-bench.md`.
- **`-P` (safe path) on every `python -m tepochcalli_*` launch:** the refresh child (`6f90754`), payload `opencode.json`, wizard builder/verify and spec literals (`86f58e3`), preventing module shadowing from the vault cwd.
- **`refresh_child.py` 511→498 lines (`7bb741b`):** below the 500-line threshold with a 2-line margin (TD-100).

<!-- markdownlint-disable-next-line MD024 -->
### Fixed

- **Closed-cause observability (`22c60ca`):** embed-failure causes surface through the closed tokens `out_of_memory`/`device_unavailable` (never raw text or keys); child failure events carry pid/phase/rc with the first cause line instead of only the 500-char stderr tail, and the parent logs its own pid/phase — no more swallowed `embed_failed`.
- **Wipe validates before deleting (`6d55d87`):** the model-swap wipe now validates every guard before deleting anything (it previously interleaved validation with deletion); a failed preflight leaves rows, sidecar and lock untouched (ADR-034 boundary intact).
- **Same-dimension swap harness (TD-98; `6d55d87`):** the partial-success swap fixture keeps one embedding dimension across the swap so the LanceDB table is no longer recreated and retention is genuinely exercised, and structural invariant tests pin that the MCP parent never loads or retains the local write embedder.
- **Review round 2026-12-24/25 (all P0/P1):** `add_source` boundary check before `mkdir` (`1536740`); `COCOINDEX_DB` confined to `.tepochcalli` in the ADR-034 wipe (`4a02370`); `weight_map` shard names validated (`f069cb5`); `trust_remote_code` propagated to the read path (`421548d`); D-7 single residency under concurrent `search` — `write_residency` gates searches, in-flight searches drained before `gc.collect()`/`empty_cache()`, which now runs on every release (`145f8a3`); child timeout kills the process group with a bounded reap and `errors="replace"` (`6e12436`); child reaped on parent cancellation (`bba7c41`); child failure event `cause` token now reports `device_unavailable` (`07f3cb0`); dead in-process VRAM `except` removed (`2f51ad1`).
- **Ship round 2026-12-25 (all blockers and chosen minors):** D-7 residency waits moved off the asyncio event loop (`_enter_search` via `asyncio.to_thread`, `_meta_seam` async) and `_active_writes` depth counter so overlapping local writes keep the search gate (`109335a`); `-P` added to `convert_worker.py` (`1d62081`) and to every wizard venv-python spawn (`543a465`), and `phase8_verify` now requires the ordered `[interpreter, -P, -m, tepochcalli_mcp]` command (`53a1f9a`); new regression tests pin overlapping `write_residency`, loop responsiveness, the drain deadline, explicit `cause=` precedence, the second reaper timeout and the worker/verifier `-P` order (`109335a`, `7f6cbaa`, `53a1f9a`); stale `just clean`, `ensure_within` and VRAM-bench notes corrected (`1d62081`).

**Status:** published only on PyPI (see the first bullet); no tag, no GitHub Release and no push. The bump is the exact mirror of `b2ff1b6` (beta.25), with the locks regenerated via `just` (`rust-lock-refresh`, `payload-lock`, `third-party`).

## [0.1.0-beta.25] - 2026-12-22

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **Published only on PyPI** (2026-12-22, by owner order, `just pypi-publish-beta` channel): wheel `tepochcalli-0.1.0b25-py3-none-manylinux_2_39_x86_64.whl` (14,958,246 B, `upload_time` 2026-12-22T18:11:26.855766Z, sha256 `8786e2526fde608c337df6fc3a39ec9928e1f39a0b5dc06a201b167193a95f36`); no tag, no GitHub Release and no push; `rust-wheel-verify` OK inside the publish recipe (payload 956 = `git ls-files`, local probe → `tepochcalli 0.1.0-beta.25`) and the publish script confirmed `0.1.0b25` with 1 file on PyPI; full `just ci` and `just coverage` omitted per the beta.20–24 PyPI-only practice established with the owner, declared as an accepted residual.
- **Model-swap rebuild now wipes before reindexing — ADR-034 (Accepted, `313bf25`):** the beta.24 field log exposed the root cause the beta.23 rebuild (`4d17c57`) had assumed away: the fresh rebuild child exited rc=0 with `indexed=0`/`skipped=5` because per-file `embed_failed` was swallowed by the engine lifespan handler, previously declared LanceDB rows were retained untouched, the embed breaker aborted the still-unattempted files, and the `Discarded … embed_failed` cause was truncated by the 500-character stderr tail. ADR-034 and its spec amendments (`spec-embeddings`, `spec-mcp-server`, `spec-rag-engine`) supersede the “not emptied by hand” rule: on `E_MODEL_MISMATCH` the fresh child preflights the embedder before deleting anything, then wipes only the LanceDB dataset dir and the CocoIndex engine-state dir (never the flock file or the `index-meta.json` sidecar) and rebuilds; wire shapes/codes unchanged.
- **Wipe-then-rebuild fix (`a98860d`):** additive internal flow-CLI `refresh --rebuild` (wizard and normal delta never pass it); after the lock and latency gate the child builds the embedder and embeds a control phrase BEFORE any wipe, so a preflight failure leaves the old index intact, then wipes exactly the dataset and engine-state dirs with empty/vault-root/equal-path guards and rebuilds with the embed breaker unarmed so `files[]` stays truthful. The server postcheck now also fails on `scanned>0` with `indexed==0` (anti-vacío): typed `E_MODEL_MISMATCH` naming the pre-wipe models, sidecar and roots untouched; partial success passes with the report; all-fail leaves an honestly empty index. Log-only observability: the first `Discarded … embed_failed` cause (scrubbed, 300 chars) and the child error-file count/reasons are recorded in `fresh_refresh_done`/`postcheck_failed` — the wire is unchanged.

**Status:** published only on PyPI (see the first bullet); no tag, no GitHub Release and no push. The bump is the exact mirror of `3e12236` (beta.24), with the locks regenerated via `just` (`rust-lock-refresh`, `payload-lock`, `third-party`).

## [0.1.0-beta.24] - 2026-12-21

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **Published only on PyPI** (2026-12-21, by owner order, `just pypi-publish-beta` channel): wheel `tepochcalli-0.1.0b24-py3-none-manylinux_2_39_x86_64.whl` (14,955,098 B, `upload_time` 2026-12-21T18:08:02, sha256 `29b62079659b31bb93da06b8ccfa1a546b2b1f75053f6fd957dabd7df15c4e31`); no tag, no GitHub Release and no push; `rust-wheel-verify` OK inside the publish recipe (payload 956 = `git ls-files`, local probe → `tepochcalli 0.1.0-beta.24`) and the publish script confirmed `0.1.0b24` with 1 file on PyPI; full `just ci` and `just coverage` omitted per the beta.20–23 PyPI-only practice established with the owner, declared as an accepted residual.
- **Install verifies a usable CUDA device before closing green (`9815292`, Obs.1):** when the V-20 gate is skipped, I5 runs a minimal torch probe (without loading the model) with the same interactive CPU retry; `verify` and both embedder-config writers (C3 and V-08) reject a `cuda*` device over a CPU torch build before persisting, with `config embedder` as the sole remedy. The real `cu126` GPU run remains residual TD-92.
- **README stall row and end-user Troubleshooting purge (`a2aaffd`, `084d3ff`, Obs.2):** the 0%-stall with an `unauthenticated` warning before `Fetching` is documented in the README only (owner decision, no wizard code touched), and the Troubleshooting table is now end-user only — developer rows deleted and the exit 41/42 taxonomy removed in favour of plain language.
- **ADR deprecation/edit front under owner authorization of 2026-12-21 (`092fac9`, `98f6071`, `999ebb3`):** ADR-018/025 deprecated (replaced by ADR-029/030, bodies byte-identical), ADR-026 restored as Accepted, partial-supersession notes appended to 18 Accepted ADRs with decision text untouched, index counts/census corrected (324 rules, 40 skills, census through ADR-033) and the payload `pyproject.toml` comments translated to English with all values byte-identical.
- **Local mpnet field benchmark in the README (`6d8657e`, Obs.4):** first local-provider field measurement on beta.23 (`paraphrase-multilingual-mpnet-base-v2`, same six-document corpus as the beta.22 API table); per-file integer-ms times overlap under internal parallelism (up to 4 in flight) and `files[]` lists only binary/problem files (7 scanned/indexed vs 6 listed is expected, by design).
- **MCP mismatch postcheck, fresh-refresh `files` passthrough, 3600 s bound and JSON failure logging (`77a5a05`, Obs.4/6/7):** after a fresh-subprocess rebuild, `_refresh_once` rechecks the mismatch before rewriting the sidecar/roots and answers a typed `E_MODEL_MISMATCH` with the fresh models if it persists (sidecar and roots left untouched); the fresh path passes the child's `files` through cleaned like the normal path; the rebuild bound rises from 900 s to 3600 s as a safety ceiling and `FIX_MODEL_MISMATCH` prescribes `index_refresh` first, then the log at `.tepochcalli/logs/tepochcalli-rag.log`, then `uvx tepochcalli config embedder`; failures are logged as one JSON object per line (scrubbed, stderr tail capped) in the existing rotating log, never on the wire.

**Status:** published only on PyPI (see the first bullet); no tag, no GitHub Release and no push. The bump is the one-version mirror of `15eb3a9` (beta.23), with the locks regenerated via `just` (`rust-lock-refresh`, `payload-lock`, `third-party`).

## [0.1.0-beta.23] - 2026-12-17

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **Published only on PyPI** (2026-12-18, by owner order, `just pypi-publish-beta` channel): wheel `tepochcalli-0.1.0b23-py3-none-manylinux_2_39_x86_64.whl` (14,945,046 B, `upload_time` 2026-12-18T05:17:01.066832Z, sha256 `936bdcb1201ddcf359719f28a64f29da13783903a09bffa5bac01cbc36e58dbb`); no tag, no GitHub Release and no push; probe `uvx --refresh --from tepochcalli==0.1.0b23 tepochcalli --version` → `tepochcalli 0.1.0-beta.23` on the 2nd attempt after 20 s (the 1st failed by index propagation); full `just ci` and `just coverage` omitted by express owner decision. The TOML template changed comments only: users keep filling in their own gitignored `.tepochcalli/tepochcalli.toml` as always.
- **`index_refresh` rebuilds on model mismatch via a fresh subprocess (`4d17c57`):** after an embedder swap the index is rebuilt in a clean subprocess instead of failing in the warm process, and a configured CUDA device with no CUDA available surfaces as a typed error instead of a silent precheck failure.
- **Wizard `reindex`/`uninstall`/`desinstall` removed (`dad5aeb`):** the only channels are `uvx tepochcalli` with `install`/`update`/`config embedder`/`remove`; the remedy for a stale index is `index_refresh()` through MCP.
- **beta.22 field benchmarks in the README (`08c8aa7`):** the field figures measured on `0.1.0-beta.22` are recorded in §Performance.
- **Documentation and codebase entirely in English (ADR-032/033; `175eed8..2404458`):** every `.md` document translated except `docs/BACKLOG.md`, and the codebase too — comments and docstrings, MCP wire texts and logs in English, the TOML template with English comments and an Update migration of the wizard's exact comment lines with values left intact.

**Status:** published only on PyPI (see the first bullet); no tag, no GitHub Release and no push. The bump is the one-version mirror of `c82e4af` (beta.22), with the locks regenerated via `just` (`rust-lock-refresh`, `payload-lock`, `third-party`).

## [0.1.0-beta.22] - 2026-12-17

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **Published only on PyPI** (2026-12-17, by owner order, `just pypi-publish-beta` channel): wheel `tepochcalli-0.1.0b22-py3-none-manylinux_2_39_x86_64.whl` (14.950.285 B, `upload_time` 2026-12-17T09:04:18.709955Z, sha256 `5528a2a8272bee8fc24a8bb41cb0f15cb80c5cd15a17549d749dfd829294c11d`); no tag, no GitHub Release and no push; probe `uvx --refresh --from tepochcalli==0.1.0b22 tepochcalli --version` → `tepochcalli 0.1.0-beta.22` on the 2nd attempt after 20 s (the 1st failed by index propagation); full `just ci` and `just coverage` omitted by express owner decision.
- **V-19 shows only the dependency delta (`d862c2e`):** NEW/UPDATE/DELETE by name instead of the full list; Update skips the screen and the sync if the delta is empty with a verified extra/venv.
- **Update migrates the real `tepochcalli.toml` in U2 (`2021df6`, ADR-031):** rename `api_key_env`→`env_name_api_key` keeping the value, commented `[extraction]` block added, conservative negatives, U1 backup + `600` write; C3/D3 preserve `[extraction]`.
- **`rag_status` exposes the effective `config.extraction` (`95bf4d3`, ADR-030):** the ceiling rises from 220 to 250 measured.
- **Justfile 880→520 lines (`ae2a0cd`):** 14 complex bash recipes extracted to `scripts/*.sh` (same names, identical `just --list`) and correction of `third-party` (it wrote outside the repo).
- **Maturin pin test re-pointed (`0a940c2`):** the pin is now verified against `scripts/rust-wheel.sh`.
- **Conservative comment pruning (`c80cbcb`):** −82 net lines; the bulk (whys/traces) is preserved.

**Status:** published only on PyPI (see the first bullet); no tag, no GitHub Release and no push. The bump is the one-version mirror of `44aaa97` (beta.21), with the locks regenerated via `just` (`rust-lock-refresh`, `payload-lock`, `third-party`).

## [0.1.0-beta.21] - 2026-12-16

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **Field hotfix over `0.1.0-beta.20`, published only on PyPI** (2026-12-16, by owner order, `just pypi-publish-beta` channel): wheel `tepochcalli-0.1.0b21-py3-none-manylinux_2_39_x86_64.whl` (14.930.820 B, `upload_time` 2026-12-17T03:57:05Z, sha256 `cc5db8b57bff7df2402ae57035adc207b5792e7d9990012d6b5e24c130086cfc`); no tag, no GitHub Release and no push; the bump is the usual one-version mirror (15 files plus this section and the generated locks). Origin regression: the `markitdown` 0.1.10 pin —`PdfLimits` with `max_total_chars=2_000_000` by default (≈1M output characters in two passes)— stopped indexing valid PDFs of 952 and 1313 pages indexable before beta.20, wrapped as “corrupt document”.
- **Configurable and sanitized extraction limits (over the base fix `a1c74c2`):** new `[extraction]` section in `tepochcalli.toml` with defaults of 100 MiB weight, 20M glyphs and 10M output characters, accepted only within bounded ranges (out of range: warning + default on load) and a single number for the weight cut and `PdfLimits.max_input_bytes`; `[chunking]` is bounded (size 256–32768, overlap 0–32767 and `overlap < size` pair, or both return to defaults).
- **Honest feedback of effective limits:** `index_refresh` returns in `files[]` the limit that failed (`size_bytes`/`limit_bytes` if weight; `limit_kind`/`limit_chars` if the PDF limit, without inventing a consumption that markitdown does not expose) and the converter responds `VALIDATION_ERROR` with `details` instead of the generic inaccessible-file one.
- **Rename with no alias in `[embedding]`:** the `api_key_env` key is now called `env_name_api_key`, with no compatibility alias (a toml with the old customized key emits a warning and uses the default; it must be renamed by hand); the README documents the per-document limits (“Per-document extraction limits”) with the field equivalences of 952/1313 pages.

## [0.1.0-beta.20] - 2026-12-16

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **Field hotfix over `0.1.0-beta.19`, published only on PyPI** (2026-12-16, by owner order, `just pypi-publish-beta` channel): wheel `tepochcalli-0.1.0b20-py3-none-manylinux_2_39_x86_64.whl` (14.924.359 B, `upload_time` 2026-12-16T22:38:31Z, sha256 `7037f830…f55fb45e05`); no tag, no GitHub Release and no push; the bump is the usual one-version mirror (15 files plus this section and the generated locks).
- **Full pin refresh (ADR-029 *Accepted*, FTR 2026-12-16; refines ADR-011/018/020/027/028):** payload Python — `cocoindex` 1.0.25→1.4.0 (private imports `DeadlineExceededError`/`default_env_loop` intact on the same path; `watchdog` 6→7.1.1), `markitdown` 0.1.9→0.1.10 (`test-converter` gate), `litellm` constraint `>=1.110.4,<1.111`→`>=1.113.5,<1.114`, **divergent `torch` per extra** (`cpu`/`rocm714`→2.15.0 with `triton-rocm` 3.9; `cu126`/`cu130` stay at 2.14.1 because 2.15 does not exist in those PyTorch indexes; ADR-027 CC ranges intact), `sentence-transformers` 6.3.0/`transformers` 5.27.1 and `huggingface-hub` 2.7.0 aligned venv+`HF_PIN`, `constraint-dependencies` floors to latest, dev `mypy` 2.4.1 (`--strict` green with no code changes)/`ruff` 0.17.7 double pin/`pytest`-`coverage`-`xdist` to latest · Rust `maturin` 1.16.0 ×3, `signal-hook` 0.4.6, `sha2` 0.11.3 (removes the lock duplicate; manual hex in `fetch`), `sysinfo` 0.40.5, `ureq` 3.6.0 and the rest in range · `uv` 0.13.16 in a separate commit with the `UV_PROJECT_ENVIRONMENT` quirk empirically re-verified (still in force) · `THIRD-PARTY.md` regenerated. Gaps declared in ADR-029: OSV audit of the relocked tree, torch 2.15+rocm7.14 gfx and CUDA/ROCm coverage not measurable on this machine.
- **`cocoindex` 1.4.0 chunking (beta.20 note):** the 1.4.0 `RecursiveSplitter` starts each chunk at the ATX line (official doc) and cuts cleanly at headings with overlap only inside prose; `heading` derivation includes the ATX that opens `char_start` (`HeadingScanner.heading_for_chunk`, `heading_before` intact) and an extracted document with `## Sheet` cites `Sheet` — **full reindex required upon updating**.
- **Single-shot latency gate with honest 429 (§Amendment beta.20 FZ-1; new module `latency_gate.py`, `app.py` 812→712):** each attempt is a single direct call to `litellm.aembedding` without the cocoindex op (SP3 falsified `num_retries=0`/`max_retries=0` on the op) hard-bounded with `asyncio.wait_for(threshold)` (SP2: execution bound, cancellation to the transport; 18276 ms anomaly not reproduced in doubles, declared), with a provider internal timeout with a 1 s margin over the threshold and a pre-import of `litellm` outside the stopwatch; `wait_for` decides the slow attempt; a 429 on the first attempt aborts in 1 attempt with `E_PROVIDER_LATENCY` and `details.cause="rate_limited"` (`details.cause ∈ {latency_gate, rate_limited}`, `attempts=1`, `attempts_ms=[elapsed]`), only slowness consumes the 3 attempts (3 slows ⇒ `latency_gate`, sum ≤30 s + declared overhead), precedence `locked > 429 > slowness` and other errors keep their current classification.
- **`search` in 3b form (§Amendment beta.20 FZ-1; conscious exception to D59):** the API read cut uses a single-shot direct op (`_DirectLiteLLMOp` in `backend`, `litellm.aembedding(..., timeout=120, max_retries=0)`, without the cocoindex retry layer; serialized loop and `api_cut` intact); the first 429 emerges and classifies `INTERNAL` + `details.cause="rate_limited"` in seconds, without exhausting the 120 s. Accepted cost: resilience against a transient per-minute 429 is lost.
- **Batched embeddings on write (§Amendment beta.20 FZ-2; new module `embed_batch.py`):** `_extract_and_embed` launches the document's `embed()` calls in windows of 64 over the op's internal batcher (`max_batch_size=64` fixed in `ops/litellm.py`) and harvests in order; one batch in flight per document (serialized concurrency preserved), `max_inflight=4` between files intact, W=3 breaker per batch, identical digest/order/payloads (sequential-vs-batched golden) and window errors with no hanging tasks. Pin measurement: the batcher runs the first `embed` of each window inline and groups the rest (`[1,63]` per window; 150 chunks ⇒ 6 requests); invariant tokens and cost (same text).
- **Update with no deferred `extra` flip and U4/U5 observability (§Amendment beta.20 FZ-4; new `installed_extra.rs`, `installer_venv.rs` intact at 1226):** the wizard persists the effective extra in `.tepochcalli/.installed-extra` and/or derives it from the venv's `torch-*.dist-info`; U5 reuses it (with API provider/`device=None` it keeps the installed one —field case venv cu126 ⇒ 0 torch uninstall/install—; with a local device it reuses the marker if it matches the torch and only re-probes vendor/CC if missing/mismatched); if the effective extra differs from the desired one, the V-19 gate announces the flip (`cpu → cu126`: the environment is reinstalled + cost) before charging it —the flip announced at V-19 forces the U5 sync even though `uv.lock` does not change and I5 is done, and the announcement lives inside the V-19 screen (survives the clear)—; `config embedder` only updates TOML+marker and never syncs the venv (sole callers of `run_deps_sync`: Install and U5); U4/U5 log stage `elapsed_ms` at INFO.

<!-- markdownlint-disable-next-line MD024 -->
### Added

- **beta.19 API field benchmarks in the README:** new row in §Performance (OpenCode AI `text-embedding-3-small`, 1536 dims: 5 PDFs / 3060 pages, 4983 new rows 1315→6298, 43m28s, 5327 requests, 2.0M input tokens, $0.04) plus an honest field note (persisted probe 461 ms; first gate attempt on the run 1313 ms; concurrent NTFS extraction 19,7–520,9 s, not comparable with btrfs/NVMe; ≈1 request per chunk ≈401 reported tokens).

## [0.1.0-beta.19] - 2026-12-16

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **Field hotfix over `0.1.0-beta.18`, published only on PyPI** (2026-12-16, by owner order, `just pypi-publish-beta` channel): no tag, no GitHub Release and no push in this preparation; the bump is the usual one-version mirror (15 files plus this section and the generated locks).
- **Up-to-3-attempts latency gate in `index_refresh` (API provider only; changes beta.18's 1-call gate):** the gate op is built once per refresh and reused in up to 3 sequential attempts of the same measurement as the wizard probe (`embed("test")` with `perf_counter`, with no waits of its own), each bounded to the 10000 ms threshold (gate construction timeout = threshold; beating it —including `DeadlineExceededError`— counts as a slow attempt and bounds the op's internal retries); cut at the first attempt `<=10000` ms and abort only if all 3 exceed the threshold, with `E_PROVIDER_LATENCY` and additive `details` `{attempts_ms, attempts: 3}` (+ `latency_ms` of the last attempt). Non-deadline failure ⇒ current classification, never the gate's code; in local/`none`, zero extra calls, and `add_source`'s internal refresh remains exempt (`latency_gate=False`).
- **Embed deadline bounded to 120 s on write/read (addendum D-ATTEMPTS; changes the op's 600 s default):** the write lifespan op and the read op are built with `timeout=120` (single existing constant) ⇒ max. 8 layer attempts per call versus 24 at 600 s; the gate keeps its own 10 s deadline per attempt and `cause:"timeout"` still comes out of the current table for deadline deaths.

<!-- markdownlint-disable-next-line MD024 -->
### Added

- **`files[]` distinguishes `embed_failed` from `extraction_failed` (field hotfix over `0.1.0-beta.18`):** new stable token for embedder failures in the core (429/timeout/5xx/auth…), with an additive `cause` field from the closed vocabulary (`auth`, `not_found`, `bad_request`, `rate_limited`, `timeout`, `network`; `null` if unclassified) only on `error` entries; `ms` measures extraction+chunking+embed (core) + sealing, until the failure. `extraction_failed` remains only for honest extraction failures (corrupt/layerless markitdown, UTF-8, read `OSError`, hash TOCTOU) —it no longer disguises a rate-limit as “corrupt PDF”.
- **W=3 circuit-breaker per refresh in addendum D-ATTEMPTS (field hotfix over `0.1.0-beta.18`):** after 3 consecutive embed failures in cores, the breaker latches and pending cores exit `embed_failed` (with the last `cause` of the closed vocabulary) with no extraction or embedder call; a success resets the count, in-flight cores are not cancelled and the refresh returns its normal `RefreshReport`, with no new tool code.

## [0.1.0-beta.18] - 2026-12-15

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **Field hotfix over `0.1.0-beta.17`, published only on PyPI** (2026-12-15, by owner order, `just pypi-publish-beta` channel of betas b11–b15): no tag, no GitHub Release and no push in this preparation; the bump is the usual one-version mirror (14 files plus this section and the generated locks).
- **V-12 sanitization with re-asking (behavior change):** the base follows the current `validated_api_base` rules; the ID is accepted with no internal whitespace/control, no `://`, quotes, backslash or backtick, no leading `-` and length ≤512, and the key is registered with `note_secrets` before the probe without appearing in any error. Empty ID or key no longer abort silently: the same prompt is re-asked with a static ⚠️ and no echo (Esc still exits); the hand-edited TOML loader is not hardened further in beta.18 except for evidenced parity.

<!-- markdownlint-disable-next-line MD024 -->
### Added

- **Latency gate in `index_refresh` (API provider only):** after the lock and before walking any file, exactly 1 `test` probe call through the same embedder construction; if it takes >10000 ms it aborts with nothing indexed with the new `E_PROVIDER_LATENCY` (`details.cause="latency_gate"`, measured `latency_ms`, `threshold_ms: 10000`; constant `LATENCY_GATE_THRESHOLD_MS = 10_000`) and if the call fails the current classification rules. In local/`none`, zero extra calls; `add_source`'s internal refresh passes `latency_gate=False` (exempt: the freshly written file is always indexed, with no extra probe) and `search`/conversion remain without a gate.
- **API performance and cost benchmarks in the README:** new subsection in §Performance with the beta.17 field — Go `qwen3-embedding-8b` (refresh A 351 pages, 1472.24 s, 97 requests and < $0.01 according to the dashboard; refresh B 444 pages, 617.66 s) and free OpenRouter (795 pages, 190.29 s, $0) — with a labelled DERIVED rule of three (cost over reported tokens, time over measured pages/chars) and the flag that the 31.0k reported tokens do not match chars/4, with no cause asserted.

<!-- markdownlint-disable-next-line MD024 -->
### Fixed

- **V-12: one prompt per field, no duplication:** the screen no longer paints field labels or fake “▶️ Type…” lines —the body remains the files to touch and the key warning (mode `600`/gitignored)—; each field is asked only once, in base→ID→key order, with label+example+help in the single `dialoguer` prompt (e.g. `https://openrouter.ai/api/v1/` without `/embeddings` and `nvidia/nemotron-3.5-embed-8b:free`).
- **Manual probe with a V-13-style progress screen:** “Test model” no longer leaves the view mute for up to 8,3 s: it runs inside a `ui.run_stages` operation (clean view, spinner+bar, “Testing embedded model” stage, initial host-only log line `POST {host}/embeddings — 1 call`, no key, userinfo or body) and, on exit, the result panel (Embedding OK dims/latency or ⚠️ for the retained cause) is repainted clean before Accept/Cancel; on non-TTY it remains inline without ANSI.

## [0.1.0-beta.17] - 2026-12-15

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **Field hotfix over `0.1.0-beta.16`, published only on PyPI** (2026-12-15, by owner order, `just pypi-publish-beta` channel of betas b11–b15): no tag, no GitHub Release and no push in this preparation; the bump is the usual one-version mirror (14 files plus this section and the generated locks).

<!-- markdownlint-disable-next-line MD024 -->
### Added

- **`api_base`/`api_version` with single construction and manual probe in V-12:** `[embedding]` gains an additive `api_base` (Azure exception bounded to its path via `api_version`); write and read share a single API op construction and provider failures are classified with no new code with `details.cause`. The wizard asks for the base as an optional free field (no presets) and can test the model with exactly one real call: success by itself writes nothing and failure saves no configuration.
- **`last_probe` persisted after an OK probe:** the summary of the last successful manual probe (dimensions + latency) remains in `rag_status.embedder.last_probe`; with no successful probe, the field is absent.
- **Additive refresh and state reporting:** `index_refresh.files` lists only binary documents and files with problems (omitted if there is no detail, frozen keys intact) and `rag_status` gains, omitted if absent, the `api_base` host, the in-progress conversion flag and the last probe.

<!-- markdownlint-disable-next-line MD024 -->
### Fixed

- **Synchronous conversion cancellable at 1 h in a subprocess with no orphans:** `convert_document`/`convert_base64`/`add_source` no longer abandon parsing at 120 s; the handler waits in a subprocess bounded by `timeout.execution` = 3600000 ms in the payload and, on expiry or cancellation, parsing ends before responding (`.md` is only written if it finished within the bound).
- **MCP transport survival after pipe close and persistent log:** `__main__` captures the client's stdio pipe close and exits cleanly with no traceback, and the server writes a persistent log rotated 5 MB × 3 under `.tepochcalli/logs/` (secrets redacted), with `stdout` exclusive to JSON-RPC.
- **Read embed serialized in a dedicated loop:** out goes the per-call `asyncio.run` on the hot path; a single persistent-loop thread and an inference lock serialize the read embed (the first load happens once, under a lock).
- **Headings derived only where the extract carries ATX:** `heading` is derived with the real scanner also in extracted documents (Office emits `#`); where there is no ATX —markitdown's PDF does not carry them— honest `null` remains, with no invented heuristic.
- **Content memo with path re-sealing:** the expensive part of `index_file` is memoized by content sha256 + config (not by path): renaming or moving a file no longer re-extracts or re-embeds, and the thin layer re-seals the current path on upsert so citations never carry the old path.

## [0.1.0-beta.16] - 2026-12-11

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **Formal publication by tag — first beta through the contractual channel** (CONTRIBUTING §6): the `tepochcalli-v0.1.0-beta.16` tag triggers `publish.yml` (PyPI wheel) and `release.yml` (payload tar + sha256 as prerelease); betas b11–b15 went only to PyPI with no tag. Wheel built and verified locally (`rust-wheel-verify`: `uvx OK`, payload 952 files = `git ls-files`) by owner order (2026-12-11).
- **Visible progress with `TERM` dumb or absent** (commit `ddb0938`, product class): `has_tty()` now additionally requires `!console::is_dumb()` —the same predicate as indicatif— and `repaint_header()` is gated with `clears_on_screen()`. Before, the bar was born hidden (`ProgressDrawTarget::hidden()` under `TERM=dumb`) and the wizard painted NO progress; byte-by-byte reproduction in CI with `TERM=dumb`, origin of the 2 PTY tests in red.
- **Windows compilation restored** (commit `d7db2f1`): `SigintGuard::new` split by `cfg` (on Windows it returns `None`, documented contract) and `kill_group(&mut Child)` on both targets; it closes E0433/E0596 of `std_proc.rs`, uncovered when fixing the `wheels` staging. Known gap: Ctrl+C at a prompt does not become `UserAborted` on Windows.
- **Hardened CI gate** (commit `f799ca1`): gitleaks allowlist with 4 exact regexes of verified test fixtures (no rules disabled) and `wheel-data/` staging in `wheels.yml` via `git archive` (maturin died with “No such data directory”; the 5 targets build).
- **Included documentation debugging** (commits `faf61d1`, `a2f2827`): ADR-003/006/013/026 → `docs/adr/deprecated/` with a `deprecated/README.md` index; `## 8. Change log` removed from `docs/BACKLOG.md` with its sole evidence migrated to `## [Unreleased]`; `docs/TECH_DEBT.md` rewritten (60 pending / 31 completed; five owner topics; TD-94 unimplemented alpha proposal); 15 `BACKLOG §8` pointers in active ADRs → `CHANGELOG.md`; `wizard-cli-vistas.md` 591→489 and `spec-embeddings.md` 556→497. These two commits were documentation-only: they touched neither `crates/` nor `obsidian-workspace/`.

## [0.1.0-beta.15] - 2026-12-11

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **`[chunking]` section generated by default** (`de650ef`): the wizard builders
  emit `[chunking]` with 1536/192 bytes and the `.example` comments;
  `with_trust_remote_code` inserts before `[chunking]`. Change C3 and Delete D3
  preserve a customized `[chunking]` verbatim by splice, and Update still does not
  touch the toml (ADR-024).
- **Additive `index.configured_roots` in `rag_status`** (`f6be31c`): it exposes the
  roots configured from the `INDEXER_DIR` seam; `available_roots`,
  `last_refresh_roots` and D67 remain intact. Tool, payload skill and spec are made
  clear about what each root set is (worst-case budget estimate ≈ 214 < 220, ADR-025).

<!-- markdownlint-disable-next-line MD024 -->
### Fixed

- **Embedder concurrency** (`f6be31c`): the server protects `_backend` and
  `_config_snapshot` with a single `RLock` (nested calls confirmed risk-free),
  the backend serializes reader construction, and the local embedder logs the
  cut detail and retries once before mapping the error as before
  (no new codes) — the transient race of reads disappears.
- **First cold indexing documented as normal (F1, no code change)**:
  251 s the first versus 13 s warm is inherent cost of in-process startup
  (CocoIndex lifespan once per process, lazy SentenceTransformer load +
  torch/CUDA import and first LMDB/table creation inside the first refresh;
  local snapshot, no download). That write and read load separately remains as an
  optional future improvement, not fixed in this version.

## [0.1.0-beta.14] - 2026-12-11

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **Full UI in English** (`fbe03ea`): rows 1-12 of the visual audit — V-19/V-20,
  the gate, the `degraded` state and the aliases are in English — and the
  `[Installer logs]` line removed from the operation screens.
- **Torch by compute capability** (`f16aa7f`, [ADR-027](docs/adr/adr-027-torch-por-compute-capability.md)):
  the probe returns `name,compute_cap` and the wizard maps the device with that probe —
  CUDA with 5.0 ≤ CC < 7.5 syncs the `cu126` extra; the rest of CUDA (≥ 7.5,
  unknown, < 5.0) uses `cu130`. The payload gains the `cu126` extra with pairwise conflicts
  `cpu`/`cu126`/`cu130` in a single lock (180 packages).
- **CPU retry after gate failure** (`558bcb3`): if the Install gate fails, an
  explicit CPU-retry prompt is offered — no re-download, it persists
  `device = cpu` — or rollback if aborted; the decision belongs to the user, never a
  silent fallback.

<!-- markdownlint-disable-next-line MD024 -->
### Fixed

- **Unsupported-device precheck** (`558bcb3`): `embed-check` responds with the typed error
  `E_DEVICE_UNSUPPORTED` when the GPU cannot run the chosen variant,
  instead of dying with the generic gate failure after downloading and installing.

## [0.1.0-beta.13] - 2026-12-10

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **Hybrid UI** (`7539c89`, `3f17568`): clean views between screens, real pause of
  the progress bar at prompts, V-19/V-20 full-screen (`Screen`), internal panels
  to the log, out go the duplicated `*complete` items, `clear` decoupled from `NO_COLOR` and
  trail `[INFO C]` at operation close.
- **ChangeEmbedder** (`1133fbe`, `f464096`): the verification gate no longer re-downloads the
  model (local snapshot with `HF_HUB_OFFLINE` + `verify`), `Summary` reports the correct embedder
  after the change and the C1 scan ignores `HF_HOME` junk.

<!-- markdownlint-disable-next-line MD024 -->
### Fixed

- **Cancellable ChangeEmbedder** (`1133fbe`): the change path uses `CancelAwareProc`,
  so user cancellation also stops the processes launched from Change,
  not only those from Install.
- **MCP `protocol: legacy`** (`0bbe2d8`): the managed `tepochcalli-rag` entry fixes
  `"protocol": "legacy"`; `Update` repairs vaults already created with beta.12, which
  were left without that key.
- **Local only**: one-version bump `0.1.0-beta.12` → `0.1.0-beta.13` in the live carriers
  (`0.1.0b13` in `uv.lock`), including the deferred example of
  `.github/workflows/release.yml`; preparation **with nothing published** by owner decision:
  no tag, no Release, no PyPI and no push.

## [0.1.0-beta.12] - 2026-12-10

<!-- markdownlint-disable-next-line MD024 -->
### Added

- **Torch by device** (S3 `c3d16de`, [ADR-026](docs/adr/deprecated/adr-026-torch-por-device.md)
  `3d94717`): `torch` leaves the direct dependencies to conflicting extras `cpu`/`cu130`
  in a single universal lock, with `[tool.uv.sources]` per extra; the wizard syncs with
  `--frozen --no-dev --extra` according to the persisted `device` (`cuda`/`cuda:N` ⇒ `cu130`) and
  `UV_LINK_MODE=copy`, and the `embed-check` gate receives `--device` up to
  `SentenceTransformer(device=...)`, with no silent fallback. The development venv fixes
  `--extra cpu` (without it the default resolution installed the cu130 stack over the CPU:
  measured, 20 packages and ~4 min of copy on NTFS).
- **V-19 with a filtered list** (S4 `cf70c51`): before consent, the locked packages of the
  `uv.lock` filtered by the chosen extra are listed (`cpu` excludes the
  `+cu130` entry and the `nvidia-*`/`triton`/`cuda-*` subtree; `cu130` excludes `+cpu`);
  unreadable lock ⇒ generic body and `--non-interactive` warns only the count.
- **Opt-in V-20** (S4 `cf70c51`): gate before `embed-check` in Install I5 and in
  Change-Embedder (skipping is the default option; the announced duration comes from
  `gate_timeout()`); skipping is not a failure — Install continues with null `dims` and `verify` runs,
  Change applies the config unverified and both closings warn of an unverified model;
  non-interactive omits with the log milestone `gate omitted: non-interactive` and `Esc` propagates
  `UserAborted` to rollback. Update carries no V-20.
- **One bar with a visible stage** (S4 `75cbb33`): suspension seam
  (`LiveOutput::set_suspended`/`suspended_print`) so prompts and panels do not fight with
  `indicatif` on stderr; persistent header (`ProgressSpec`: vault, files/dirs, ESC warning
  and logs zone) at the five operation sites; stage nomenclature
  (`Stage::name` + `ui_label`) fixed before each I1–I5 and C/D sub-step; the child's `tqdm`
  line is a suffix of the composite message (stage · done · elapsed · ETA) and the child's
  `stdout` drains live as `stderr`; writing in operation goes through
  `ports::emit_log`.
- **Faithful log and observable gate** (S2 `24f17ab`): the child's full line travels to the
  file (`log_full`) and the screen keeps the 100-column cut; the collected `stdout`
  is dumped to the log bounded to 200 lines with a marker; each spawn leaves a `DEBUG`
  with program/`argv`/`cwd` and environment keys only (never values); the
  V-18 rollback announcement is mirrored to the run log; each gate sub-milestone leaves its
  `gate substep started` line and the monitor emits a heartbeat if unchanged for >60 s.

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **Gate budget**: 900 s → 1800 s with a `TEPOCHCALLI_GATE_TIMEOUT_SECS` override
  (invalid/`0` ⇒ default); evidence: cold run on NTFS dead at 900 s with no progress.
  `embed-check` startup no longer imports `cocoindex` or the `lancedb`
  connector (`resolve_vault_root` to `config.py`; `__main__` with no `.app`).
- **Live V-18 and return to the menu** (S4 `cf70c51`): `InstallSnapshot::restore_plan`
  predicts the restore list and the rollback screen is painted before compensating,
  under its own bar with per-block progress; in the menu flow every compensated failure
  returns to the menu saving `pending_exit`, which is delivered upon choosing Exit (the
  direct subcommands keep their immediate 41/42/130 codes).

<!-- markdownlint-disable-next-line MD024 -->
### Fixed

- **Editable-venv verification and residue purge** (S1 `6d5d535`): I5 required the
  physical `tepochcalli_mcp` directory in `site-packages`, but `uv sync --frozen` installs
  the editable payload (dist-info + `__editable__` finder); verification accepts both
  forms and the failure detail names searched paths, entries and what was expected. Compensation
  additionally purges generated `__pycache__`/`*.egg-info` and the `db/` created in
  that run (it keeps a preexisting one with content); complete model snapshots
  are kept by design ([ADR-023](docs/adr/adr-023-instalacion-por-etapas.md)
  §4.6).
- **Open risks** (no dressing up): the `cu130` sync **has not been exercised
  end to end on GPU hardware** (lock resolution only: `torch
  2.14.1+cu130` published on the index; the gate with `--device` is covered by tests
  with fakes); a clean cold installation on NTFS may exceed 15 min even
  skipping the V-20 gate (model download + dependency copy); the gate is now
  opt-in by default-skip, so the unverified-model path (warning at the
  close) remains the usual route, not an exceptional one. Minor residuals of this wave:
  `Esc` at the menu exits with 41 instead of returning `pending_exit`, the unverified-model
  warning of Install travels on a log line and not on the V-17 screen, and the
  I2 download shares the raised 1800 s constant.
- **Local only**: one-version bump `0.1.0-beta.11` → `0.1.0-beta.12` in the 10 canonical files
  (`0.1.0b12` in `uv.lock`) + `pypi-publish-beta` default (the
  `.github/workflows/release.yml` example is not touched: no workflow editing in this
  preparation); **no tag, no Release, no PyPI, no push** — publication remains
  pending an express owner order.

## [0.1.0-beta.11] - 2026-12-08

<!-- markdownlint-disable-next-line MD024 -->
### Added

- **Staged Install I1–I5** (S3 `f93556a`): per-operation `Stage` enum, payload-wins tree
  union + `mcp.servers.tepochcalli-rag` merge (I1), S2 downloader skipped with “Set up
  later” (I2), only `tepochcalli.toml` (I3), V-19 gate (I4: `--non-interactive` ⇒ YES+WARN),
  pinned `uv` + `venv` + `uv sync` + `test-embed` gate + `index-meta.json` with `revision` (I5);
  `--skip-model`, per-stage `--resume` and legacy b10 `.install-state` mapped.
- **Update U1–U5** (S4 `cb82042`): `.tepochcalli-backup-<UTC>/` backup with exactly 2 files
  (dir 700, files 600), a refresh that keeps `[embedding]`/`api_key`, scope only to the 3
  managed entries (`AGENTS.md` and `MODEL_DIR` untouchable), byte-by-byte rollback + staging purge.
- **Change/Delete C1–C3/D1–D3** (S5 `e7fb0ae`): 4 modules <500, accumulation with no HEAD re-download,
  warning “stale index until `index_refresh`”; `swap.rs` (925) and `embedder_gc.rs` (139)
  deleted, `--keep-previous` dead.
- **Remove R1–R4** (S6 `4d145ab`): P6 order (harness → `MODEL_DIR` → `.tepochcalli/`), honest V-18
  with no restore, “Finish removal” after SIGINT, V-17 deleted/preserved.
- **Leveled log + visible CUDA** (S7 `15c2612`): `tracing` 0.1.44 + `subscriber` 0.3.23 +
  `appender` 0.2.5, `run-<pid>.log` in `state_dir()`, trail `[HH:MM:SS.mmm LEVEL stage]`,
  beta⇒DEBUG / stable⇒WARN, precedence `TEPOCHCALLI_LOG`>`RUST_LOG`; `hf_`/`sk-` scrub in
  file and trail with a redactor unit; CPU/CUDA/`cuda:N` selector in V-08/V-10/V-14.
- **HF-CLI downloader** (S2 `f279382`): `uvx --from "huggingface_hub==1.33.0" hf download
  --revision <sha>` with cwd `state_dir()`, SHA via `hf models info --format json`, total by
  `--dry-run` (None with no network, no invented `%`), tqdm stderr→bar, SIGINT killpg + purge only
  partials.
- **Isolated pin `test_mcp_server.py:329`**: `rag_status.config` gains `model_dir` (short relative)
  and the contract assert requires it in order.
- **Skill `latex-document-skill`** (`197d534`): 40th payload skill — LaTeX to PDF (curriculum,
  papers, theses, posters, forms, mail-merge, diff, charts) with 116 files (8,2 MB); the
  81 previews of `examples/` are retired in `8f298a9` because they are not runtime and left the wheel above
  its 20 MiB ceiling.

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **Canonical plural `MODEL_DIR`** (S1 `eb20fcb`): `config.py` resolves from the `MODEL_DIR` env,
  default `.tepochcalli/models`; B′ boundary (`..`/symlink ⇒ `VALIDATION_ERROR`); `rag_status`
  publishes `config.model_dir`; `opencode.json` + `wheel-data` mirror + `.gitignore` (staging/backup)
  and `edit` deny over staging.
- **[ADR-025](docs/adr/adr-025-techo-rag-status-220.md)** Accepted 2026-12-08: `rag_status` ceiling
  200→220 for `config.model_dir` — healthy measured 157 · `none` 167 · mismatch 157 · 3 roots 174 ·
  diagnostic 205<220; short relative form (margin 15).
- **Split spec** (S3, TD-82/TD-83 closed): `spec-installer-wizard.md` 365 + history 375
  (both <500); 323 tests rewritten with `Stage`; `grep F[1-8]` only commented history.
- **CP-8 gates green**: `just quality` (771 unit) · `test-mcp-wire` 28 · `test-acceptance` 10 ·
  `rust-ci` · `test-engine` 80 · `test-converter` 12 · `coverage` 96 % (983 passed) · `md-lint`
  0/83 · `mermaid-check` · `code-reviewer` review GO with minors (M-1/M-2 applied).
- **Payload wins on managed entries**: Install moves to tree union with the payload winning in
  `.opencode/`/`.tepochcalli/` and key-by-key `opencode.json` merge (ADR-024, `5b32eff`).
- **`MODEL_DIR` reader** (`07d71c3`): the wizard resolves and obeys the `MODEL_DIR` of the
  `opencode.json` instead of the fixed default.
- **`search` performance** (`63069d8`): it avoids projecting the whole index on every search.

<!-- markdownlint-disable-next-line MD024 -->
### Fixed

- **Partial snapshot** (`a5e643f`): reusing a snapshot requires real config and weights; a
  half-made directory stops passing as an installed model (P0).
- **Install repairs managed entries** (`5b32eff`): reinstalling republishes `.opencode/`,
  `.tepochcalli/` and the `opencode.json` merge; before, an incomplete tree remained unrepaired (P0).
- **`remove` requires a vault** (`39c39ce`): with no valid vault it deletes no managed entries.
- **`api_key` in the backup** (`01ced38`): `.tepochcalli-backup-<UTC>/` is ignored before copying
  and ends up neither versioned nor in staging.
- **`publish.yml` with no payload staging** (preexisting gap): in a clean checkout
  `wheel-data/` is gitignored and maturin 1.15 aborts with “No such data directory”; the job
  installs pinned `just` 1.59.0 and runs `just rust-wheel-verify` (staging from `git ls-files`,
  ceiling, content and `--version`) before publishing. Measured beta.11 wheel: 13,3 MiB.
- **URL with credentials** (`5eafec7`): the `userinfo` of the URLs that `install` announces is redacted.
- **Log fallback** (`f8fb96c`): the screen redacts secrets even with no subscriber.
- **HF argv** (`efb7e08`): it validates id and revision and isolates the child's argv with `--`.
- **`config.valid`** (`fcb6953`): an accepted `MODEL_DIR` warning does not invalidate the configuration.
- **Default symlink** (`84d33c4`): the canonical `MODEL_DIR` default is accepted with a
  `models` symlink.
- **Absolute path in the error** (`6f2c502`): the `MODEL_DIR` failure does not leak the vault path.
- **D2/D3 order** (`ec700bb`): `none` is written before deleting the embedder snapshot.
- **`adapters/logging.rs` header**: stretch 501–700 → 701–1000 with a warning to refactor
  ASAP (it measures 720; a single cohesive seam, without splitting the file in this commit).
- **Open risks** (they do not block; they go as `shortcut:` in the code where applicable):
  coarse exclusion probe in I2 — `shortcut: possible find *.onnx with real network, verify
  with a real download`; `trust_remote_code` token not migrated — `shortcut: migrate the token to the
  CLI downloader`; C2 with no live `%` — `shortcut: milestones only, no percentage`; C2 with no `test-embed` gate
  gate — `shortcut: corruption is detected in index_refresh`; staging heuristic with
  possible imprecise title — `shortcut: only deletes staging, never the vault`; I5 smoke not
  verified as preexisting; `logging.rs` with little margin + `shortcut:` in ports (plain text
  outside `run_stages`).
- **Local only**: one-version bump `0.1.0-beta.10` → `0.1.0-beta.11` in the 11 canonical files
  (`0.1.0b11` in `uv.lock`) + `pypi-publish-beta` default; **no tag, no Release, no PyPI,
  no push** — publication only on an express owner order.

## [0.1.0-beta.10] - 2026-12-04

<!-- markdownlint-disable-next-line MD024 -->
### Added

- **Re-index warning upon model change**: F6 (and the `config embedder` swap) warns that
  the index must be rebuilt with the new embedder (`039bd3f`).
- **Incremental log `install-<pid>.log`** from wizard startup, not only from the phase that
  opens it (`7a98d14`).
- **Compensation progress**: `rollback: removing … n/total · N%` with the cause per path
  (`54712d0`).

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **Install no longer builds the index**: F7 only writes `index-meta.json` and the index build
  is deferred to the harness (`index_refresh` of the MCP, idempotent and rebuildable from scratch);
  `index-meta.json` now means “configured embedder” (`039bd3f`).
- **Structural F8 verification in Rust**, with no Python startup: MCP entry, interpreter,
  `tepochcalli_mcp` in `site-packages`, `provider` and `index-meta.json` — **1,1 s** measured versus
  the **>300 s** of the `rag_status` probe (`ab18b0b`).
- The **first search** of the harness pays the ML stack import (~250 s measured): install no longer
  pays it, the first `search` does. F5 still copies **2,1 GB** per install, with no `--resume`.
  **Local only**: no tag, Release or PyPI.

<!-- markdownlint-disable-next-line MD024 -->
### Fixed

- The **failure panel shows real `status:` and `detail:`** (stderr, exit or signal), on screen and
  in the log (`8cb53dc`).
- **Summary only celebrates with exit 0**; it no longer reports success after a compensation (`4d63990`).
- **`(compensated)` is not asserted prematurely**: `PhaseFailed` is reported without that suffix until
  compensation finishes (`8cb53dc`).

## [0.1.0-beta.9] - 2026-12-04

<!-- markdownlint-disable-next-line MD024 -->
### Added

- **Full interface in English** —screens, menus, prompts, progress, errors and `--help`— with the
  repository documentation in Spanish (`73f2dc2`, `3d9a3af`, `32f4bd9`).
- **`Esc` in the text boxes** (V-11 ID, V-12 API key) returns to the main menu without cancelling the
  installation; `Ctrl+C` remains the global cancellation (exit 41 at a prompt, V-18 in phases that
  write or download).
- **Header with installed model and device** at the menu and on screens, and more feedback/logs in
  Update, Remove and the download (`1b35105`).
- **Real download weight before confirming**: bytes of `dry_run=True` filtered by
  `allow_patterns`, derived from the chosen model + revision, with the needed free space
  (staging ≈2×) and `unknown (offline)` if the probe fails — never an invented value nor a default
  model.
- **Live stderr**: the child's stdout and stderr drain in parallel threads; the `tqdm`
  line (`\r`, ANSI out, 100 columns) updates the bar and the rest goes as a log on top; with no TTY the
  same lines come out as plain text, at most one per second (`b91947a`).
- **Sub-milestones with real time** in F5 (venv, packages, imports), F6 (ML stack, download, load,
  write) and F7 (index), in H7 (scope to scope) and in H8 (batches of 512 entries, ≤4 reports/s,
  `%` only with the total of the prior walk) (`b91947a`, `67ad351`).
- **`TEPOCHCALLI_PROBE_TIMEOUT_SECS`**: default 120 s in production; only the F8 test raises it for
  the `rag_status` probe over fuseblk (>300 s measured), which turned the gate red for latency and not
  for wiring (`f06cba1`).

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **Weight-filtered download**: `openvino_model.*` stays out of the patterns together with
  `onnx`/`tf`/`pytorch`, so the shown weight and the downloaded weight match. Spot measurement of
  reference: **1.905 GB → 0.658 GB** — measured figure, not a requirement nor a code constant.
  The bar is forced on stderr when there is no TTY and the hub cache is cleared after publishing the
  stable snapshot (`075d639`).
- **Atomic staging** (ADR-022): the new content is materialized and validated in
  `.tepochcalli-staging/` and published by `rename` per entry; **no journal or backup**. Remove
  deletes directly (it renames to staging and deletes it) and its cancellation leaves the staging to delete
  (`df08222`).

<!-- markdownlint-disable-next-line MD024 -->
### Fixed

- The `tqdm` bar no longer stays mute on pipe: it is drawn on stderr when there is no TTY (`075d639`).
- F8 gate flake on fuseblk from the fixed 120 s probe timeout (now configurable by
  environment, production default intact) (`f06cba1`).

### Limitations

- On Windows publication by `rename` uses `Replace`, which is not atomic; staging remains
  written but the substitution may not be.
- `remove` still deletes ~45.000 files: batches report progress, they do not speed up deletion.
- The **venv remains inside the vault** (owner decision 2026-12-04): moving it to
  `state_dir()` was evaluated to avoid ~45.000 inodes on NTFS and was rejected; the cost of F5/H8 on fuseblk
  is declared.

<!-- markdownlint-disable-next-line MD024 -->
### Docs

- [ADR-022](docs/adr/adr-022-instalacion-staging-atomico.md) Accepted 2026-12-04 (replaces the
  journal + backup of ADR-016) and in-place amendments to ADR-019 (`Esc`→menu, English UI) and
  `spec-installer-wizard`; `docs/BACKLOG.md` §8 records the filtered download, progress and the
  venv decision.
- One-version bump `0.1.0-beta.8` → `0.1.0-beta.9` in the 11 canonical files (`0.1.0b9` in
  `uv.lock`) and in the Justfile's `pypi-publish-beta` default. **Local only**: no tag,
  Release or PyPI; published `0.1.0b8` is not retired.

## [0.1.0-beta.8] - 2026-12-04

<!-- markdownlint-disable-next-line MD024 -->
### Added

- **Wizard graph as pure data**: the 6 flow paths (Install, Change Embedder ×3, Update,
  Remove) are painted from a single source and the menu walks them before dispatching; V-07…V-17
  share header, separator, help, `📂` and footer with the rest of the screens.
- **Visible `->` selector on V-01/V-05** and on every screen; V-05 shows `Yes`/`No`
  explicitly and V-18 names the restored files.

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **Clean screens (owner order 2026-12-04)**: each V-* transition clears the previous one with
  `\x1b[H\x1b[2J\x1b[3J` on the same terminal, with no alternate-screen; no-op on pipe or with
  `NO_COLOR`. It repeals “natural scroll / no Clear; the previous output remains visible”
  ([ADR-019](docs/adr/adr-019-asistente-cli-consola.md) §Amendment 2026-12-04, Accepted).
- **V-14 behind the confirmation**: V-11/V-12 answers travel to the in-memory mailbox before
  V-05, so the files/hardware screen is no longer painted under the bar; V-18 enters with the
  common block and, after a 41, returns to the menu per the restored state.
- **Declared limitations** (no new TD): direct entries to `install`/`update`/
  `remove`/`config embedder` still use a simple `stage_header` and do not paint the common block; V-09
  reuses the swap with `provider=none` + GC; the return to menu after V-18 from a 41 is covered
  by a code branch, not by PTY.

<!-- markdownlint-disable-next-line MD024 -->
### Fixed

- UI correction delivered in 6 commits (`df0a502`, `3da5616`, `c5833a8`, `6ece9eb`, `81a522c`,
  `198a3f8`) over the `0.1.0-beta.7` wheel that the owner tested: accumulated screens like a log,
  invisible selector, V-14 before the confirmation and V-18 with no common block or return to the menu.

<!-- markdownlint-disable-next-line MD024 -->
### Docs

- [ADR-019](docs/adr/adr-019-asistente-cli-consola.md) amended in place with
  `## Amendment 2026-12-04 (Accepted)` (original Accepted text intact); `docs/BACKLOG.md` §8,
  `docs/WORKFLOW.md`, `docs/backlog/wizard-cli-flujo-consola.md`, `decisiones.md`, `APPFLOW.md`,
  `ARCHITECTURE.md` and `spec-installer-wizard.md` aligned. The owner's snapshot remains
  byte-identical: it is a visual guide, not a literal inventory — `Configure later (no
  index, degraded RAG)` is preserved on V-10/V-14 although the paste shows only 4 rows.
- One-version bump `0.1.0-beta.7` → `0.1.0-beta.8` in the 11 canonical files (`0.1.0b8` in
  `uv.lock`) and in the Justfile's `pypi-publish-beta` default. **Local only**: no tag,
  Release or PyPI; the published `0.1.0b7` wheel is not retired.

<!-- markdownlint-disable-next-line MD024 -->
### Security

- No new credentials or permission changes: cleanup emits ANSI only on a TTY with color and
  is no-op on pipe/`NO_COLOR`, so redirected output remains plain, parseable text.

## [0.1.0-beta.7] - 2026-12-03

<!-- markdownlint-disable-next-line MD024 -->
### Added

- **Console CLI wizard ([ADR-019](docs/adr/adr-019-asistente-cli-consola.md))**: the full-screen
  TUI is retired (`ratatui 0.30`/`crossterm 0.29`) and the assistant moves to console blocks
  with `dialoguer 0.12` + `indicatif`. Seven slices S1–S7 and 71 UI tests with a V-01…V-18 menu,
  canonical `remove` (`uninstall`/`desinstall` remain as deprecated aliases that expire at stable `0.1.0`),
  Ctrl+C by scope and V-18 that warns before compensating and admits forced exit (130).
- **Embedders with no default ([ADR-020](docs/adr/adr-020-catalogo-embedders-sin-default.md))**: there is no
  default or preselected model. V-10 asks **how to run** (CPU, CUDA only if there is a GPU,
  API Key, Configure later or Cancel) and the HuggingFace ID is typed on V-11/V-12, sanitized to
  embedding tags and verified by the `test-embed` gate; with no model, `degraded` RAG with
  `provider none` and `E_NO_EMBEDDER`.
- **✅/⚠️/⛔ badge over the typed ID**: classification against the host hardware uses real HF metadata
  — `ram_mb` from `safetensors.parameters.total`, `disk_mb` from `siblings[].size`
  with `?blobs=true` and, with no `safetensors`, an estimate by file weight — and is shown at the
  pre-gate confirmation; with no data the badge is `Unknown`, never an invented figure.
- **`install --non-interactive --model <id> --revision <sha40>`**: headless mode can install a
  model again; the four invalid uses exit 2 before touching network or TTY.
- **Payload embedded in the wheel**: `[tool.maturin] data = "wheel-data"` with the tree at
  `wheel-data/data/obsidian-workspace/`; resolution `TEPOCHCALLI_PAYLOAD_DIR` →
  `current_exe().canonicalize()/../..` → `CARGO_MANIFEST_DIR/../../obsidian-workspace` (development
  fallback) and `PayloadCorrupt` if any piece is missing. `--payload-url`/`--payload-sha256` and
  `installers/install.sh` remain only as compatibility with old releases.

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **Config at `.tepochcalli/tepochcalli.toml`** (runtime root,
  [ADR-021](docs/adr/adr-021-config-tepochcalli-toml.md)): per-file gitignore, plaintext `api_key`
  with `600` permissions and a global `deny` rule for agents, with an exception for `.example`.
- **`rag_status`** gains the additive `trust_remote_code` field (bool); shape and `E_*` taxonomy do not
  change.
- **Honest progress**: `%` appears only with the real total of `snapshot_download(dry_run=True)`;
  with no total, status text is shown, never an invented percentage.
- **One path per concept** (closing refactor): a payload walker (`walk_tree` +
  `EntryPolicy`, closes TD-67), a cancellation seam (`run_phases_stages` 371→263 lines), a
  free-id policy, a `gate_and_report` and a token meter.
- The wizard stops honoring `TEPOCHCALLI_RELEASE_BASE_URL` and the GitHub Releases sidecar/tag resolution cluster is retired (19 symbols with no production caller); `release.yml` keeps
  publishing the tar + sha256 as a compatibility artifact.

### Removed

- The embedded preset catalog (`presets.toml`, `Preset`, `catalog_rows`, `parse_presets` and
  `EmbedderChoice::{PresetDefault, PresetLarge}`): with no catalog there is no fallback SHA and a local pick
  without an SHA-40 `revision` no longer writes `provider = "local"` — the error is typed.
- The dead TUI and GitHub Releases channel code.

<!-- markdownlint-disable-next-line MD024 -->
### Fixed

- An unreadable config is no longer deleted upon aborting a swap: `read_optional` returns `None` only on
  `NotFound` and the rest propagates.
- Esc inside F6 compensates if F3–F5 wrote (`should_compensate` decides by write evidence)
  and Ctrl+C reaches `swap`, `remove`, `update` and `reindex` alike.
- The config `.tmp` is born `0600` instead of `0644` with the API key inside, and the template documents
  `install -m 600` instead of a `cp` that left the file readable by everyone.
- `install --non-interactive` with no model no longer writes `model = ""` with exit 0: the swap materializes
  with the gate before writing the config.

<!-- markdownlint-disable-next-line MD024 -->
### Security

- **The download does not inherit `trust_remote_code`**: it only receives it by explicit parameter, so an
  `index_refresh` cannot download and run a repo's `.py` with no per-run consent;
  loading an already materialized snapshot does honor the registered flag (ADR-020 §4.4).
- `publish.yml` pins `astral-sh/setup-uv` with the same revision as `ci.yml` in the job that handles
  `PYPI_API_TOKEN`.

<!-- markdownlint-disable-next-line MD024 -->
### Docs

- [ADR-019](docs/adr/adr-019-asistente-cli-consola.md)/
  [020](docs/adr/adr-020-catalogo-embedders-sin-default.md)/
  [021](docs/adr/adr-021-config-tepochcalli-toml.md) **Accepted 2026-12-01**, with in-place amendments
  of 2026-12-02 and 2026-12-03, and five amended specs. `docs/APPFLOW.md` with the V↔F table and the 18
  screens; BACKLOG split into an index + 6 files (`docs/backlog/`, D-011/D-012/D-013) with the
  owner's snapshot frozen in full. `TECH_DEBT` relabels TD-61, adds TD-74 to TD-80 and
  closes TD-81 with no rename.
- One-version bump `0.1.0-beta.6` → `0.1.0-beta.7` in the 11 canonical files and in the Justfile's `pypi-publish-beta` default. **Not published**: no tag, Release or PyPI.

## [0.1.0-beta.6] - 2026-11-30

<!-- markdownlint-disable-next-line MD024 -->
### Fixed

- **A1 — visible vault path and single banner.** `MenuView`/`HomeView` carry the resolved
  path; the bottom strip shows `📂 <path>` and the `not installed` header. The duplicated
  banner and the “directory ready to install” placeholder are retired (Phase B of 6.11).
- **A2 — navigation with arrows/Tab only.** `k`/`j` leave the legend, the menu,
  `dialog_key` and the port documentation; they remain accepted as text in the inputs.
- **B1 — status-aware preflight before the first write.** `network_preflight` uses `probe_asset`
  (HEAD with an 8 s budget) over F3's sidecar: a 404 produces exit **20** with
  `no existe el asset para esta versión: <url>`, without entering F3 or rollback. It fixes the
  cause of the failure, not its availability: Install will keep failing until the asset exists.
- **B2 — dialog close with no key wait.** `Notice` responds `Cancel ⇒ Aborted`; the
  watcher also resolves the notice with SIGINT; the multi-line body is painted row by row
  with a prior `Clear` and H11 no longer waits for a key on failure/cancellation. Dialog resolution
  measured after failure: **300,7 ms**. “15 s” remains the beta.5 rollback median, not an
  SLA.

### Changed (beta.6)

- One-version bump `0.1.0-beta.5` → `0.1.0-beta.6` in the 11 canonical files and in the Justfile's `pypi-publish-beta` default. Gate: `just rust-ci` green (565 tests). **Not published,
  no tag, no GitHub Release** (the missing Release is not created); `uv publish` and
  `just pypi-publish-beta` are not run. Verified HTTP 404 for beta.5's `.tar.gz` and `.sha256`
  of beta.5: there is no asset for this version, so Install ends with an explicit message
  until the corresponding artifact is published. No new ADR (ADR-016 still covers
  resilience; D1-D8 and topology intact).

## [0.1.0-beta.5] - 2026-11-27

<!-- markdownlint-disable-next-line MD024 -->
### Fixed

- **Wizard: typed and causal gate timeout.** The deadline goes from 300 s to 900 s and exhaustion
  produces `WizardError::Timeout` with exit code **46** and the gate's real stderr, instead of
  flattening to `install phase failed (compensated)`; the panel and the log show the context.
- **Wizard: end-to-end cooperative cancellation.** A single `CancelToken` is shared in
  F3/F4/F5/F7 and in `spawn_refresh`; the watcher keeps drawing “Cancellation registered — applying
  compensation…” and `is_cancelled()` is consulted between phases, so Esc in F5/F7 compensates.
- **Wizard: SIGINT and process-group death.** Ctrl+C arrives as a signal in raw mode and binds
  to the shared token; on Unix, `process_group(0)` + `kill(-pid)` avoids `uv` orphans.
  `signal-hook` and `libc` become authorized direct dependencies, with no new ADR.
- **Wizard: resumable HF cache.** Under `.tepochcalli/models/.cache/` partials are kept
  after cancelling: no orphan `*.incomplete` at the end nor a download started from scratch.
- **Wizard: parallel and visible rollback.** It reuses the `desinstall` primitive, logs
  `install: rollback elapsed_ms=<N>` and shows “installation reverted after cancellation — inspect
  `<vault>`”; compensation detection and semantics do not change.
- **Wizard: real cause of the expired gate.** Stderr is drained after `kill_group`+`wait()`, so
  the panel shows the cause and not the generic `cause: : gate timeout…`.
- **Wizard: remnants and false aborts upon cancelling.** `.cache/` does not count as a remnant in `verify()`
  (resume+cancel ⇒ 41 with no `leftovers`) and a SIGINT during rollback no longer turns a timeout
  46 into abort 41: the reason is captured beforehand.
- **Wizard: HF token out of the panel and the log.** `redact()` covers the `hf_…` pattern with a minimum of 16
  characters so as not to erase `hf_xet`; the gate token stops leaking.
- **Wizard: readable and operable cancellation notice.** `Notice` says “Enter = continue” and carries
  `.wrap(Wrap { trim: true })`, readable at 40 columns; compensation errors with their own key and
  frame comments corrected.

### Changed (beta.5)

- One-version bump `0.1.0-beta.4` → `0.1.0-beta.5` in the 11 canonical files (Cargo.toml and its
  lock, pyproject.toml and its uv.lock, installers, issue template, release workflow,
  CONTRIBUTING, THIRD-PARTY and this CHANGELOG), without touching the code's banner or version message. No tag, GitHub Release or PyPI: **there is no publication yet**.

### Known limitations (beta.5)

- **Rollback: risk ACCEPTED by the owner.** The parallel deletion of 101.505 entries measured
  **12.203 / 15.285 / 15.007 ms → median 15,0 s**, NOT <5 s. There is a visible end message, but
  no per-entry progress and compensation runs outside `work()`. Figure published without
  dressing up in spec, BACKLOG, WORKFLOW and `docs/diagnosis/fix05-regresiones-wizard-beta4.md`.
- Real HuggingFace download **not demonstrated**: the evidence is a demo with `CommandRunner` doubles;
  no byte percentage is asserted and %-progress remains for 6.11.
- No socket probe: a connection that sends no bytes holds up to 60 s. F3's SHA sidecar
  does not honor the cancellation token; on Windows kill reaches only the direct child; the SIGINT
  handler is registered only in `install`.
- Phase B of UI/detection deferred to 6.11: banner, `k`/`j`, `📂` and the Change Embedder panel
  remain as they were. No new ADR: D1-D8, ADR-005/014/016/017 and D25 intact.

## [0.1.0-beta.4] - 2026-11-25

<!-- markdownlint-disable-next-line MD024 -->
### Fixed

- **Wizard: one owner of the screen in F6.** The TUI watcher owns the frame and handles
  selection, input and the panel; `Ui::select` keeps its signature, with no second `try_init()` and with
  shared cancellation that compensates through the existing journal.
- **Wizard: three-zone TUI and ETA on the right.** At the top banner/progress/spinner and ETA in its own
  column (`Layout::horizontal`), center messages/options/confirmations/selection and at the bottom the H5 menu
  and contact; wrap/ellipsis and minimum bound for Cancel at 80×24, 40×12, 30×8 and 20×6.
- **Wizard: semantic banner.** “ready to install” with no prior installation and installed version
  when there is a `.tepochcalli/pyproject.toml`, reusing `READY_NOTICE`.
- **Wizard: Install chooses the embedder before F3.** Selection happens inside `run_stages`,
  before F3; the test-embed gate remains behind the venv (F5) and the title shows the destination
  `<vault>/.tepochcalli/models/`.
- **Tests: TTY path covered.** PTY via `script(1)` with no new dependencies (5/5), with the
  non-TTY path shielded and positional layout assertions.

### Added (Phase 6.9 — comment metric)

- **Justfile: `comment-density` recipe.** It measures the comment density of the versioned codebase
  without compacting: 7,60 % global (10–15 % band, no action).

## [0.1.0-beta.3] - 2026-11-25

<!-- markdownlint-disable-next-line MD024 -->
### Fixed

- **Wizard: `embed-check` causes are no longer flattened.** The gate distinguishes a non-embedding repo
  (`E_MODEL_INVALID`), a network/download failure (`E_MODEL_DOWNLOAD_FAILED`) and load/device
  (`E_MODEL_LOAD_FAILED`, also the fallback for an unknown cause), with the real `detail` (≤300 chars).
  The Rust consumer maps every unknown or missing code to `ModelLoadFailed`, never to
  `ModelInvalid` (reserved for the HuggingFace tag pre-filter). The success response does not change.
- **Wizard: gate failure in F6 visible.** The panel and the log show the real cause and the re-entry
  checklist, keeping ADR-016's exit-0 degradation with `provider = "none"`.
- **Wizard: bounded venv desinstall.** Deletion on Unix is bottom-up and parallel (N=8,
  std-only): it does not follow symlinks, checks cancellation per entry and leaves notes, PDFs and
  `.obsidian/` intact; Windows keeps the standard primitive.
- **UX: real progress bar.** Monotone 0→100 advance by milestone in install (7), swap (6),
  desinstall (`present.len()+1`) and update (1), instead of the indeterminate bar.
- **UX: honest spinner and timer.** ASCII `|/-\` frames on their own row fed by the
  existing watcher, `mm:ss` and `ETA —` when there is no declared estimate (the MB of
  `presets.toml` never become seconds).
- **UX: progress in the four flows.** `ProgressSpec`/`Progress`/`run_stages` are added additively to the
  `Ui` port; `run_cancellable` and its call sites and fakes do not change.

## [0.1.0-beta.2] - 2026-11-24

<!-- markdownlint-disable-next-line MD024 -->
### Fixed

- **Wizard: default destination with no asking.** `resolve_vault_dir` uses the current directory
  (`current_dir()`) when there is no `--vault` or it arrives blank; `--vault <dir>` still wins.
- **Wizard: installation on NTFS-3G.** The verified `uv` is downloaded, SHA-256-checked, made
  executable and run from the OS state dir; `<vault>/.tepochcalli/bin/uv` is a
  Unix symlink (Windows keeps the `.exe` copy). The state root is created or verified private
  (`0700`) and a beta.1 legacy `0755` directory is repaired to `0700` —not rejected—; a symlink or a
  non-chmodable directory fails in a typed way. It fixes `Permission denied (os error 13)`
  of the fuseblk/NTFS-3G mount ([ADR-017](docs/adr/adr-017-instalacion-filesystem-agnostica.md)).
- **Wizard: honest per-phase cancellation.** Upon cancelling F3/F4/F5/F7, that phase's progress screen
  shows «Cancelled — undoing the applied changes…» instead of a generic failure.
- **Wizard: cwd and payload diagnostics.** The failure report shows the current directory and
  the payload used.

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **Payload dependency constraints** ([ADR-018](docs/adr/adr-018-refresco-pines-dependencias-payload.md)):
  `pillow>=13.0.0` (5 CRITICAL CVEs fixed), `litellm>=1.110.4,<1.111` (above
  `GHSA-92x9-889m-jgmw`), `filelock>=4.2.1` (resolves `4.3.1`; 13 advisories fixed),
  `soupsieve>=4.0.0` and `opentelemetry-api>=1.45.2` (one advisory each). Verified against OSV
  on 2026-11-24.

<!-- markdownlint-disable-next-line MD024 -->
### Docs

- **README in English** with agent cards and benchmark provenance.

## [0.1.0-beta.1] - 2026-11-23

<!-- markdownlint-disable-next-line MD024 -->
### Added

- **Phase 6.6 — wizard offline resilience (ADR-016, 2026-11-20):** network preflight before the
  first write (no network ⇒ typed cancellation with rollback, never a partial installation),
  model-download cancellation from the TUI and with Ctrl+C with purge of partial artifacts,
  rollback of the failed or cancelled installation (backup + journal) and a cancellable download screen. No new dependencies.

### Added (Phase 6.5 — materialized target flow, 2026-11-19)

- **Owner FTR signed:** [ADR-014](docs/adr/adr-014-distribucion-uvx-pypi.md) and
  [ADR-015](docs/adr/adr-015-dispositivo-inferencia-wizard.md) move from *Proposed* to
  **Accepted**; the “2026-11-18 — target flow” amendments of `spec-installer-wizard` and
  `spec-embeddings` do too. Version aligned to **`0.1.0`** (`Cargo.toml` + `Cargo.lock` behind
  the canonical `.tepochcalli/pyproject.toml`, TD-45) and Phase 6.5 unblocked and closed.
- **`uvx` channel prepared and verified — unpublished:** wheel
  `tepochcalli-0.1.0-py3-none-manylinux_2_39_x86_64.whl` (**2 401 134 B**) run with
  `uvx --from <local wheel> tepochcalli --version` ⇒ `tepochcalli 0.1.0` (Linux, glibc 2.39).
  **Nothing was published:** 0 workflow runs, 0 releases and `https://pypi.org/pypi/tepochcalli/json` ⇒
  HTTP 404; in `.github/workflows/` there are only 2 lines about publishing to a package **registry**,
  both non-publication comments (`wheels.yml:1` and `:4`); `release.yml`'s `publish:` uploads assets to a GitHub Release (inherited backend, TD-51), not to PyPI.
- **Full-screen TUI with H5 menu** (`ratatui` 0.30 + `crossterm` 0.29, replaces `dialoguer`):
  header with wizard version, installed version and embedder state; 5 buttons
  (Install/Update/Change Embedder/Desinstall/Exit) with blocking = disabled button + visible
  reason. Verified on a **real TTY** (`script -qec`, 80×24):
  `Tepochcalli 0.1.0 · instalada: — · embedder: sin configurar`.
- **Elective `device` (H9)** in the wizard and re-entry (`cpu`/`cuda`/`cuda:N`), written to
  `[embedding].device` and **preserved** by `config embedder`; runtime auto-selection remains
  rejected. Anti-exfiltration guard of `model` with a test (`tests/unit/test_config.py:412`).
- **`update` (H7) and `desinstall` (H8)** with backup and warning. Measured: update **0,293 s**
  (2 files + 2 `.bak`; 2,0 GB `venv/` and `00-resources/` intact) and **0,081 s** on the
  second pass with 0 modified entries; desinstall **1,44 s**, `AGENTS.md` and
  `00-resources/` intact, `.tepochcalli-backup-<ts>/` backup with `drwx------` permissions and
  second uninstall a no-op.
- **Phase gates:** `just quality` **707 Python tests** · Rust suite **386 tests** ·
  `just ci` **exit 0 in 45m49s** · `just md-lint` **0 issues**.
- **Declared caveats (not measured):** Change Embedder e2e (integration with fakes only;
  requires downloading ~470 MB and reindexing), Windows/TTY ⇒ TD-52, `uvx` from PyPI or a clean VM
  (impossible without publishing) and install with the checkout payload (TD-53: `--payload` drags
  the gitignored 2,1 GB `venv/`, 19m10s).

### Added (wizard target flow — documentation, 2026-11-18) (superseded 2026-11-19)

- **ADR-014 (Proposed)** — [`uvx` + PyPI distribution channel](docs/adr/adr-014-distribucion-uvx-pypi.md):
  wheel via maturin (`bindings = "bin"`), installation `uvx tepochcalli` and refresh
  `uvx --refresh tepochcalli`. It replaces the **channel** of ADR-013 and **declares** the retirement of the
  ADR-003 backend (`dist.toml` + `release.yml`) as an owner decision — materializing the
  retirement remains a future task. ADR-004 intact. Canonical version =
  `.tepochcalli/pyproject.toml` (0.1.0) versus `Cargo.toml` (0.1.0-beta.1) → one-version alignment
  pending; maturin/PyPI deps pending owner approval.
- **ADR-015 (Proposed)** — [explicit device choice in the wizard and re-entry](docs/adr/adr-015-dispositivo-inferencia-wizard.md):
  `device` field in `Preset`, the wizard writes `[embedding].device` (target
  `cpu`/`cuda`/`cuda:N` — BACKLOG.md §2 / US-H9 —; unsupported values fail when loading the model, not when
  configuring; `mps` remains as a future ADR-015 §8 trigger) and the `config embedder` re-entry
  **preserves** the value (future drift to fix in `presets.rs`,
  `embedder_config.rs:42`, `swap.rs:422`). It **refines** ADR-007/008 without replacing them; runtime
  auto-selection remains rejected; GPU with no probe = disabled button with a reason.
- **Spec amendments**: `specs/spec-installer-wizard.md` and `specs/spec-embeddings.md`
  receive the “Amendment 2026-11-18 — target flow (Proposed)” section.
- **`docs/CODE_STYLE.md`**: owner exception (2026-11-18) to the byte-by-byte rule — Update
  (H7) and Desinstall (H8) overwrite/remove the vault's `opencode.json` and `AGENTS.md` with
  **mandatory backup + visible warning**; first Install and `config` re-entries remain
  with conservative merge.
- **`docs/WORKFLOW.md`**: new **Phase 6.5 — Wizard target flow (H5-H11)**, not executable
  (preconditions: ADR-014/015 Accepted + approved deps + aligned one-version +
  Accepted amendments); **D68** wave recorded in §8.

  *Documentation only — zero implementation, zero Accepted ADRs.* Context: 0 published tags and
  M6 open (`cargo binstall` never ran in production) ⇒ there are no users to migrate.

### Changed (`cargo binstall` installation channel, 2026-11-13)

- **The wizard's recommended installation channel becomes `cargo binstall tepochcalli`**
  (owner decision, 2026-11-13; [ADR-013](docs/adr/deprecated/adr-013-distribucion-cargo-binstall.md)),
  with `shell`/`powershell` kept as a **no-toolchain fallback**: the target user must not
  run a `.sh` as a first step, and the owner accepts `cargo` as a host dependency.
  It replaces the **channel** of ADR-003 (which is not re-edited); cargo-dist remains the release
  backend. Installation is **two steps** (`cargo binstall` installs the binary and ends;
  `tepochcalli install --vault <path>` configures the vault) because **binstall does not forward flags**
  to the binary — unlike `bunx`. Host requirement: `cargo` + `cargo-binstall`; assets
  only for the 5 targets of `dist.toml`; the `tepochcalli-v<ver>` namespace requires
  `[package.metadata.binstall]` with `pkg-url`; release order tag → assets → `cargo publish`;
  `tepochcalli uninstall` does not delete the binary; crates.io versions are not deleted (only
  `cargo yank`). npm/homebrew/msi stay out of v1 (enabling them requires a token, not a new ADR).
  Propagated to `SPEC.md`, `specs/spec-installer-wizard.md` (§Channel amendment), `docs/APPFLOW.md`
  §5, `docs/PRD.md` F6 and `docs/ARCHITECTURE.md`. Evidence `declarado`: `cargo binstall` never
  ran against a release (M6 open). No code change.

### Changed (Windows support in v1, 2026-11-13)

- **Windows is supported with verification pending** (decision signed by the owner on
  2026-11-13, `declarado` label). In the repo there is the `x86_64-pc-windows-msvc` target
  (`dist.toml` and `release.yml`), `install.ps1`, the `Scripts/` layout with
  `venv/Scripts/python.exe` (D20) and the wizard's `cfg!(windows)` branches; **none of that path ever
  ran on Windows**: neither the installer, nor the path-5 smoke, nor the CI matrix (ubuntu+macos;
  `release.yml` has never run — M6). Consequence for the user: they can install on Windows
  through that path, but nobody has verified that it works; if it fails, there is no committed support.
  The “verification pending” caveat falls with a path-5 smoke (`--non-interactive --skip-model`)
  on a `windows-latest` runner over a real release, the verified `Scripts/` layout, the
  archived evidence and a Windows row in the CI matrix. Propagated to `docs/TRD.md` §2,
  `specs/spec-installer-wizard.md` (§Amendment D-b and Testing Strategy), `docs/APPFLOW.md` §5 and
  `docs/TECH_DEBT.md` §D-b (closed and signed debt). No code change.

### Fixed (2026-11-13)

- **The user's input folder becomes `00-resources/` (lowercase) in all three layers** — the
  wizard created `00-Resources/` (and announced “Write your notes in `00-Resources/`”) while the
  payload declared `INDEXER_DIR="00-resources"` and the flow used
  `citation.RESOURCES_DIR = "00-Resources"`: on a case-sensitive FS the vault ended up with
  **two** folders and the material the user wrote into the announced folder **was not indexed**
  (sibling of TD-8, `01-Tasks/` → `01-tasks/`). The literal is aligned in `citation.py`,
  `installer.rs` and the payload, the real directories (fixtures) are renamed and the cross-layer gate
  `tests/unit/test_resources_dir_canonical.py` is added, which falls if a single layer separates.
  Amendment: `specs/spec-vault-structure.md` §Amendment 2026-11-13. No contract change.

### Added (OpenCode V2 schema guardrails, 2026-11-09)

- **Shape tests, not content** — `tests/unit/test_frontmatter_schema.py` (170 agents vs
  `Config.AgentEncoded`, 9 commands vs `CommandEncoded` with no `template`, 40 skills with non-empty `name` +
  `description`) and `tests/unit/test_opencode_config_schema.py` (`opencode.json` vs the
  official schema vendored at `tests/fixtures/opencode-config.schema.json`). 11 negative controls
  prove the gatekeeper rejects mutated instances; sources: official OpenCode V2 agents,
  commands and skills docs + `https://opencode.ai/config.json` (downloaded 2026-11-09).

### Removed (2026-11-09, owner decision)

- **Content tests over `obsidian-workspace/.opencode/`** —
  `tests/unit/test_payload_contract.py` (hash of the 40 skills, line budgets, language,
  citations) and `tests/unit/test_opencode_skill_catalogue.py` (`tepochcalli-mcp` skill body vs
  the server). The test scope over the payload remains **frontmatters + `opencode.json` schema**;
  the 42/42 gate of `test_payload_permissions.py` (permissions = agent frontmatter) is preserved.

### Fixed (2026-11-10)

- **Real F8 loopback in the gate (`int_phase_f8_mcp_merge`)** — the probe hung >120 s in
  FUSE I/O (the 2.1 GB venv lives on `fuseblk`/NTFS-3g; the child stayed blocked in
  `fuse_chan_send`/`folio_wait_bit_common` with 7 s of CPU in 40 s of life) and `PROBE_TIMEOUT` killed it: 2 runs of `just ci` in red. Fix in the test (not in the product): import warm-up with the
  same child/cwd/env before timing. Documented RED; `just ci` green.

### Added (Phase 5 — materialized payload, 2026-11-09)

- **Materialized payload** — 15 text artifacts in `obsidian-workspace/`: **5 agents**
  (`kukulkan`, `nezahualcoyotl`, `pochteca`, `chilam`, `tlacuilo`; bodies of 55/53/57/57/55 lines,
  ≤60), **9 commands** (24-30 lines, ≤35, byte-identical to `spec-payload-commands.md`) and the
  **vault `AGENTS.md`** (7 sections, 74 lines) with the MCP-first rule, the citation rule and the
  no-contamination-of-trays rule.
- **Per-agent permissions in block form** (16/18/17/18/27 rules) with 30 secret denies
  (5 agents × 6 paths), 5 `subagent * deny` and 0 dead rules; 0 legacy fields, 0 repeated `model`.
- **40 frozen skills** (D-P5-1): 40 dirs / 687 files, tree hash
  `169fe2c9…17fc398` **identical to the T0 baseline** — 0 additions, 0 removals, 0 edits; static contract
  name by name with hash.
- **Canonical scaffold:** the 6 trays (`01-tasks/` with `research/`, `02-drafts/`, `03-citations/`,
  `04-review/`, `05-outputs/`, `00-Resources/`) with `.gitkeep`, and the **vault `.gitignore`** with the
  5 paths of `spec-vault-structure`.
- **Payload static gate (`tests/unit/test_payload_permissions.py` +
  `test_payload_contract.py`):** 42/42 last-match-wins interpreter probes, 0 nonexistent skill names
  and asserted line budgets.

### Changed (Phase 5 — materialized payload)

- **Payload `opencode.json` with no global 313-rule `permissions` array** (D-P5-4): each
  agent's effective policy is its block. `instructions` moves to 4 **vault-relative** resolvable
  paths; `default_agent: kukulkan`; `mcp.servers` and `references` intact.
- **`01-Tasks/` renamed to `01-tasks/`** (TD-8: rename, never create) and its 3 zero-byte files
  deleted.
- **The conservative-merge fixture is replaced by a synthetic merge** (D-P5-9): the test no longer
  compares the payload with itself; it fabricates user servers and proves the merge preserves them.
- **The dated D-P5-2 amendment** replaces the 8 nonexistent skills that cited `/transform` and
  Tlacuilo with the real ones of the 40 inventory; `.opencode/skills/` remains intact.

### Fixed (Phase 5 — materialized payload)

- **The second installation failed in F5**: `uv venv` over an already existing venv returned an error and the
  compensation deleted the venv (leaving the vault with no runtime). Now F5 uses `uv venv --clear` over
  the derived venv; RED→GREEN test in `int_install_f4_f5.rs`, and the two-installation e2e leaves the
  tree digest identical (`ffa4db0e…eac0151`, 875 files) with 0 duplicates and 0 `.bak`.

### Not verified (Phase 5 — materialized payload)

- **D9 run (methodology e2e of the 9 commands)**: **deferred to the project-close QA**
  (D-P5-10). The runbook `tests/phase5-methodology-runbook.md` is delivered; the debt remains as TD-31
  and the Phase 5→6 gate is signed with that caveat, **not** as green.
- GitHub Actions **has never run** (M6); Windows/PowerShell, release/cargo-dist and the `slow` suite
  were not run either.

### Added (Phase 4 — payload blueprint, 2026-11-04)

- **Five payload specs** (<500 lines each): `spec-payload-vault` (parent spec: OpenCode V2 format rules,
  blueprint of the vault `AGENTS.md`, executable testing and D-P4-* decisions),
  `spec-payload-skills`, `spec-payload-permissions`, `spec-payload-agents` and
  `spec-payload-commands`. All five remain **Proposed**: the BLUEPRINT APPROVED gate belongs to the
  user and has not happened yet (Phase 5 does not start).
- **Verified real inventory** against `obsidian-workspace/.opencode/`: **209 skills · 170 agents
  · 9 commands**; a **17-row** matrix covering 100 % of the count, with no invented skills or
  subagents. Resulting strict base: **60 skills** — the <60 goal fails by 1; no cut is made: the owner will review each skill manually.
- **5 `permissions` blocks re-verified against the OpenCode V2 v2.1.2 documentation** and rewritten
  in **block form** (not a loose array), with the **D-P4-2** merge note: global rules
  are concatenated **before** the agent's and are not replaced, so the global array of **313
  rules** is removed in Phase 5 instead of coexisting with the blocks.
- **5 agent system prompts (56/54/58/58/56 lines) and 9 command bodies (24-30 lines) frozen
  in English** (D-P4-6), with the reference contract in Spanish preserved in the spec; the blueprint of the
  **vault `AGENTS.md`** (67 lines, English) fixes the MCP-first rule, the citation rule
  and the no-contamination-of-trays rule.
- **Recorded decisions:** D-P4-6 (payload artifacts in English; repo prose in Spanish);
  **D-P4-7 revoked** (installer samples stay as they are, in Spanish); **D-P4-11**
  (permissions are extracted to a 5th spec to respect <500 lines); **D-P4-10 retired** (no skills cut: the owner will manually review each one).
- **Honest findings** (recorded, not executed): `doom_loop` and `lsp` are **not** core V2 actions
  — `doom_loop` remains reserved unused and `lsp` is kept as a house action extendable by
  plugin; the families anticipated by row 15 of the matrix **did not exist** in the inventory and the sweep
  replaced them with a real count (**109 measured out-of-domain**); `gen_ejemplo_pdf.py`
  **does not exist** in the repo although an installer comment cites it; and the payload samples
  are **installation artifacts** (created by the wizard), not versioned files in the blueprint;
  by owner decision (2026-11-04) they keep their name and content in Spanish.

### Added (environment-based config, 2026-11-03)

- **`INDEXER_DIR`** (`opencode.json` → `mcp.servers.tepochcalli-rag.environment`): set of
  roots that `index_refresh()` indexes (the tool accepts no arguments). Multi-value separated
  by **commas** (`"00-Resources,03-Citations"`), `strip` and empties discarded; paths relative to the
  vault (an absolute one only if it falls inside), dedup of overlapping ones and file-root. Fallback
  `00-Resources` if absent or empty. It replaces the default, it does not add to it (ADR-010 §4.1,
  amended).
- **`TEPOCHCALLI_TOP_K`**: `top_k` default in `search` (5), overridable per call; useful range
  1–8 and a non-integer or out-of-`[1,20]` value falls to 5. It is read at MCP startup.
- **Configuration diagnostics in `rag_status`**: the `config` block gains `problems` (nonexistent `INDEXER_DIR` root
  or outside the vault, bad `TEPOCHCALLI_ROOT`, invalid `TEPOCHCALLI_TOP_K`)
  and `unknown_env` (names that look like ours and are not: `INDEXER_DRI`,
  `TEPOCHALLI_ROOT`…). `config.valid` becomes `false` when there are problems, so a configuration error
  is seen on the **first** call, with no indexing. It adds no `E_*` codes nor degrades `health`.

### Changed (environment-based config)

- **`index_refresh` no longer accepts `directories`**: the root set is exclusively
  `INDEXER_DIR` and the MCP can neither add nor remove roots. One pass declares the complete state
  of the index, so a subset would purge the rows of the other roots; the memoized delta
  makes re-scanning the full set cost only what changed. An agent passing the
  argument changes nothing: the SDK validates by signature and discards unknown keys, so the
  tool indexes the configured set (no error — pinned by test; ADR-010 §4.1, rev. 2 — ADR
  edited in place by owner order).
- The **`[search]` section of `tepochcalli.toml` is retired**: `top_k` is declared in
  `environment`. An old toml carrying it only gets the unknown-section warning — the
  loader does not throw and the value is ignored. The server re-reads the toml on every call (no cache), so
  a model swap does not require restarting the MCP.

### Fixed (environment-based config)

- **`TEPOCHCALLI_TOP_K` outside `[1,20]` no longer breaks `search`**: before, a value like `21` made the
  schema's `default` equal to 21, `effective_top_k` threw `ValueError` and **every** `search` without
  an argument returned `VALIDATION_ERROR`, while `problems` did not flag it (it only checked >0).
  Now it falls to 5 like the rest of invalid envs and appears in `config.problems` (spec §table).
- **`add_source` rejects** with `VALIDATION_ERROR` if `00-Resources` is not declared** in
  `INDEXER_DIR` (`details: {requested, allowed, hint}`), **before writing**: before it added it to
  the union of that call's refresh, and with the set fixed in the variable that could only be
  done by modifying roots. Writing a file the index will not see was a false promise.
- **Wizard F8 deleted the user's `environment` upon reinstalling**: now it keeps the keys it
  does not manage and imposes only `TEPOCHCALLI_ROOT`, so edits to `INDEXER_DIR` and
  `TEPOCHCALLI_TOP_K` survive a reinstall.

### Changed (states, 2026-11-03)

- **ADR-009/010/011 become *Accepted*** (FTR 2026-11-03): the four amended specs
  (`spec-mcp-server`, `spec-markitdown`, `spec-rag-engine`, `spec-vault-structure`) become
  definitive — the last one promoted to *Approved* — and Phase 4 (blueprint) is unblocked.

### Added (Phase 3.5, 2026-11-03)

- **Three converter tools in `tepochcalli-rag`** — `convert_document`, `convert_base64` and
  `list_formats` —: markitdown **in-process**, atomic write inside the vault and **summary-only** response
  (5 keys: `written_to`, `source_uri`, `bytes`, `chars`, `preview` ≤500
  chars). The converted body never travels to the LLM (ADR-009). The server goes from **4 to 7 tools**.
- **Multi-root index**: `index_refresh()` indexes the root set declared by `INDEXER_DIR`,
  recursive to any depth; a root can be a single file; overlapping ones are
  deduplicated; `source_path` is **vault-relative** and `rag_status` publishes
  `last_refresh_roots`/`available_roots` (ADR-010).
- **Native document RAG**: `.pdf/.docx/.pptx/.xlsx/.xls` are indexed in their original form
  (markitdown), with their own `doc_kind` and `offsets_ref="extract"` — with no prior conversion to `.md`
  (D49/D51). The PDF loses `heading` and it is declared (D54).
- **Skill `tepochcalli-mcp`** in the payload (`.opencode/skills/tepochcalli-mcp/SKILL.md`):
  single decision catalog of the 7 tools, defaults, errors and `anydoc` fallback.
- e2e contract tests of the 7 tools, B′ boundary negatives and a 1 000-page bulk e2e
  (`slow` test).

### Changed (Phase 3.5)

- **Dependency diet (ADR-011):** `markitdown[docx,pptx,xlsx,xls,pdf]==0.1.9` in-process and
  `cocoindex[lancedb,sentence-transformers,litellm]`; `litellm` stops being a direct dependency
  (pin via `[tool.uv] constraint-dependencies`). Measured venv: **1,921 GiB** and **135 packages**
  (before 184); lock **193 → 140** entries.
- **Document extraction with markitdown** in the engine (before Docling): text Δ p95
  **4 299 ms** (n=20, nearest-rank; Phase 1: 5 385/5 466/5 952 ms), RSS `VmHWM` **1 486 MiB**
  (text) / **1 601 MiB** (documents) versus 2 048–2 189 MiB with Docling.
- A single embedder implementation (write and read over the same snapshot path) and
  `@coco.fn` on the helpers so editing the parser invalidates the memo (D58/D59).
- **B′** boundary documented in `docs/SECURITY.md`: input **and** output inside the vault,
  root validation (existence and type) and symlinks bounded to the vault.

### Removed (Phase 3.5)

- Payload `mcp.servers.markitdown`: the standalone server no longer exists; conversion is an
  in-process library of `tepochcalli-rag`.
- `docling`, `torchvision` and `markitdown-mcp` from the venv (ADR-011).

### Fixed (Phase 3.5)

- Retries with backoff in the remote embedder: they arrive with `LiteLLMEmbedder` (**TD-16
  closed**), keeping `E_API_AUTH` and the key scrub.
- Write and read resolve **the same pinned path** of the snapshot (misaligned vector-space bug:
  the index was built with “main” and the query with an SHA). `require_local_model`
  still only checks that the directory is not empty — TD-29 debt.
- `spec-rag-engine` §Target corrected: `offsets_ref` is **not** a persisted column; it is derived from
  `doc_kind` upon reading.

**Not verified in this phase:** GitHub Actions has never run (M6); the 3 `slow` tests
(including the bulk) go separately; the cost of a 30-page PDF with markitdown was **not measured**;
Windows remains untested. Detail in `docs/WORKFLOW.md` §Phase 3.5.

### Added (Phase 3, 2026-10-28)

- **Installation wizard `tepochcalli`**: Rust crate
  (`crates/tepochcalli/`) with the 8 atomic phases F1-F8 — prereqs, vault directory,
  payload extraction with merge without overwriting (+ `.install-intent`,
  `00-Resources/` with 2 placeholders), SHA-256-verified `uv` bootstrap,
  `uv venv` + `uv sync --frozen`, “Embedding provider” menu (5 exits, default
  `paraphrase-multilingual-MiniLM-L12-v2` preselected, badges with the
  `medido`/`estimado`/`declarado` label, test-embed gate with peak RSS measured by
  `python -m tepochcalli_flow`), initial indexing and conservative `mcp.servers` merge
  (with `.bak`, portable per-OS command, no `markitdown` registered).
- Post-installation: `--resume` (artifacts + `.install-state` marker), `--offline`
  (`E_OFFLINE_NO_CACHE`, exit 21), install×2 idempotency, failure UX with panel +
  log outside the vault, atomic swap `tepochcalli config embedder` (`--confirm`
  mandatory, old index servable, auto-GC with `--keep-previous`), `tepochcalli
  reindex --confirm` (closes TD-3) and `tepochcalli uninstall` (only `.tepochcalli/`).
- Distribution: `dist.toml` (5 targets, shell+powershell installers), release workflows
  and CI matrix (ubuntu+macos; Windows out of the matrix — M6/D-b debt),
  reference installers in `crates/tepochcalli/installers/`, one-version rule
  (the binary always installs its own version's payload, verified by SHA-256).
  **Not verified**: no workflow has run, there is no published release, Windows
  untested (see FTR Phase 3→4 in `docs/WORKFLOW.md` §4).

### Changed (Phase 3)

- New recipes in the `Justfile`: `rust-fmt`, `rust-lint`, `rust-test`, `rust-ci`,
  `wizard-smoke` — no raw `cargo` (CODE_STYLE).

### Fixed (Phase 3)

- **R6 closed** (T9): the payload's `pyproject.toml` declares `tepochcalli_mcp.tools` —
  a built wheel would no longer lose the subpackage; verified with
  `import tepochcalli_mcp.tools.search` in the vault venv.

### Added (Phase 2, 2026-10-27)

- **MCP server `tepochcalli-rag`**: package `tepochcalli_mcp`
  (local stdio) with the 4 frozen-contract tools — `search`, `index_refresh`,
  `add_source`, `rag_status` — registered in the payload's `opencode.json` and invoked with
  `python -m tepochcalli_mcp` (D17).
- `E_*` error dialect (5 codes with fixed precedence) and embedding provider
  `none | litellm` in addition to `local` (D15), with a single embedder factory.
- `add_source`: conversion with markitdown **in-process**, atomic write inside
  `00-Resources/` and reindex in a single call; **rejection of `file:` outside the vault** (D16) —
  see docs/SECURITY.md.
- Contract tests D7.3 (`tests/e2e/test_mcp_contract.py`), a “question → tool-call →
  cited JSON” e2e with a recorded golden fixture (`tests/fixtures/golden_vault/`) and bench
  `tests/benchmarks/bench_search.py` (p95 = 52 ms measured, n=20 nearest-rank, bound <500 ms).
- `markitdown-mcp` as a second local payload server: `markitdown[all]`, **+142 MB and
  49 packages** measured (D18, cost recorded in TD-12).

### Changed (Phase 2)

- Strict-mypy typed surface: `flow/` → **`flow/` + `mcp/`**
  (`files = ["flow", "mcp"]`).
- Closed-phase docs with **measured** metrics: `docs/WORKFLOW.md` (Phase 2 + §8 D15-D18),
  `docs/ARCHITECTURE.md` (MCP layer inventory and diagram), `docs/TECH_DEBT.md`
  (TD-1 paid, TD-3 paid, TD-12 new and Phase 2 debt), `docs/CODE_STYLE.md`,
  `docs/SECURITY.md` (`file:` limit + API key).

### Fixed (Phase 2)

- **PDFs that never indexed in production** (Phase 1 bug, F-T7-2): `app.index_file`
  read the PDF as UTF-8 and absorbed the `UnicodeDecodeError` into `skipped` with `rc=0` —
  now it delegates reading to `extract_text` (Docling), with the TOCTOU guard preserved and
  byte-identical F1 offsets for md/txt.

### Changed (beta version and README, 2026-11-23)

- **Tree version to `0.1.0-beta.1`** in `crates/tepochcalli/Cargo.toml` + `Cargo.lock`,
  the payload's `.tepochcalli/pyproject.toml` and the MCP's `__version__`; `uv.lock` normalized by uv
  to `0.1.0b1`. `just rust-wheel-verify` green ⇒ `uvx OK: tepochcalli 0.1.0-beta.1`.
- **`README.md`:** new “Installation (beta 0.1.0-beta.1)” section with the real channel (from the
  source code) and the `uvx` channel's status.

### Fixed (second review of Phase 6.5/6.6, 2026-11-23)

- **Complete and measured rollback** over everything the installer writes (`.opencode/`,
  `10-templates/`, `AGENTS.md`, `.gitignore`, `opencode.json`), with a journal before the `fs::copy` and
  `compensate_phase3` pruning empty directories.
- **State guards:** `run_menu` with `try_init` (no panic outside a TTY), the
  `application→adapters` boundary closed by moving `rollback_overwrite` to the port, `config embedder` with no
  `--confirm` ⇒ exit 2 and `update` requires an installed workspace.
- **File security:** symlinks rejected in `.bak`, vault root and tar members;
  `ENOSPC` mapped to `DiskFull` (exit 30).

<!-- markdownlint-disable-next-line MD024 -->
### Security

- **`zip` 2.6.1 → 9.8.2** for `CVE-2026-115905` (critical CVSS4, fixed in 9.0.5) and 8 more advisories
  (verified against OSV on 2026-11-23). The only use is `extract_zip`, with
  `validate_member` and two-phase extraction.

### Known limitations

- **No wheel on PyPI nor binaries in the release:** `uvx tepochcalli` (ADR-014's target channel)
  still does not work; installation is **from the source code** and the repo's `install.sh`
  only serves when binary assets exist.
- **6 `@latest` npm payload plugins:** supply-chain risk accepted by the owner.
- **Windows and real TTY:** declared, not measured.
- **C3 and C6:** manual benchmarks, outside the gate.

---

### Contributing to the CHANGELOG

When contributing to this project:

1. **Add entries** to the `[Unreleased]` section
2. **Follow semantic versioning** for breaking changes
3. **Use appropriate categories** (Added, Changed, Deprecated, Removed, Fixed, Security)
4. **Include dates** in `YYYY-MM-DD` format
5. **Provide clear descriptions** explaining the impact of changes
6. **Group by phase** (Define, Plan, Build, Verify, Review, Ship)
7. **Reference related issues** or pull requests when applicable

### Why This CHANGELOG Matters

This CHANGELOG serves as living documentation that:

- **Tracks the evolution** of the AI-assisted development template
- **Communicates changes** to users and contributors
- **Provides update guidance** for future releases
- **Documents architectural decisions** and their rationale
- **Enables automated release processes** with structured change tracking
