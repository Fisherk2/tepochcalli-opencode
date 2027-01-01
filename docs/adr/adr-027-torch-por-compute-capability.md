# ADR-027: Torch variant according to the GPU compute capability

* **Status:** Accepted, 2026-12-11 — owner's FTR: automatic cu126 chosen via question in session 2026-12-11
* **Date:** 2026-12-11
* **Decision Makers:** Fisherk2 (owner; decision in session 2026-12-11: GPU with CC <7.5 → extra `cu126` auto-selected by the probed CC)
* **Consulted:** [ADR-026](adr-026-torch-por-device.md) (variant by device; this ADR **supersedes** only its device→extra mapping, the rest remains in force) · [ADR-015](adr-015-dispositivo-inferencia-wizard.md) (explicit device) · PyTorch primary source `torch/cuda/__init__.py` v2.14.1 (`PYTORCH_RELEASES_CODE_CC`) · PyTorch indexes verified 2026-12-11
* **Informed:** maintainers of the payload `pyproject.toml`/`uv.lock` and of the wizard (`installer_venv`, host probe)
* **Traceability:** beta.13 field failure (GTX 1050, sm_61: the `+cu130` wheel does not compile its architecture and the `embed-check` gate dies loading the model); lock regenerated 2026-12-11: 163 → 180 packages, 914 181 → 977 770 bytes, with `torch 2.14.1+cu126` present (linux+win)

## 1. Context and Problem Statement

ADR-026 maps every CUDA device to the single `cu130` wheel. But PyTorch compiles each CUDA wheel for a closed set of architectures: according to `PYTORCH_RELEASES_CODE_CC` (primary source `torch/cuda/__init__.py` v2.14.1), the cu126 wheel covers codes {50, 60, 70, 75, 80, 86, 90} and cu130 {75, 80, 86, 90, 100, 120}. A GPU with compute capability <7.5 (e.g. the GTX 1050 sm_61 of the beta.13 failure) receives a wheel that cannot execute its architecture: the sync "works" and the gate dies building the model on CUDA. The host probe only returned the GPU name; the CC was never even asked.

## 2. Decision Drivers

* **The wheel must match the real architecture:** the device→extra mapping needs the probed CC, not only the persisted device.
* **A single universal lock:** the three variants (`cpu`, `cu126`, `cu130`) coexist in the same `uv.lock`; the choice is made at sync time (same principle as ADR-026), with pairwise conflicts among the three extras.
* **Without a known CC, ADR-026 behavior is kept** (CUDA → cu130): the probe can fail and that must never bring down the installation.
* **No wheel compiles CC <5.0** (cu126 starts at code 50): it maps to cu130 and the typed gate explains the remedy (see §6).
* **The pin does not change:** `torch==2.14.1` remains the pin (ADR-018); only a third extra with its explicit index is added.

## 3. Considered Options

* **Option A (chosen):** third extra `cu126` (`torch==2.14.1` from `https://download.pytorch.org/whl/cu126`, explicit index) + pairwise conflicts `cpu↔cu126`, `cpu↔cu130`, `cu126↔cu130`; the probe asks `compute_cap` in addition to the name and `sync_extra(device, cc)` chooses: CUDA with 5.0 ≤ CC < 7.5 → `cu126`; rest of CUDA (CC ≥7.5, unknown, <5.0) → `cu130`; non-CUDA → `cpu`.
* **Option B:** detect the CC only to warn (without changing the wheel) — rejected: the warning does not prevent the field failure; the owner chose the automatic one via question (2026-12-11).
* **Option C:** lower the torch pin to a version with a wheel covering CC <7.5 and ≥7.5 at once — no such single wheel exists in the verified indexes (wheels are by CUDA version with arch sets disjoint at the 7.5 edge); it would touch ADR-018 without need.

## 4. Decision Outcome

**Chosen option:** Option A, because `torch==2.14.1+cu126` exists in the cu126 index (24 cp312 linux/win wheels, verified 2026-12-11), the pattern is the same as ADR-026 extended to three extras, and the CC is data that `nvidia-smi` already exposes in the same query as the name.

* `pyproject.toml`: extra `cu126 = ["torch==2.14.1"]`, source `{ index = "pytorch-cu126", extra = "cu126" }` and explicit index `https://download.pytorch.org/whl/cu126`; `conflicts` becomes three pairwise groups (uv does not admit a mutual triple group).
* Probe: `nvidia-smi --query-gpu=name,compute_cap --format=csv,noheader`; the first line is split at the LAST comma (a name with a comma does not break the CC), `6.1` → `(6, 1)`; parse failure or via rocm ⇒ `compute_capability: None` (the GPU exists, the CC is unknown). Only the first GPU rules: with heterogeneous GPUs the CC is that of the first (declared shortcut).
* Wizard: `sync_extra(device, cc)` according to Option A's table; the CC reaches `sync_args`, `locked_packages`, `v19_gate` and `run_deps_sync` from the probe's memoized snapshot in Install (`SysHostProbe`) and in Update (`UpdateDeps.host`). The CUDA labels of V-10/V-08 show the measured CC and, below 7.5, the `cu126 wheel` mention.
* Lock filter (V-19) generalized to three forks from the regenerated lock: torch by suffix `+cpu/+cu126/+cu130`; `nvidia-*-cu12` → cu126; `nvidia-*-cu13` and the bare `nvidia-*` (cu13 wheels without suffix in this lock) → cu130; `cuda-toolkit`/`cuda-bindings` share a name across forks and are discriminated by version (`12.*` vs `13.*`).

### 4.1 Confirmation

* `just payload-lock` EXIT 0 (2026-12-11): "Resolved 180 packages", `torch v2.14.1+cu126` present alongside `+cpu`/`+cu130`; the cu12 fork enters with `cuda-toolkit 12.6.3`, `cuda-bindings 12.9.11` and the `nvidia-*-cu12` (cublas, cupti, nvrtc, runtime, cudnn, cufft, cufile, curand, cusolver, cusparse, cusparselt, nccl, nvjitlink, nvshmem, nvtx).
* Rust tests pin the device+CC→extra matrix (incl. `<5.0` → cu130 and unknown CC → cu130) and the three-fork filter over a synthetic lock with both `cuda-toolkit`/`cuda-bindings` branches.
* `just payload-lock-check` and `just rust-ci` green after regenerating (slice 1, 2026-12-11).

## 5. Pros and Cons of the Options

### Option A — third cu126 extra by probed CC

* ✅ **Pros:** GPUs 5.0–7.4 install a wheel that does compile their architecture; the `2.14.1` pin is kept in all three variants; without a CC, ADR-026 behavior is kept.
* ⚠️ **Cons:** the lock grows (163 → 180 packages; +63 KiB on disk of the lock and the full cu12 stack in the resolver index); three pairwise conflict groups instead of one.
* ⚖️ **Neutral:** Update re-syncs by the same mapping (no TOML migration: the persisted device does not change, the wheel that the same device+CC chooses changes); the V-19 filter remains an approximation without resolving markers (declared in its `shortcut:`), now with `triton`/`cuda-pathfinder` in both CUDA lists.

### Option B — warn without changing the wheel

* ✅ **Pros:** zero lock growth.
* ⚠️ **Cons:** the beta.13 field failure would repeat with a better message; rejected by the owner (automatic cu126).

### Option C — change the torch pin

* ✅ **Pros:** a single CUDA extra.
* ⚠️ **Cons:** there is no single wheel covering both sides of the 7.5 edge in 2.14.1; it would reopen the pin policy (ADR-018) to solve what Option A solves with one more extra.

## 6. Consequences

* ✅ **Positives:** a GTX 1050 (sm_61) installs `torch+cu126` and the gate runs on its GPU; the name alone no longer decides the wheel silently (V-10/V-08 show the CC).
* ⚠️ **Negatives / Risks:** the universal lock is heavier and the resolver takes longer cold; GPUs with CC <5.0 still have no valid wheel (→ cu130 by the table, with the typed gate as explanation); a probe returning a wrong CC would choose the wrong wheel (parsing is strict and fails to `None` ⇒ cu130, the previous behavior).
* ⚖️ **Neutral / Paradigm Shifts:** `sync_extra` now receives the CC (every caller threads it from its probe: Install and Update included); no `tepochcalli.toml` migrates — the persisted device is kept as-is.
* ⚖️ **Typed gate and CPU retry (same slice, 2026-12-11):** `embed-check` carries a precheck replicating torch's arch rule (`DEVICE_REQUIREMENT`) and fails with `E_DEVICE_UNSUPPORTED` before building the model if the wheel has no kernels for the GPU. In Install, a gate failure with a CUDA device explicitly asks whether to retry on CPU (accepting persists `device = "cpu"` and completes without re-downloading; declining or a second failure keeps the fatal V-18/exit 45 semantics with the snapshot preserved). Change (C2) offers no retry: it aborts without applying, intact.

## 7. Related Decisions

* [ADR-026](adr-026-torch-por-device.md) — variant by device: **this ADR supersedes only its device→extra mapping** (`cuda`→`cu130` becomes `cuda+CC<7.5`→`cu126`); the rest of ADR-026 (conflicting extras, `--no-dev`, `UV_LINK_MODE=copy`, gate with `--device`) remains in force intact.
* [ADR-015](adr-015-dispositivo-inferencia-wizard.md) — explicit device: the CC does not auto-select any device; it only chooses the wheel within the already chosen device.
* [ADR-018](deprecated/adr-018-refresco-pines-dependencias-payload.md) — pin policy: the `torch==2.14.1` pin does not change.

## 8. Compliance and Review

* **Success metrics:** an installation with a GPU CC <7.5 contains `torch+cu126`; with CC ≥7.5 or unknown, `torch+cu130`; with `cpu`, `torch+cpu`; `just payload-lock-check` green.
* **Next review date:** 2027-06-11
* **Revisit triggers:** the torch pin stops publishing a `+cu126` or `+cu130` build in its index; PyTorch unifies the arch sets per wheel; another CC edge appears requiring a fourth extra.

## Amendment 2026-12-21 (beta.24 cycle) — partial supersession

Owner authorization 2026-12-21: partially outdated Accepted ADRs may be edited; original text above remains intact.

* **Superseded:** the uniform `torch==2.14.1` pin and the three-extra inventory (`cpu`/`cu126`/`cu130`) → [ADR-028](adr-028-rocm-amd.md) adds the fourth `rocm714` extra and [ADR-029](adr-029-refresco-pins-beta20.md) diverges the pins (`cpu`/`rocm714` → `torch 2.15.0`; `cu126`/`cu130` stay `2.14.1`; evidence: `obsidian-workspace/.tepochcalli/pyproject.toml`).
* **Remains in force:** the compute-capability → wheel mapping (`cuda` + 5.0 ≤ CC <7.5 → `cu126`, rest of CUDA → `cu130`), the host probe and the no-CC fallback to `cu130`.
