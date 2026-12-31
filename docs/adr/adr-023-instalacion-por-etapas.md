# ADR-023: Per-operation staged installation with canonical MODEL_DIR and download via the HuggingFace CLI (replaces ADR-020 §4.6 and ADR-008's D8.4 auto-GC; relocates F1–F8)

* **Status:** Accepted 2026-12-07 — owner's FTR granted on 2026-12-07
* **Date:** 2026-12-07
* **Decision Makers:** Fisherk2 (owner; order of 2026-12-07 to reorder install into stages per
  operation, answers Q1–Q7 of the questionnaire and P1–P6 of the tension points); docs-writer
  (drafting)
* **Consulted:** [wizard-etapas-instalacion](../backlog/wizard-etapas-instalacion.md) (request §1,
  decisions D-014/D-015/D-016 §6, findings and answers §7) · [wizard-cli-vistas](../backlog/wizard-cli-vistas.md)
  (visual standard V-01…V-19) · `huggingface_hub` **v1.33.0** source read 2026-12-07:
  [cli/download.py](https://raw.githubusercontent.com/huggingface/huggingface_hub/v1.33.0/src/huggingface_hub/cli/download.py)
  (`hf download <repo_id> [--revision] [--exclude <glob>] [--local-dir] [--dry-run]`) ·
  [file_download.py](https://github.com/huggingface/huggingface_hub/blob/v1.33.0/src/huggingface_hub/file_download.py)
  (§`_hf_hub_download_to_local_dir`: with `--local-dir` the global cache is not touched and the `.cache/huggingface/` bookkeeping
  stays **inside** the snapshot; `file_download.py:1342-1360` offline no-op re-download) · [ADR-016](adr-016-resiliencia-offline-y-rollback.md) · [ADR-019](adr-019-asistente-cli-consola.md) ·
  [ADR-020](adr-020-catalogo-embedders-sin-default.md) · [ADR-021](adr-021-config-tepochcalli-toml.md) ·
  [ADR-022](adr-022-instalacion-staging-atomico.md) · [ADR-008](adr-008-transparencia-hardware-cambio-modelo.md) ·
  [ADR-015](adr-015-dispositivo-inferencia-wizard.md) · [ADR-017](adr-017-instalacion-filesystem-agnostica.md) ·
  [Códice ADR-003 — atomic staging](https://github.com/Fisherk2/codice-opencode/blob/main/docs/adr/adr-003-atomic-staging.md)
* **Informed:** wizard author (Rust, `crates/tepochcalli/`), maintainers of
  `specs/spec-installer-wizard.md`, `specs/spec-mcp-server.md`, `specs/spec-vault-structure.md`,
  `specs/spec-embeddings.md`, `specs/spec-rag-engine.md`, `docs/APPFLOW.md`, `README.md`, QA
* **Traceability:** [docs/backlog/wizard-etapas-instalacion.md](../backlog/wizard-etapas-instalacion.md) ·
  [CHANGELOG.md](../../CHANGELOG.md) (2026-12-07 rows) · `docs/backlog/decisiones.md` D-014/D-015/D-016 ·
  2026-12-07 amendments (Accepted) of the 5 cited specs

> **Scope note:** this ADR **REPLACES**: (1) the "in-process" download mechanism with
> `snapshot_download` of [ADR-020](adr-020-catalogo-embedders-sin-default.md) §4.3/§4.6 (the download
> becomes a subprocess of the **HuggingFace CLI**), (2) the **swap auto-GC** of
> [ADR-008](adr-008-transparencia-hardware-cambio-modelo.md) D8.4 §5 (models accumulate;
> `--keep-previous` dies), and (3) the **F1–F8** phase nomenclature of the console flow, relocated into
> **per-operation stages** (I/U/C/D/R). `Accepted` ADRs are not re-edited: ADR-008, ADR-019, ADR-020
> and ADR-022 each receive a "Replacement amendment (2026-12-07, Accepted)" paragraph at the end. The
> atomic staging of [ADR-022](adr-022-instalacion-staging-atomico.md) remains the publication mechanism
> (Update's exclusive backup lives in [ADR-024](adr-024-update-backup-merge.md)); the network preflight
> (R-offline-1), the typed cancellation with exit 41 (R-offline-2) and the boundary with
> `degraded` (R-offline-4) of [ADR-016](adr-016-resiliencia-offline-y-rollback.md) remain in force.

## 1. Context and Problem Statement

The live contract orders install as F1–F8 (spec-installer-wizard), with the model download
**after** the venv and inside the flow's Python, the D8.4 swap with auto-GC of the old model, and the
model destination fixed by code literals (`.tepochcalli/models/`) while the owner's
`opencode.json` wrote `MODEL_DIR=.tepochcalli/model` that nobody reads (grep = 0 hits in
`mcp/` and `flow/`). The owner ordered on 2026-12-07 to reorder the internal mechanics of the critical views
(V-15/V-19/V-06/V-13/V-09/V-16) into **per-operation stages**, canonical `MODEL_DIR` read by
all layers, and download via the **HuggingFace CLI**; the UI/UX (V-01…V-19) does NOT change.

## 2. Decision Drivers

* **Zero assumption (AGENTS.md R2/R3):** the F1–F8 order failed in a real run (b10: install 22:36 with
  redundant F7/F8); the new sequence must reflect real dependencies (the host's `uvx` exists
  before the vault venv — ADR-014/017).
* **A single source of truth for the model destination:** today `MODEL_DIR` is dead in the contract;
  it must be the canonical variable read by wizard, MCP and flow.
* **Accumulation > destruction:** returning to a previous model must cost editing the TOML, not
  re-downloading gigabytes (owner's Q5 answer).
* **Keep what is Accepted and still serves:** SHA-pinned, heavy-format exclusions, `%`
  with a real total, zero cross-process resumption, `test-embed` gate, B′ boundary, atomic staging.

## 3. Considered Options

* **Option A (chosen):** per-operation stages (I1–I5 / U1–U5 / C1–C3 / D1–D3 / R1–R4), `MODEL_DIR`
  in the `opencode.json` `environment`, `uvx --from "huggingface_hub==1.33.0" hf download … --local-dir` subprocess download.
* **Option B:** reorder the download after the venv to keep in-process `snapshot_download` —
  discarded: it contradicts the explicit instruction "use the HuggingFace CLI" and would mix
  two mechanisms.
* **Option C:** `MODEL_DIR` in `tepochcalli.toml` — discarded: the TOML belongs to the Python runtime; the
  destination is also needed by the harness (MCP spawned by `opencode.json`) before the TOML exists.

## 4. Decision Outcome

**Chosen option: A**, because it is the only one satisfying the owner's order (Q1–Q7, P1–P6) without reopening the
substantive D1–D8 nor the V-01…V-19 interface.

### 4.1 Per-operation stages (standard nomenclature, UI in English)

The live contract abandons F1–F8 (and H5–H11 as an order): each menu operation has its stages, with
the visible literal in English and the operation view's spinner
([wizard-cli-vistas](../backlog/wizard-cli-vistas.md)):

| Operation | Stage | UI literal | Content |
| --- | --- | --- | --- |
| **Install** (V-15 → V-19 → V-15 → V-17) | **I1** | `Copying workspace files…` | payload-to-vault tree union (scope and merge: [ADR-024](adr-024-update-backup-merge.md)); includes the `opencode.json` `mcp.servers.tepochcalli-rag` merge, which defines `MODEL_DIR` before I2 (ex-F8-merge) |
| | **I2** | `Downloading embedding model…` | download via the HF CLI (§4.4) to `<MODEL_DIR>/<slug>@<sha>/`; skipped with `--skip-model` or "Configure later" |
| | **I3** | `Writing configuration…` | writes **only** `.tepochcalli/tepochcalli.toml` (model + `device`; ADR-021); with `--skip-model` it skips the embedder branch |
| | **I4** | `Creating virtual environment…` | **V-19** gate first; then venv + bootstrap of the pinned `uv` as a **sub-step** (ex-F4; ADR-017) |
| | **I5** | `Installing dependencies…` | deps in the venv; **at the end**: `test-embed` gate + `index-meta.json` (gains the **`revision`** field: mismatch by name+SHA) + structural verification (ex-F7/F8; the gate requires the venv's `sentence-transformers` — sole legal reinterpretation of the order) |
| **Update** (V-06 → V-19 → V-06 → V-17) | **U1–U5** | `Backing up configurations…` / `Updating configuration…` / `Copying workspace files…` / `Updating virtual environment…` / `Updating dependencies…` | semantics in [ADR-024](adr-024-update-backup-merge.md); U3 **never** touches `MODEL_DIR` |
| **Change Embedder — change model** (V-13) | **C1** | `Scanning installed models…` | lists `MODEL_DIR` with the `update` badge (exists; re-downloads at the HEAD SHA) or `install` (does not exist) |
| | **C2** | `Downloading embedding model…` | new `<slug>@<sha>` directory (§4.5); the old one stays accumulated |
| | **C3** | `Writing configuration…` | updates the TOML's `[embedding]`; the operation ends here (re-index belongs to the harness) |
| **Change Embedder — delete model** (V-09) | **D1** | `Scanning installed models…` | `delete` badge on the target |
| | **D2** | `Deleting embedding model…` | deletes the active model's snapshot |
| | **D3** | `Clearing configuration…` | empties the affected TOML variables (if API: `api_key` + ID/provider) |
| **Remove** (V-05 → V-16 → V-17) | **R1–R4** | `Scanning installed models…` / `Removing harness files…` / `Removing embedding models…` / `Removing runtime files…` | owner's order: R2 `.opencode/` + `opencode.json` → R3 `MODEL_DIR` → R4 `.tepochcalli/` (avoids broken config; P6) |

**Unnumbered preamble:** network/prereqs/destination preflight happens before V-05 (outside the
stages). Target durations (NFR `declared`, not SLA): payload <1 min, model <10 min/GB, config
<10 s, venv <30 s, deps <6 min install / <5 min update, listings <3 s, remove 1 GB <2 min and runtime
<5 min.

```mermaid
graph LR
    subgraph PRE["Unnumbered preamble"]
        PF["network + prereqs + destination preflight"]
    end
    subgraph INS["Install — V-15 with V-19"]
        I1["I1 Copying workspace files…"] --> I2["I2 Downloading embedding model…"] --> I3["I3 Writing configuration…"] --> I4["I4 Creating virtual environment…"] --> I5["I5 Installing dependencies…"]
    end
    subgraph UPD["Update — V-06 with V-19"]
        U1["U1 Backing up configurations…"] --> U2["U2 Updating configuration…"] --> U3["U3 Copying workspace files…"] --> U4["U4 Updating virtual environment…"] --> U5["U5 Updating dependencies…"]
    end
    PF --> I1
    PF --> U1
```

### 4.2 Relocation F1–F8 → stages

| Ex-F passage | New destination |
| --- | --- |
| preflight/prereqs (ex-F1/F2) | unnumbered preamble, before V-05 |
| `mcp.servers` merge + `MODEL_DIR` (ex-F8) | inside **I1** (defines `MODEL_DIR` before I2) |
| pinned `uv` bootstrap (ex-F4) | **sub-step of I4** |
| `test-embed` gate + `index-meta.json` + structural verification (ex-F6-gate/F7/F8) | **end of I5** |
| config writing | **I3 only `tepochcalli.toml`** (the rest of the merge lives in I1) |

### 4.3 Canonical `MODEL_DIR`

* **Location:** environment variable in
  `opencode.json → mcp.servers["tepochcalli-rag"].environment`. **Default `.tepochcalli/models`**
  (plural, Q1); the payload's `opencode.json` with singular `model` is corrected as an **implementation
  task** (new TD in `docs/TECH_DEBT.md`), not a documentation one.
* **It does NOT live in `tepochcalli.toml`** (ADR-021 does not change its scope).
* **Admitted form:** vault-relative or absolute path **inside** the vault. Validation at the
  B′ boundary (spec-mcp-server): `..` or escape via symlink ⇒ `VALIDATION_ERROR`; inside the vault
  but outside `.tepochcalli/` ⇒ **warning** in `rag_status.config.problems` (does not fail).
* **Readers:** wizard (I2/C1–C3/D/R), MCP `tepochcalli-rag` (`search`/`rag_status`) and flow
  (`model_store`) read the same variable.
* **Fallback:** missing or unreadable `opencode.json` ⇒ default `.tepochcalli/models` with a DEBUG log;
  never a startup failure.
* **Layout:** each model is a `<MODEL_DIR>/<slug>@<sha>/` snapshot (40-hex SHA, ADR-020 §4.3
  intact).

### 4.4 Download via the HuggingFace CLI (replaces ADR-020 §4.6)

`subprocess`:

```text
uvx --from "huggingface_hub==1.33.0" hf download <id> \
  --revision <sha-40> \
  --exclude onnx/*,openvino/*,openvino_model.*,*.h5,*.onnx,*.msgpack \
  --local-dir <MODEL_DIR>/<slug>@<sha>
```

* Executed from `state_dir()` (ADR-017); the host's **`uvx`** — prerequisite of the `uvx tepochcalli`
  channel (ADR-004/014) —, not the vault's pinned `uv` (which is born in I4).
* **Request errata:** the `huggingface_hub[cli]` extra **does not exist** in v1.33.0 (`click` is a
  core dependency); the canonical form is `--from "huggingface_hub==1.33.0"`.
* The `%` bar consumes the child's **stderr** `tqdm` (b9 pattern); the total comes from
  `hf download … --dry-run` — `--dry-run` raises `DryRunError` with no network ⇒ **no network, no %**,
  coherent with R-offline-1.
* **No cross-process resumption** (the library's `finally` deletes the `.incomplete` files; ADR-020
  §4.6 remains true, the vehicle changes). Re-download at the HEAD SHA = model "update" (`update` badge
  in C1); the HEAD SHA is queried with `hf models info <id> --format json` (there is no
  `hf repo info`/`hf rev-parse` in v1.33.0).
* With `--local-dir` the **global cache is not touched** and `.cache/huggingface/` bookkeeping stays
  **inside** the snapshot: **keep it** (short-circuits the offline no-op re-download,
  `file_download.py:1342-1360`).
* The `test-embed` gate and the `trust_remote_code` guard (ADR-020 §4.4) do not change semantics; the
  typed blocking under `--non-interactive` stays the same.

### 4.5 Accumulation: never auto-GC (replaces ADR-008 D8.4 §5)

Models **accumulate** in `MODEL_DIR`. `Delete model` (D2) and `Remove` (R3) are the **sole**
deletion paths. The swap's `--keep-previous` stops being needed and **dies**; returning to a previous
model = re-selecting it (re-download at the HEAD SHA) or editing the TOML if the snapshot is still there.
Re-index **is not the wizard's job**: it ends at C3/U2 with the TOML write; V-17 warns "stale index
until `index_refresh`" and `E_MODEL_MISMATCH` remains the current MCP signal.
`index-meta.json` records `revision`: mismatch is compared by **name + SHA**, not name alone.

### 4.6 Cancellation (V-18) and flags

* **Install:** V-18 **keeps the complete snapshot** of the model downloaded in this run and purges
  only the partials. **WRITTEN exception to R-offline-3:** the warning's "documents return to their original
  state" refers to notes/PDFs/config, **not** to models (owner's P2: D-015 accumulation and the
  network saving rule).
* **`--non-interactive`:** V-19 is accepted implicitly with a **WARN** in the log (P3; does not break CI).
* **`--skip-model`:** skips I2 and I3's embedder branch; **I4/I5 run** (venv and deps are
  installed all the same).
* **Remove (R1–R4) with honest V-18:** **there is no restore** (no backup exists; ADR-022); cancellation
  leaves the pending staging and the main menu detects the partial state and offers
  **"Finish removal"** (P6).
* Update: rollback restores **only** the 2 configs from the U1 backup ([ADR-024](adr-024-update-backup-merge.md)).

### 4.7 Leveled log (contract in spec, no ADR)

D-018 (`tracing 0.1.44` + `tracing-subscriber 0.3.23` + `tracing-appender 0.2.5` deps authorized by
the owner on 2026-12-07): file in `state_dir()/tepochcalli/` + trail `[HH:MM:SS.mmm LEVEL stage]`
in V-06/V-09/V-13/V-15/V-16/V-18; betas ⇒ DEBUG, stable ⇒ WARN/INFO; `RUST_LOG` override /
`TEPOCHCALLI_LOG`; mandatory secret scrubbing (`hf_…`, `sk-…`). It is drafted in
`specs/spec-installer-wizard.md` §Amendment 2026-12-07 (carries no ADR: internal observability).

## 5. Pros and Cons of the Options

### Option A — stages + `MODEL_DIR` + HF CLI (chosen)

* ✅ **Pros:** order matching real dependencies (the host's `uvx` precedes the venv); I1 defines
  `MODEL_DIR` before the first model write; accumulation = cheap swap with no data to
  destroy; the V-01…V-19 UI does not change; `--local-dir` isolates each snapshot and preserves offline
  bookkeeping.
* ⚠️ **Cons:** two download implementers (Rust orchestrates, Python/HF downloads bytes — more
  subprocess surface than the in-process `tqdm_class` hook); `--dry-run` requires network to give `%`
  (no network: status, never an invented `%` — already was so); `MODEL_DIR` outside `.tepochcalli/` is
  possible and only discouraged with a warning.
* ⚖️ **Neutral:** `presets.toml` stays dead (ADR-020 C6/2026-12-03); per-subphase milestones and the
  aggregate bar come to be labeled with the I/U/C/D/R stages.

### Option B — reorder download after the venv (discarded)

* ✅ **Pros:** zero subprocess; keeps ADR-019/020's `tqdm_class` hook as-is.
* ⚠️ **Cons:** contradicts the owner's explicit order; the model would stay blocked behind ~6 min of
  venv+deps (worst failure profile: the longest, network part at the end).

### Option C — `MODEL_DIR` in `tepochcalli.toml` (discarded)

* ✅ **Pros:** a single Python config path.
* ⚠️ **Cons:** the harness needs the destination before the TOML exists (I1 > I2/I3); it would reopen
  ADR-021's boundary with no real gain.

## 6. Consequences

* ✅ **Positives:** installation contract readable in the UI (named stages, no F1–F8);
  `MODEL_DIR` stops being a phantom variable and becomes the source of truth read by 3 layers;
  cancelling I4/I5 does not waste the download; the model swap drops from "mandatory re-download" to
  re-selection.
* ⚠️ **Negatives / risks:** accumulation fills disk (mitigation: `Delete model`/`Remove`
  explain what is deleted; free disk keeps being shown D8.2); the `uvx` subprocess adds a new failure
  mode (dead child, unparseable stderr) that must map to the existing typed codes;
  the written exception to R-offline-3 reopens "leftovers remain" in Install — accepted by the owner (P2).
* ⚖️ **Live-docs changes (F1–F8 rename; list in
  [wizard-etapas-instalacion §7–§8](../backlog/wizard-etapas-instalacion.md)):**
  `specs/spec-installer-wizard.md`, `docs/APPFLOW.md`,
  `docs/backlog/wizard-cli-flujo-consola.md`, tables of `docs/PRD.md`/`TRD.md`/`WORKFLOW.md` and
  `README.md` move to stages in the same wave; **frozen historicals** (record in [CHANGELOG.md](../../CHANGELOG.md), snapshot,
  "Before" columns, Accepted ADRs) are **not rewritten**. In code: `domain/phase.rs` (F1–F8 →
  stages), retirement of `application/embedder_gc.rs` (D-019) and mapping of the legacy `.install-state`
  state (b10) to the new stages (TD-85). ADR-022's verification grep assert
  (§"No remnants of the old mechanism") is **rewritten** by [ADR-024](adr-024-update-backup-merge.md):
  `tepochcalli-backup` allowed in the update path; `journal`/`.bak` remain vetoed.

## 7. Implementation/Verification

Evidence `declared`; it becomes `measured` with the code wave:

* **Verifiable order:** an Install run with `--skip-model` leaves `MODEL_DIR` untouched and
  I4/I5 executed; with a model, I2 writes exactly `<MODEL_DIR>/<slug>@<sha>/` and the final `I5`
  produces `index-meta.json` with a 40-hex `revision`.
* **`MODEL_DIR`:** an `environment.MODEL_DIR` with `..` ⇒ `VALIDATION_ERROR` before the first
  write; one pointing outside `.tepochcalli/` but inside the vault ⇒ `rag_status` lists the
  warning in `config.problems` and the operation continues; deleting `opencode.json` ⇒ default fallback +
  DEBUG line, zero failure.
* **Download:** with no network, `--dry-run` fails ⇒ the bar shows status with no `%`; SIGINT in I2 kills the
  child group (killpg), purges the partial and keeps the previous complete one.
* **Accumulation:** after Change Embedder to a new SHA, the old directory stays in `MODEL_DIR`
  (`embedder_gc` grep empty in `crates/`).
* **Cancelled Remove:** the menu offers "Finish removal"; zero restore promises in Remove's V-18.

## 8. Related Decisions

* [ADR-024](adr-024-update-backup-merge.md) — sister of the same order: U1 backup, I1 merge,
  3-managed scope; rewrites ADR-022's verification grep.
* [ADR-020](adr-020-catalogo-embedders-sin-default.md) — §4.3/§4.6 replaced in the download **vehicle**;
  no default, SHA-pinned, globs, honest `%` and gate intact.
* [ADR-008](adr-008-transparencia-hardware-cambio-modelo.md) — D8.4 §5 (auto-GC) replaced;
  D8.1–D8.3 in force.
* [ADR-016](adr-016-resiliencia-offline-y-rollback.md) / [ADR-022](adr-022-instalacion-staging-atomico.md) —
  R-offline-1/2/4 intact; R-offline-3 receives §4.6's written exception; staging remains the
  publication mechanism.
* [ADR-019](adr-019-asistente-cli-consola.md) — console interface, SIGINT/exit 41 and English interface
  endorsed; its F1–F8 references are relabeled.
* [ADR-021](adr-021-config-tepochcalli-toml.md) — the TOML gains no `MODEL_DIR`; it remains runtime
  config.
* [ADR-015](adr-015-dispositivo-inferencia-wizard.md) / [ADR-017](adr-017-instalacion-filesystem-agnostica.md) —
  explicit `device` (CPU/CUDA in V-08/V-10/V-14, implementation gap not contract gap) and `uv` from
  `state_dir()` intact.

## Amendment 2026-12-21 (beta.24 cycle) — partial supersession

Owner authorization 2026-12-21: partially outdated Accepted ADRs may be edited; original text above remains intact.

* **Superseded (pin only):** §4.4's `huggingface_hub==1.33.0` pin → [ADR-029](adr-029-refresco-pins-beta20.md) (constrained to 2.x via transformers 5; the HF CLI pin in `hf_cli.rs` follows).
* **Remains in force:** per-operation stages I/U/C/D/R, canonical `MODEL_DIR` in `opencode.json` `environment`, and download via the HuggingFace CLI (`uvx hf download`).

## Amendment 2026-12-29 — V-11 installed-snapshot pick in Change (Phase 6.15 S3)

**Status: amendment (owner seals 2026-12-29; S3b/S3c implement it — this text does not claim they have landed)** — append-only over §4.2/C1–C3; the I/U/C/D/R stages, canonical `MODEL_DIR` and the HF CLI download for a typed ID are intact.

* **C2:** a V-11 pick of an installed materialized snapshot (`<hf-id> @ <sha7> (<weight>) [(active)]`, plus "Type a new HuggingFace ID" and "Cancel") skips the `hf download` child and the HEAD re-pin entirely — the row's sha is reused verbatim, no download, no network. A typed ID keeps C2 as written. **NO_DEFAULT** stays: no row is preselected.
* **C3:** `[embedding]` is rewritten preserving unknown keys verbatim (`precision`, an existing `trust_remote_code`), exactly as `[chunking]`/`[extraction]` are preserved.
* **Display honesty (V-10/hardware block):** a snapshot's displayed weight is the [ADR-036](adr-036-retune-vram-precision-fp16.md) preferred-format weight, labelled "Weights"; a persisted `cuda*` with no NVIDIA GPU detected is annotated unavailable ("unavailable: no NVIDIA GPU detected"), display only; `gpu_probe` distinguishes "tool absent" from "probe failed".

## Amendment 2026-12-29 (post-close review) — C3 known keys and display honesty

**Status: amendment (Phase 6.15 post-close review, 2026-12-29)** — append-only over the amendment above; commits `d1657f0` and `4b69d11`.

* **C3:** the unknown keys preserved verbatim are those the wizard does not manage; the managed set is one base list (`provider`, `model`, `revision`, `device`, `api_key`, `api_base`, `last_probe_dims`, `last_probe_latency_ms`) plus per-destination keys — an API destination also drops `env_name_api_key`, `api_version`, `trust_remote_code` (same-provider API→API Change included, so no stale `env_name_api_key` shadows the fresh `api_key`); a local destination also drops `api_version`, `env_name_api_key` and `trust_remote_code` only with fresh consent (preserved otherwise); cross-provider drops stay as before.
* **Display honesty:** the `cuda*` unavailable note is emitted only when no probed GPU backs the device (probed NVIDIA/CUDA or AMD/ROCm — ROCm persists `device = "cuda"`, ADR-028 — yields no note); with no GPU probed, `ToolAbsent` keeps "unavailable: no NVIDIA GPU detected" and `Failed` reports the GPU-probe-failed text (as in the hardware block), never "no NVIDIA GPU detected". Display only, nothing persisted.

## Amendment 2026-12-30 (status) — the 2026-12-29 amendments above have landed

**Status: note only** — implemented in Phase 6.15 (`340534c`, `d1657f0`, `4b69d11`); the "does not claim they have landed" wording is superseded. No decision changed.

---
*Format: [adr-template.md](adr-template.md) (MADR v4.0 + Nygard).*
