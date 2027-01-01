# ADR-026: Torch variant according to the chosen device

* **Status:** Accepted 2026-12-10 — owner's decision (session 2026-12-10, slice S3/D2)
* **Date:** 2026-12-10
* **Decision Makers:** Fisherk2 (owner; D2 decision + exclusion of dev deps in the user venv)
* **Consulted:** [ADR-015](adr-015-dispositivo-inferencia-wizard.md) (explicit device; its review trigger invites extending the torch backends under the same contract) · [ADR-018](deprecated/adr-018-refresco-pines-dependencias-payload.md) (pin policy; the pin does not change) · official uv guide `guides/integration/pytorch` (Context7 `/astral-sh/uv`, 2026-12-10) · PyTorch indexes measured 2026-12-10
* **Informed:** maintainers of the payload `pyproject.toml`/`uv.lock`, of the wizard (`installer_venv`, `flow_contract`) and of the dev repo (Justfile/CI)
* **Traceability:** index evidence 2026-12-10: `torch-2.14.1+cu130` published at <https://download.pytorch.org/whl/cu130/torch/> (24 wheels); `cu126` also publishes 2.14.1 (24), `cu128`/`cu129` none (0); `2.14.1+cpu` at <https://download.pytorch.org/whl/cpu/torch/>

## 1. Context and Problem Statement

The unconditional CPU pin of `torch==2.14.1` (2026-10-21, via source to `pytorch-cpu`) predates ADR-015 (explicit device, 2026-11-19): the wizard persists `device` and the flow honors it at runtime, but the wizard's `uv sync` never saw it — every installation resolved CPU-only wheels even if the user had chosen CUDA. In addition, the `embed-check` gate loaded the model without `device=`. And the user sync installed the `dev` group (pytest/mypy/ruff…), which belongs to the repo, not to the vault.

## 2. Decision Drivers

* **The chosen device also rules on disk:** if the user chooses CUDA, the venv must contain the CUDA variant; if CPU, the CPU one — never both (conflicting extras).
* **A single universal lock:** one `uv.lock` containing both variants; the choice is made at sync time, not at lock time.
* **Preserve the uv#9446 intent:** uv ignores source-pins on transitive deps; the direct torch pin must keep existing per variant to route each extra to its index.
* **The user venv carries no development tools** (owner's decision in this session).

## 3. Considered Options

* **Option A (chosen):** extras `cpu`/`cu130` in conflict (`[tool.uv] conflicts`), each with `torch==2.14.1` and source to its explicit index; the wizard passes `--extra` according to the persisted device.
* **Option B:** raise the torch pin to a version present in both indexes — unnecessary: 2.14.1 already publishes `+cpu` and `+cu130` (evidence above); it would touch ADR-018 without need.
* **Option C:** `default-extras = ["cpu"]` instead of an explicit `--extra` per invocation — not adopted: the default+explicit interaction against `conflicts` would leave the wizard's CUDA sync dependent on unverified semantics; the explicit per-invocation pattern is that of the official guide.

## 4. Decision Outcome

**Chosen option:** Option A, because it is uv's official pattern for PyTorch by extra, keeps a single lock and makes ADR-015's device choice effective on disk.

* `pyproject.toml`: torch leaves `[project] dependencies` for `[project.optional-dependencies]` (`cpu`, `cu130`), with `conflicts = [[{extra="cpu"}, {extra="cu130"}]]` and `[tool.uv.sources]` per extra to the explicit `pytorch-cpu`/`pytorch-cu130` indexes.
* Wizard: `uv sync --frozen --no-dev --extra <extra>` (`cuda`/`cuda:N` → `cu130`; the rest, including api/none, → `cpu` for a uniform venv shape) with `UV_LINK_MODE=copy` (N0: no hardlink fallback between filesystems; on NTFS/fuseblk the cold sync measured 400.1 s with full copy).
* Gate: the wizard passes `--device <persisted>` to `embed-check` and the flow delivers it to `SentenceTransformer(device=...)`; if the installed wheel does not support the device, the failure rises as a gate failure — never a silent fallback to CPU.
* Dev repo: `just python-sync` and every `uv run` in the Justfile carry `--extra cpu` (measured: without the extra, `uv run` installed the `cu130` stack —20 packages— over the CPU variant); the CI sync likewise.

### 4.1 Confirmation

* `just payload-lock-check` green and the lock contains `2.14.1+cpu` and `2.14.1+cu130`.
* Rust tests pin the device→extra matrix (`sync_args`) and `--no-dev`/`UV_LINK_MODE=copy`; the Python fake pins that `--device` reaches the constructor kwargs.
* `just python-sync`, `just rust-ci`, Python lint/fmt/types and `test_flow_cli` green (2026-12-10).

## 5. Pros and Cons of the Options

### Option A — conflicting extras + `--extra` by device

* ✅ **Pros:** the chosen device is materialized on disk; a single lock; official uv pattern.
* ⚠️ **Cons:** choosing CUDA downloads the full stack (~5 GB vs ~1–2 GB for the CPU variant).
* ⚖️ **Neutral:** the sync requires exactly one extra; no `uv sync`/`uv run` in the repo can be "bare".

### Option B — raise the torch pin

* ✅ **Pros:** it would choose a version with guaranteed cu builds.
* ⚠️ **Cons:** unnecessary (2.14.1 is already in both indexes) and it reopens ADR-018's pin policy.

### Option C — `default-extras`

* ✅ **Pros:** no caller would need `--extra`.
* ⚠️ **Cons:** default+explicit conflict risk in the CUDA sync; unverified semantics.

## 6. Consequences

* ✅ **Positives:** installing with a GPU stops being silently CPU-only; the gate measures the model on the real device; the user venv stops dragging the `dev` group.
* ⚠️ **Negatives / Risks:** ~5 GB extra when CUDA is chosen; on NTFS copy time remains the dominant cost (`UV_LINK_MODE=copy` makes it explicit, not free); the `cu130` variant only exists if PyTorch publishes that wheel for the pin (index-availability caveat: if a pinned version had no CUDA build, Option B applies); on macOS the CUDA variant does not install (the uv guide warns about it) — the wizard maps `mps`/`auto` to `cpu`.
* ⚖️ **Neutral / Paradigm Shifts:** every `uv sync`/`uv run` in the repo declares `--extra cpu`; a fresh development venv needs `just python-sync` before the first run (later `uv run`s keep the installed variant).

## 7. Related Decisions

* [ADR-015](adr-015-dispositivo-inferencia-wizard.md) — explicit device; this ADR exercises its review trigger on torch backends without touching its contract.
* [ADR-018](deprecated/adr-018-refresco-pines-dependencias-payload.md) — pin policy: the `torch==2.14.1` pin does not change, only where it lives.
* [ADR-011](adr-011-politica-dependencias-dos-librerias.md) — two libraries: kept; torch remains transitive via `sentence-transformers`, directly pinned per variant.

## 8. Compliance and Review

* **Success metrics:** an installation with `device = "cuda"` contains `torch+cu130` and its `embed-check` runs with `--device cuda…`; one with `cpu`, `torch+cpu`; `just payload-lock-check` green.
* **Next review date:** 2027-06-10
* **Revisit triggers:** the torch pin stops publishing a CUDA or CPU build in its index; a new backend appears (another `cuXXX`/`mps`) that the wizard must offer; `default-extras` demonstrates safe semantics against `conflicts`.

## Amendment 2026-12-21 (beta.24 cycle) — partial supersession

Owner authorization 2026-12-21: partially outdated Accepted ADRs may be edited; original text above remains intact.

* **Superseded (this ADR's `device`→extra mapping, §3 Option A / §4):** `cuda`/`cuda:N` → `cu130` is replaced by the compute-capability mapping of [ADR-027](adr-027-torch-por-compute-capability.md) (`cuda` + 5.0 ≤ CC <7.5 → `cu126`, rest of CUDA → `cu130`, unknown CC → `cu130`) and extended by [ADR-028](adr-028-rocm-amd.md) (fourth `rocm714` extra for AMD GPUs on Linux).
* **Remains in force:** conflicting extras in a single lock, per-invocation `--extra` + `--no-dev` + `UV_LINK_MODE=copy`, and the `embed-check` gate with `--device` up to `SentenceTransformer(device=...)` (`obsidian-workspace/.tepochcalli/pyproject.toml` conflicts block).
