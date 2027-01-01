# ADR-028: ROCm execution for AMD GPUs (rocm7.14 TheRock)

* **Status:** Accepted, 2026-12-11 — owner's decisions via question in session 2026-12-11 (full AMD now in beta.14; rocm7.14 TheRock variant; badges per vendor; wrong vendor blocked)
* **Date:** 2026-12-11
* **Decision Makers:** Fisherk2 (owner)
* **Consulted:** [ADR-026](adr-026-torch-por-device.md) (variant by device) · [ADR-027](adr-027-torch-por-compute-capability.md) (cu126 by CC; this ADR extends its mapping, does not touch it) · [ADR-015](adr-015-dispositivo-inferencia-wizard.md) (explicit device) · PyTorch docs on HIP (`torch.device('cuda')` is the HIP device) · PyTorch/AMD indexes verified 2026-12-11
* **Informed:** maintainers of the payload `pyproject.toml`/`uv.lock`, of the host probe and of the V-08/V-10 rows
* **Traceability:** lock regenerated 2026-12-11: 180 → 210 packages (+30), 977 770 → 1 055 228 bytes, with `torch 2.14.1+rocm7.14`, 25× `rocm-sdk-device-gfx*` and `triton-rocm 3.8.0`; lock diff = additions only (zero churn in the rest)

## 1. Context and Problem Statement

The wizard only offered NVIDIA GPU execution (CUDA rows with cu126/cu130 wheels, ADR-026/027): a host with an AMD GPU saw CUDA rows that could not run on its hardware, or no GPU row at all. The owner decided (2026-12-11) to implement full ROCm in beta.14, with two UX guards: each GPU row carries its vendor badge (`[NVIDIA]`/`[AMD]`) to choose by brand, and the wrong vendor's option stays **blocked** — AMD detected ⇒ CUDA blocked, with zero probability of choosing wrong (precedent: the main menu/V-07 `[Blocked option]` reasons, visible in the body and never in the `Select`).

## 2. Decision Drivers

* **Zero probability of choosing the wrong vendor:** rows are offered by detected vendor; the other vendor is announced as blocked, never selectable.
* **Torch already speaks HIP with device `cuda`:** in PyTorch, `torch.device('cuda')` IS the HIP device and `rocm`/`hip` are not valid device strings. The ROCm row persists `device = "cuda"`/`"cuda:N"` in the TOML just like CUDA; only the installed wheel changes. No TOML migration.
* **Full gfx coverage accepting the cost:** the owner chose the **rocm7.14 TheRock** variant (`device-all`: the 25 gfx architectures of the index) over the classic rocm7.2, whose wheels leave out consumer RDNA1/RDNA2. The cost is the full subtree in the lock (~30 packages).
* **Linux-only in v1:** `torch 2.14.1+rocm7.14` publishes 8 cp312 Linux-only wheels (0 Windows). On Windows/macOS the AMD option cannot exist: blocked rows + CPU.
* **The in-memory choice rules over the probe:** in Install/Change the chosen row's vendor travels in the plan/report (memory only); with no choice (Update/resume), vendor by probe precedence NVIDIA > AMD (declared shortcut §6).

## 3. Considered Options

* **Option A (chosen):** fourth extra `rocm714` in pairwise conflict with the other three (6 groups), `LocalRocm` row with `[AMD]` badges and wrong-vendor blocking, per-vendor probe (both tools, no early return), `sync_extra(device, vendor, cc)` mapping.
* **Option B:** classic rocm7.2 (meta-packages `rocm-hip-runtime`/`rccl`/`rocblas`…, +~3 packages) — **rejected by the owner**: RDNA1/RDNA2-consumer coverage gaps vs TheRock's `device-all`.
* **Option C:** persisted device `"rocm"` — rejected: torch rejects it as a device string (HIP is requested as `cuda`); it would force per-vendor branches in the flow/MCP for nothing.

## 4. Decision Outcome

**Chosen option:** Option A, because `torch==2.14.1+rocm7.14` exists at `https://download.pytorch.org/whl/rocm7.14` (8 cp312 Linux wheels, verified 2026-12-11), its METADATA drags `rocm[device-all,libraries]==7.14.*` and `triton-rocm~=3.8.0`, and the conflicting-extras pattern of ADR-026/027 was already proven by the resolver.

* `pyproject.toml`: `rocm714 = ["torch==2.14.1", "rocm[device-all,libraries]==7.14.*"]` — the direct dependency on the `rocm` meta-package is mandatory: uv ignores sources on transitives (uv#9446) and on PyPI `rocm` is another package (0.1.0) without 7.14. Torch source per extra to the `pytorch-rocm714` index, **not explicit**, with `index-strategy = "unsafe-best-match"`: the transitive `rocm-sdk-*` only live in that index (repo.amd.com via the PyTorch index). Proven: without source lines for `rocm`/`triton-rocm` the lock resolves the same — they are not declared. Six pairwise conflict groups.
* Probe: both tools with no early return (`nvidia-smi` csv `name,compute_cap`; `rocm-smi --showproduct` with name + `GFX Version: gfxNNNN`, fallback `--showproductname`); `HostFacts.gpus: Vec<GpuInfo>` with `vendor` and `gfx_arch` per entry (max. one per vendor, the first GPU of each tool). No `amd-smi` in v1.
* Rows: `EmbedderChoice::LocalRocm` (persists `cuda`/`cuda:N` via HIP). Badges after the token in V-10/V-08 (`CUDA [NVIDIA]`, `ROCm [AMD]`, `cuda:N [NVIDIA]`, `rocm:N [AMD]`); the undetected vendor is announced `[Blocked option]` in the screen body (names from the menu precedent) and **never** enters the `Select` options (invariant pinned by tests on both screens).
* Sync: `sync_extra(device, vendor, cc)` — `cuda`/`cuda:N` + AMD → `rocm714` (the vendor wins over the CC); NVIDIA/unknown keeps ADR-027. The V-19 filter discriminates four forks from the real lock (`rocm`/`rocm-sdk-*`/`triton-rocm` → rocm714).
* Gate (§ HIP precheck, commit 2): with a HIP build detected via `torch.version.hip`, compatibility is by **gfx membership** (`gcnArchName` ∈ `get_arch_list()` normalized by `:`), not by ADR-027's sm_ rule; without membership ⇒ `E_DEVICE_UNSUPPORTED` before building. Install's CPU retry already covers any failure with device `cuda`, AMD included, with no Rust change.

### 4.1 Confirmation

* `just payload-lock` EXIT 0 (2026-12-11): "Resolved 210 packages"; new entries = 28× `7.14.1` (rocm + core + libraries + 25 device-gfx) + `triton-rocm 3.8.0` + `torch 2.14.1+rocm7.14`; zero version changes in the rest (measured by diff).
* `just payload-lock-check`, `just rust-ci`, `just md-lint` green after regenerating (commit 1).
* Rust tests pin the per-vendor rows/options matrix (none/NVIDIA/AMD/both), the blocked-never-selectable invariant, the device+vendor+CC→extra matrix and the four-fork filter.
* **No verification on real AMD hardware** (pending field): the evidence is lock + indexes + tests with fakes.

## 5. Pros and Cons of the Options

### Option A — rocm714 TheRock `device-all` with per-vendor blocking

* ✅ **Pros:** Linux AMD GPUs install a wheel covering their gfx (incl. RDNA1/2); persisted device identical to CUDA (zero migration); the user cannot choose the wrong vendor.
* ⚠️ **Cons:** the lock grows by ~30 packages and the full ROCm stack travels in the resolver even if only one gfx is used; Linux only (Windows AMD ⇒ forced CPU with the blocked row visible).
* ⚖️ **Neutral:** Update/resume with no in-memory choice resolve the vendor by NVIDIA > AMD precedence (with both GPUs, Update syncs the NVIDIA wheel even if the user had chosen ROCm in Install — bounded: it only affects the deps *refresh*, never the persisted device).

### Option B — classic rocm7.2

* ✅ **Pros:** +~3 packages in the lock.
* ⚠️ **Cons:** RDNA1/RDNA2-consumer gaps — the owner explicitly rejected them in favor of full coverage.

### Option C — persisted device `"rocm"`

* ✅ **Pros:** the TOML would name the vendor.
* ⚠️ **Cons:** torch does not accept `"rocm"` as a device (hip/cuda is the HIP device); it would break the flow contract with no benefit.

## 6. Consequences

* ✅ **Positives:** a host with a Linux AMD GPU installs `torch+rocm7.14` and the gate runs on its GPU via HIP; brand choice is error-proof (visible blocking, zero selectable); `device` in the TOML does not change contract.
* ⚠️ **Negatives / Risks:** the universal lock is even heavier (210 packages) and the AMD index is consulted on every resolution (`unsafe-best-match` over two indexes); on macOS/Windows the rocm714 extra has no wheels (the universal lock resolves it for Linux only via torch markers — verified by `payload-lock-check`, not by a real Windows sync); an `rocm-smi` probe with a format other than the parsed one leaves `gfx_arch: None` (the row is still offered, the HIP gate decides).
* ⚖️ **Neutral / Paradigm Shifts:** the probe becomes a per-vendor collection (`gpus: Vec<_>`, max. one per vendor); `sync_extra` receives the vendor chosen in memory (plan/report) or the probe precedence; V-19 is a preview (in I4 the list uses probe precedence; in dual-vendor with a chosen ROCm row, the preview list may differ from the real sync — I5's sync rules).

## 7. Related Decisions

* [ADR-026](adr-026-torch-por-device.md) / [ADR-027](adr-027-torch-por-compute-capability.md) — variant by device and by CC: this ADR adds the fourth extra and the vendor dimension to the mapping; the rest remains in force.
* [ADR-015](adr-015-dispositivo-inferencia-wizard.md) — explicit device without auto-selection: kept (the vendor does not auto-select a device; it only blocks impossible rows).

## 8. Compliance and Review

* **Success metrics:** an installation with an AMD GPU on Linux contains `torch+rocm7.14` and its `embed-check` runs with `--device cuda` via HIP; with NVIDIA, `cu126`/`cu130` as in ADR-027; `just payload-lock-check` green.
* **Next review date:** 2027-06-11
* **Revisit triggers:** the `device-all` cost bites (extras per gfx or per RDNA family); PyTorch publishes official ROCm wheels for Windows; classic rocm7.2 closes its RDNA1/2 gaps (re-evaluate Option B); `unsafe-best-match` introduces a wrong package via a name collision between indexes.

## Amendment 2026-12-21 (beta.24 cycle) — partial supersession

Owner authorization 2026-12-21: partially outdated Accepted ADRs may be edited; original text above remains intact.

* **Superseded (pin and count only):** `torch==2.14.1` for `rocm714` and the "210 packages" lock count → [ADR-029](adr-029-refresco-pins-beta20.md): `rocm714` pins `torch 2.15.0+rocm7.14` (`obsidian-workspace/.tepochcalli/pyproject.toml`); the package count follows the beta.20 lock.
* **Remains in force:** the fourth `rocm714` extra (`device-all`, pairwise conflicts), `[NVIDIA]`/`[AMD]` rows with wrong vendor blocked, `device = "cuda"` persisted via HIP and Linux-only scope.
