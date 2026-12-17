## beta.20 — Pins-first, bounded API batch, honest 429, Update with no deferred flip

**Plan:** `tasks/plan.md` §Phase 6.14 (beta.20). Source: `docs/diagnosis/beta19-field-report.md`.
**Closed order:** S-pins → S-batch → S-gate429 → S-update → S-close. No tag, no Release, no
PyPI, no `push`.

* [x] T00 Scratch worktrees `/tmp/opencode/beta20-<SPn>`, `just` recipes from scratch, removal on
      close
* [x] T01 (SP2) Real pin cancellation measured (18276 ms fake): verdict recorded
* [x] T02 (SP3) `num_retries=0` on litellm 1.110.4 and 1.113.5: 3a/3b shape chosen
* [x] T03 (SP4) cocoindex 1.4.0 private imports confirmed or new paths listed
* [x] T04 (SP5) torch indexes: version per extra and CC ranges fixed
* [x] T05 (SP1) ⛔ Owner only with his key: gateway batch probe 64/128, keyless result, does not
      block (executed by an agent with owner authorisation: first inconclusive OpenRouter 429,
      then Go 64/128 accepted via curl UA-httpx)

**CP-B20-1** · [x] SP2–SP5 report with no secrets · [x] SP1 noted or pending the owner ·
[x] empty `git status --porcelain` · [x] worktrees removed · no commit

* [x] T06 (FZ-1) Contract + amendment to `spec-mcp-server`; `wc -l` <500
* [x] T07 (FZ-2) `spec-rag-engine` batch32/batch count; `wc -l` <500
* [x] T08 (FZ-3) `spec-embeddings` hub2.x/litellm/torch; `wc -l` <500
* [x] T09 (FZ-4) `spec-installer-wizard` marker/V-19/config-TOML-only/uv; `wc -l` <500
* [x] T10 (FZ-5) ADR-029 *Proposed* + row in ARCHITECTURE

**CP-B20-2 ⛔** · [x] green `just md-lint` · [x] `wc -l` <500 ×4 specs · [x] ask the owner:
does he accept ADR-029 (FTR→Accepted)? with no acceptance no T11 · [x] documentary-batch commit

* [x] T11 maturin 1.16 ×3 + `Justfile:458-462` shortcut
* [x] T12 hub 2.7.0 venv+`HF_PIN`
* [x] T13 ruff 0.17.7 double pin
* [x] T14 divergent torch + rocm 7.14.1, inspected `uv.lock` diff
* [x] T15 litellm 1.113.5 + floors
* [x] T16 mypy 2.4.1 strict green or documented revert + dev latest
* [x] T17 cocoindex 1.4.0 + markitdown 0.1.10, SP2 re-measured
* [x] T18 Rust crate by crate `rust-update`
* [x] T19 uv 0.13.16 separate commit, quirk re-verified

**CP-B20-3** · [x] `just quality` · [x] `just test-converter` · [x] `just test-engine` ·
[x] `just rust-ci` · [x] `just rust-wheel-verify` · [x] `just payload-lock-check` ·
[x] `just bench-smoke` · [x] `just third-party` with no diff

* [x] T20 S-batch ordered gather batch32, green golden, `app_chunks` ≤500 — 920a410; 150 chunks golden ⇒ 6 requests [1,63]×2+[1,21], concurrency 1; quality 920, engine 85, bench Δ1705 ms
* [x] T21 single-shot gate 429⇒`rate_limited` 1 attempt + SP2 bound, 18276/429 fakes — d037463; new `latency_gate.py` (`app.py` 812→712)
* [x] T22 `search` 3a/3b ⇒ `rate_limited` with no 120 s — 9cd702e; 3b shape (`_DirectLiteLLMOp`)

**CP-B20-4** · [x] `just quality` 941 (930→941) · [x] `just test-engine` 85 · [x] `just test-converter` 12 ·
[x] `just test-mcp-tools` 82 · [x] `just test-mcp-wire` 33 · [x] green golden · [x] separate commits
(d037463, 9cd702e; T20 920a410)

* [x] T23 `installed_extra.rs` marker/derived/re-probe, `installer_venv` does not grow — 429143f; 1226 lines
* [x] T24 V-19 visible flip + `config` TOML only (grep `run_deps_sync`) — 7146d5b; `update` 449 lines

**CP-B20-5** · [x] `just rust-ci` · [x] `just rust-smoke` · [x] divergent vault with no change ⇒ 0 torch
flip

* [x] T25 mirror bump 16 files — 4bb5aee
* [x] T26 CHANGELOG §beta.20; README only with CP-B20-6 OK — 1ee8113
* [x] T27 (owner-approved scope: final GO review + md-lint 0/92 + mermaid-check OK + test-acceptance 10 + bench-smoke Δ2591 ms PASS + rust-wheel-verify OK wheel 0.1.0b20 14924359 B/payload 956; full just ci and coverage omitted by express owner decision when publishing PyPI-only)

**CP-B20-6 ⛔** · [x] 2nd-pass GO review (code/security/test/deps/a11y) · [x] authorised README · [x] PyPI-only publication `0.1.0b20` (14.924.359 B, 2026-12-16T22:38:31Z, uvx probe OK) with no tag/Release/push · [x] owner decision: publish with no just ci/coverage (declared omissions)
· evidence: `4bb5aee` bump, `1ee8113` T26 docs, `1d9b769` Rust (F-1 flip→U5/a11y V-19/symlink/marker/tests), `4db3332` Python (gate headroom/pre-import, tests G1/G2/G5/G6/G14/G16/G12, local spec), `5e10eff` corrector docs, `ae85c0f` partial T27; `test-mcp-wire` 33 by composition from CP-B20-4
