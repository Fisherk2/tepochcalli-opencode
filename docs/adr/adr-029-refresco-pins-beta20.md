# ADR-029: Full beta.20 pin refresh (Python + Rust + maturin, divergent torch per extra)

* **Status:** **Accepted** (FTR granted 2026-12-16)
* **Date:** 2026-12-16
* **Decision Makers:** Fisherk2 (repo owner; "raise EVERYTHING to latest" decision, 2026-12-16)
* **Consulted:** [docs/diagnosis/beta19-field-report.md §D](../../docs/diagnosis/beta19-field-report.md) (photo of pins and verified latest, 2026-12-16); SP3/SP4/SP5 probes of the beta.20 phase; [ADR-011](adr-011-politica-dependencias-dos-librerias.md) §4.6/D56; [ADR-018](deprecated/adr-018-refresco-pines-dependencias-payload.md) lines 71-72 and §4.1; PyPI/crates/PyTorch indexes verified 2026-12-16
* **Informed:** maintainers of `.tepochcalli/pyproject.toml` and `uv.lock`, of the Rust wizard (`crates/tepochcalli/`), of the PyPI wheel (maturin) and of the gate suites
* **Traceability:** [docs/diagnosis/beta19-field-report.md §D](../../docs/diagnosis/beta19-field-report.md); beta.20 amendments of [spec-rag-engine](../../specs/spec-rag-engine.md), [spec-mcp-server](../../specs/spec-mcp-server.md), [spec-embeddings](../../specs/spec-embeddings.md) and [spec-installer-wizard](../../specs/spec-installer-wizard.md); tasks T18/T19 of the beta.20 pins-first phase

> **Scope note:** this ADR **REFINES** the pin policy of
> [ADR-011](adr-011-politica-dependencias-dos-librerias.md),
> [ADR-018](deprecated/adr-018-refresco-pines-dependencias-payload.md),
> [ADR-020](adr-020-catalogo-embedders-sin-default.md),
> [ADR-027](adr-027-torch-por-compute-capability.md) and
> [ADR-028](adr-028-rocm-amd.md) — **it neither replaces nor re-edits them**: their bodies stay
> byte-identical. ADR-018:71-72 requires a new ADR when changing the `litellm` range, and its
> revisit trigger ("stable publication of `litellm 1.111+`") is fired: this ADR is that ADR.
> The two-library diet (`cocoindex` + `markitdown`), the
> `constraint-dependencies` mechanism (ADR-011 D56), ADR-027's compute capability ranges and ADR-028's
> ROCm `rocm714` extra remain intact.

## 1. Context and Problem Statement

The beta.19 field diagnosis ([beta19-field-report.md §D](../../docs/diagnosis/beta19-field-report.md))
photographs lagging pins on the product's three surfaces: the Python payload
(`.tepochcalli/pyproject.toml` + `uv.lock`), the Rust wizard (`crates/tepochcalli/Cargo.toml` +
`Cargo.lock`) and the build/host chain (maturin, `uv`). None of those lags is an
open advisory of the gravity that motivated ADR-018, but the tree stays anchored to
old series (`cocoindex 1.0.x`, `huggingface-hub 1.33.0`, uncollected Rust majors) and every
future relock inherits that drift.

The owner decided (2026-12-16) to **raise EVERYTHING (Python + Rust + maturin) to latest**, with a
caveat measured in probe SP5: **there is no single torch pin** — the per-extra indexes
publish different versions (see §4.1), so "latest" applies per surface and,
in torch, per extra. Every major touching a sensitive edge (mypy, cocoindex,
huggingface-hub, signal-hook) carries a targeted verification and, if it breaks, a documented reversion
in this same ADR (see §8) — never a silent relaxation of the gate.

Question: how to bring the three surfaces to their verified latest without reopening the
D1-D8 decisions, without a false single torch pin and without a broken major sneaking in silently?

## 2. Decision Drivers

* **Explicit owner decision:** raise EVERYTHING to latest (Python + Rust + maturin) in beta.20,
  with divergent torch per extra because no single pin exists (SP5 measured).
* **ADR-018:71-72 fulfilled:** changing the `litellm` range requires a new ADR; its
  `1.111+` trigger is fired. This ADR satisfies it without re-editing ADR-018.
* **Zero new library:** the whole refresh happens inside the already-resolved tree or via the
  ranges declared in `Cargo.toml`/`pyproject.toml`; the two-library diet (ADR-011) does not change.
* **Majors only with targeted verification:** each major jump (mypy 2, cocoindex 1.4,
  huggingface-hub 2, signal-hook 0.4, sha2 0.11, sysinfo 0.40) is tested on its surface
  before closing its commit; if it forces a shim or breaks a gate, the pin is reverted and noted.
* **Gates intact:** mypy's `--strict` is kept; no gate is relaxed so a new pin passes.
* **Reproducibility by diff:** the relock is inspected in full (`uv.lock` whole) and each
  major enters in its own revertible atomic commit (T18/T19).

## 3. Considered Options

* **Option A (chosen):** full refresh to verified latest 2026-12-16 on the three
  surfaces, with divergent torch per extra (2.15.0 on cpu/rocm714; 2.14.1 on cu126/cu130)
  and majors with targeted per-surface verification.
* **Option B — Python payload only:** rejected by the owner: it leaves Rust and maturin behind and
  the §D photo would reopen at the next release.
* **Option C — Single torch pin to the global latest:** rejected as impossible (SP5): the
  latest in the cu126/cu130 indexes are 2.14.1; forcing 2.15.0 there does not resolve.
* **Option D — Keep the current pins:** rejected by the owner: it contradicts the "raise EVERYTHING" order
  and perpetuates the drift photographed in §D.

## 4. Decision Outcome

**Chosen option: Option A**, because it fulfills the owner's order on all three surfaces with
versions verified at 2026-12-16 (PyPI, crates.io and PyTorch indexes cited in the
§D diagnosis), keeps ADR-011 D56's mechanism and ADR-027/028's ranges, and bounds
each major with its targeted verification and its possible per-commit reversion.

### 4.1 Target table — Python payload (verified 2026-12-16)

| Package | Today | beta.20 target | Source / verification |
| --- | --- | --- | --- |
| `cocoindex` | 1.0.25 | 1.4.0 | SP4 measured in scratch: private imports (`DeadlineExceededError`, `default_env_loop`) intact, no shim; drags `watchdog 6.0.0 → 7.1.1` forced |
| `markitdown` | 0.1.9 | 0.1.10 | PyPI; `test-converter` gate |
| `litellm` (constraint) | `>=1.110.4,<1.111` | `>=1.113.5,<1.114` | SP3: neither 1.110.4 nor 1.113.5 brings out the 429 via `num_retries`/`max_retries` ⇒ `search` form 3b in spec-mcp-server; new range per ADR-018:71-72 |
| `torch` extras `cpu`/`rocm714` | 2.14.1 | **2.15.0** | Rocm meta `7.14.* → 7.14.1`, `triton-rocm ~=3.9`, `requires_python>=3.11` with no impact on cp312 (SP5) |
| `torch` extras `cu126`/`cu130` | 2.14.1 | **2.14.1 (stays)** | Latest in their indexes; ADR-027 CC ranges intact. Divergence per extra: no single pin exists (SP5) |
| `sentence-transformers` | — | 6.3.0 | Transitive; forces `huggingface-hub>=2.4,<3` |
| `transformers` | — | 5.27.1 | Transitive; forces `huggingface-hub>=2.4,<3` |
| `huggingface-hub` | 1.33.0 | 2.7.0 | Aligned venv + `HF_PIN` (`hf_cli.rs:30`, `uvx` subprocess); re-verify `snapshot_download`/CLI 2.x doc in S-pins |
| `mcp` | 2.3.0 | 2.3.0 (kept) | Already latest |
| `constraint-dependencies` floors | ADR-018 | Verified latest | `filelock`/`pillow 13.0.0` (already latest)/`soupsieve`/`opentelemetry-api` to their verified latest at relock |

### 4.2 Target table — development (dev)

| Tool | Today | beta.20 target | Source / verification |
| --- | --- | --- | --- |
| `mypy` | 1.20.2 | 2.4.1 (major) | `--strict` intact; if it breaks, documented reversion in §8 — never relax the gate |
| `ruff` | 0.17.1 | 0.17.7 | Double pin: dev + `Justfile` (`uvx`) |
| `pytest` / `coverage` / `pytest-xdist` | current | Latest at relock | Pinning the PyPI source in the relock commit |

### 4.3 Target table — Rust (`Cargo.toml`, ranges) and build/host

| Crate / tool | Today | beta.20 target | Targeted verification |
| --- | --- | --- | --- |
| `signal-hook` | 0.3 | 0.4.6 (major) | SIGINT / exit 41 |
| `sha2` | 0.10 | 0.11.3 (major) | SHA-256 verification of `uv` |
| `sysinfo` | 0.36 | 0.40.5 (major) | Host probe |
| `ureq` | — | 3.6.0 | `rust-smoke` |
| In-range, untouched `Cargo.toml` | — | `dialoguer 0.12.1`, `tar 0.4.47`, `tracing`/`tracing-appender`/`tracing-subscriber`, `zip 9.9.0`, `flate2`, `serde_json` | Relock within the declared range |
| Already latest (no change) | — | `indicatif`, `libc`, `thiserror`, `tempfile`, `setuptools` | — |
| `maturin` (build) | 1.15.0 | 1.16.0 in 3 sites | `crates/pyproject.toml:9`, `Justfile:463`, `.github/workflows/wheels.yml:69`; re-test the `Justfile:458-462` shortcut |
| `uv` (host) | 0.12.9 | 0.13.16 | Separate commit; re-verify the `UV_PROJECT_ENVIRONMENT` quirk |

### 4.4 Procedure (just recipes only)

1. **Payload:** relock via the payload lock recipe inspecting the full `uv.lock` diff
   (no diff line unexplained); `python-sync` and per-surface gates:
   `quality`, `test-converter`, `test-engine`, `test-mcp-tools`, `test-mcp-wire`, `acceptance`,
   `bench-smoke`, `third-party`.
2. **Rust:** `rust-update` one crate per call (the §4.3 majors, one by one); `rust-ci`
   per surface and `rust-wheel-verify` when closing the wheel.
3. **Close:** full `just ci` locally (never in CI, owner's rule) before integrating.
4. **Atomicity:** each major enters in its own atomic commit (T18/T19), revertible without
   dragging the rest.

### 4.5 Confirmation

* The `uv.lock`/`Cargo.lock` diff is inspected in full at each relock; lock growth is
  measured by that diff (no delta is promised).
* `mypy --strict` green with 2.4.1, or reversion noted in §8 — the gate is not touched.
* `cocoindex 1.4.0` with no shim (SP4) and `watchdog 7.1.1` exercised at least by `test-engine`;
  live-watch live remains a declared gap (§6).
* `litellm >=1.113.5,<1.114` resolved in the lock and `search` in form 3b (spec-mcp-server).

## 5. Pros and Cons of the Options

### Option A — Full refresh with divergent torch (chosen)

* ✅ **Pros:** the three surfaces end up at the verified latest 2026-12-16; ADR-018:71-72 is fulfilled
  with a new ADR; each major is revertible by its own commit; torch's divergence
  is written down instead of discovered at the next relock.
* ⚠️ **Cons:** five majors with real breakage surface (mypy 2, cocoindex 1.4,
  huggingface-hub 2, signal-hook 0.4, sha2 0.11/sysinfo 0.40); the lock grows by a still
  unmeasured delta; three verification gaps stay open (§6).
* ⚖️ **Neutral:** no pin reduces torch's surface (same satellite profile per
  extra); the slow Update is **not** fixed by raising pins — S-update fixes it
  (spec-installer-wizard); this ADR only leaves the tree current and reproducible.

### Option B — Python payload only

* ✅ **Pros:** smaller immediate change surface.
* ⚠️ **Cons:** Rust and maturin stay behind; the §D photo reopens at the next release.
* ⚖️ **Neutral:** it contradicts the owner's explicit order.

### Option C — Single torch pin

* ✅ **Pros:** a single number to remember.
* ⚠️ **Cons:** impossible today (SP5): cu126/cu130 top out at 2.14.1 in their indexes.
* ⚖️ **Neutral:** —.

### Option D — Keep the pins

* ✅ **Pros:** zero relock, zero immediate risk.
* ⚠️ **Cons:** permanent drift against the latest; ADR-018's trigger stays fired
  unattended.
* ⚖️ **Neutral:** —.

## 6. Consequences

* ✅ **Positives:** reproducible tree at the latest on all three surfaces; the
  `litellm` range leaves the `1.110.x` series verified in SP3; `huggingface-hub 1.33.0 → 2.7.0`
  aligned between venv and `HF_PIN` closes the double source of truth.
* ⚠️ **Negatives / Risks — declared gaps (not verified in this decision):**
  * **OSV/CVE audit of the relocked tree: pending.** No existing recipe; ADR-018 §4.1 precedent.
    Includes the `litellm 1.113.5` re-check in S-pins.
  * **gfx coverage of `torch 2.15.0+rocm7.14.1` and `triton-rocm ~=3.9`: unverified** (G1/SP5).
  * **Pinned Rust toolchain and GitHub Actions: unverified at latest.**
  * **CUDA/ROCm not measurable on this machine** (this machine has no NVIDIA/AMD GPU to
    exercise cu126/cu130/rocm714; the indexes are verified).
  * **`watchdog 7` unexercised in live-watch** (suites only).
* ⚠️ **Pin rollback:** restore `pyproject.toml`/`uv.lock`/`Cargo.toml`/`Cargo.lock`/
  `HF_PIN` from `413c5f9` (beta.19 preparation) and leave `python-sync` + `quality` +
  `rust-ci` green; per-crate revertible thanks to the T18/T19 atomic commits.
* ⚖️ **Neutral:** no new library, no MCP contract change, no `uvx` channel change
  (ADR-014) nor four-layer topology change. The slow Update is not fixed here (S-update).

## 7. Related Decisions

* [ADR-011](adr-011-politica-dependencias-dos-librerias.md) §4.6/D56 — **refined** (same
  `constraint-dependencies` mechanism, new floors at verified latest).
* [ADR-018](deprecated/adr-018-refresco-pines-dependencias-payload.md) lines 71-72 and §4.1 — **refined**:
  `litellm`'s `<1.111` ceiling rises to `<1.114` with the `>=1.113.5` floor; its `1.111+`
  trigger is attended by this ADR.
* [ADR-020](adr-020-catalogo-embedders-sin-default.md) — **refined** in its
  `huggingface_hub 1.33.0 → 2.7.0` pin (venv + `HF_PIN` aligned); the rest (no default,
  `test-embed` gate, `%` with a real total) intact.
* [ADR-027](adr-027-torch-por-compute-capability.md) — **refined** only in version: the
  CC ranges do not change; cu126/cu130 stay at 2.14.1.
* [ADR-028](adr-028-rocm-amd.md) — **refined** only in version: `rocm714` rises to torch
  2.15.0 (rocm meta 7.14.1, `triton-rocm ~=3.9`); badges, per-vendor blocking and `device = "cuda"`
  intact.
* [ADR-001](adr-001-motor-rag-cocoindex.md) — the engine remains CocoIndex; it only rises in
  series (1.0.25 → 1.4.0, SP4 with no shim).

## 8. Compliance and Review

* **Success metrics:** `uv.lock` resolves table §4.1 with the diff inspected;
  `huggingface-hub 2.7.0` aligned (venv + `HF_PIN`); each §4.3 major with its targeted test
  green; full `just ci` green locally at close; each major in its atomic commit.
* **Next review date:** 2027-06-16 (or sooner if a trigger fires).
* **Revisit triggers:**
  * If a major (mypy 2, cocoindex 1.4, hub 2, signal-hook 0.4) forces a shim or a reversion,
    **this** ADR is amended with a dated note in §9 — the decision body is not edited
    silently.
  * Publication of torch 2.15+ for cu126/cu130 reopens §4.1's divergence.
  * New advisory within the new ranges (incl. the pending OSV re-check of `litellm 1.113.5`
    in S-pins).

## 9. Amendment notes

* Owner's FTR granted 2026-12-16 in CP-B20-2; the default batch of S-batch stays in the op's internal batcher (64), with SP1 accepting 128 in gateway GO.
* Note 2026-12-16: this ADR's `huggingface_hub==2.7.0` pin also supersedes the `1.33.0` mention in ADR-023's frozen body (without re-editing it); the 2026-12-16 OSV audit over `uv.lock` (213 packages) and `Cargo.lock` (180 crates) returned 0 advisories (control `pillow 12.3.0`=62), closing §6's declared OSV gap.

*No reversion notes on accepting the ADR (2026-12-16). Every reversion or shim that a major forces
is noted here with date and reason, per §8.*

---
*Format based on [MADR v4.0](https://adr.github.io/madr/), like [adr-template.md](adr-template.md).*
