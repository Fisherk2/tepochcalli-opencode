# Wizard — per-operation stage order (owner request 2026-12-07)

> Index and sources: [docs/BACKLOG.md](../BACKLOG.md) · normative views:
> [wizard-cli-vistas.md](wizard-cli-vistas.md) · console flow:
> [wizard-cli-flujo-consola.md](wizard-cli-flujo-consola.md) ·
> [spec-installer-wizard.md](../../specs/spec-installer-wizard.md) · ADR-019/020/021/022.
> Status of the record: **in progress** — open questions until the owner answers the
> questionnaire (§5). The UI/UX (V-01…V-19) does NOT change; what changes is the **internal mechanics** of the
> operation screens V-06/V-09/V-13/V-15/V-16 and the installation contract.

## 1. Owner request (2026-12-07)

```text
We will change the installation dynamics again, this time, I want to establish the order of
installation, update or uninstallation (We will not change what we established in the UI/UX,
the APPFLOW will remain the same), that is, in the part in V-15, V-13, V-09, V-06 and V-16 which are
the most critical parts of the CLI wizard and which require rollback when an error occurs or it is cancelled.

I want to divide it into stages, and they will remain in this order depending on the instruction selected
in the main menu:

🔵 Install (V-15 -> V-19 -> V-15)
1. Copy all the content of obsidian-workspace/ (The payload) to the target directory. In case
   of there being content in the target directory, only overwrite the files of
   .tepochcalli/, .opencode/ and opencode.json, if there are existing directories or files that
   coincide with the payload, you should only merge, do not overwrite or modify the original materials
   of the target directory, this in order for the installation to be clean and atomic
   (https://github.com/Fisherk2/codice-opencode/blob/main/docs/adr/adr-003-atomic-staging.md) and
   only the important changes are made. Duration, less than 1 minute
2. Download the model in the destination directory established in the MODEL_DIR environment variable of
   opencode.json (By default, we will establish it in .tepochcalli/model), you must use the
   huggingface CLI to download it in that directory. Variable duration depending on the weight of the
   model, if it weighs 1 gb, it must last less than 10 minutes
3. Create and configure .tepochcalli/tepochcalli.toml (see tepochcalli.toml.example) with the model
   and execution type selected by the user. Duration, less than 10 seconds
4. Go through screen V-19, if the user confirms, you must generate the .venv. Duration, less than 30
   seconds
5. Install the dependencies (V-15) in the .venv, stages 4 and 5 is in short the setup of
   tepochcalli. Duration, less than 6 minutes.
Finish with a summary (V-17) of all the changes and decisions made.

🟣 Change Embedder - change model (V-13)
1. List all the installed models, if the model exists in MODEL_DIR of opencode.json, add
   a badge in the UI that says (update), in case it does not exist, it must be (install).
   Duration, less than 3 seconds
2. Download (or update) the model in the destination directory established in the MODEL_DIR environment variable
   of opencode.json, if the model the user entered is already installed in MODEL_DIR,
   simply update it to the most recent commit, you must use the huggingface CLI.
3. Modify .tepochcalli/tepochcalli.toml with the selected model and execution type.
   Duration, less than 10 seconds
Finish with summary (V-17) listing all the models installed in MODEL_DIR (name, directory
and weight in GB). It is preferable to accumulate models instead of deleting the previous one: to return to a
model it would suffice to modify tepochcalli.toml or select Change Embedder again.

🟣 Change Embedder - delete model (V-09)
1. List all the installed models, the target model carries badge (delete). Duration < 3 s
2. Delete the active model established in tepochcalli.toml and stored in MODEL_DIR.
3. Modify .tepochcalli/tepochcalli.toml leaving the affected variables empty (if the active
   model was API: delete api_key and model/provider ID).
Finish with summary (V-17): name the deleted model and its location, list the models that
remain in MODEL_DIR, and suggest returning to Change Embedder or installing manually (there is no active
model).

🟢 Update (V-06 -> V-19 -> V-06)
1. Back up tepochcalli.toml and opencode.json at the root of the vault. < 10 s
2. If tepochcalli.toml and/or opencode.json had changes with respect to the previous version,
   overwrite them; reflect it in the summary. < 30 s
3. Copy and overwrite only the files of .tepochcalli/, .opencode/ and opencode.json; the
   rest of the target directory remains intact. Do NOT delete or overwrite the original MODEL_DIR
   (keep the user's models). < 1 min
4. Go through screen V-19; if confirmed, update the .venv. < 30 s
5. Update the dependencies of the .venv (setup). < 5 min
Finish with summary (V-17) warning that the previous configurations were overwritten and
backed up in [backup directory]/.

🔴 Remove (V-16)
1. List all the installed models, those of MODEL_DIR with badge (delete). < 3 s
2. Delete .opencode/ and opencode.json. < 10 s
3. Delete MODEL_DIR and its content (1 GB < 2 min).
4. Delete .tepochcalli/ and all its content. < 5 min
Finish with summary (V-17).

Additional notes:
- Follow the views established in docs/backlog/wizard-cli-vistas.md, do not invent or delete
  elements, that is the definitive flow of the CLI wizard.
- Complementing the previous point, correct all the views to respect those
  UI/UX decisions.
- Add CUDA in the choice of model execution, because we only have CPU.
- Verbose logs for debugging, both of the .log and in the installer: exact messages of what is
  being done, only for beta versions (the betas will be debug mode; release logs
  cleaner). Propose something similar to Log4J (https://en.wikipedia.org/wiki/Log4j) but in Rust: a
  debug trail like syslog implemented in the CLI to know what the installer does in each phase.
- Delete that F1, F2, etc.; use more standardized naming for installation, the
  proposed stages.
- In opencode.json (MCP configuration) establish the directory where the embedded models
  will be hosted; add a section in README.md with a manual RAG tutorial (download and install the
  model in the established directory using the official huggingface CLI, fill in
  tepochcalli.toml, recommendations, step by step).
```

## 2. Normative context in force upon receiving the request

- Current installation phases: **F1–F8** (spec-installer-wizard §Phases; order F3 payload → F4 uv →
  F5 venv → F6 embedder/download → F7 `index-meta.json` → F8 MCP merge + verification).
- [ADR-020](../adr/adr-020-catalogo-embedders-sin-default.md) §4.6: download with
  `huggingface_hub` 1.33.0 **in-process** (no `hf` subprocess), no cross-process resume,
  `%` from `dry_run=True`. The request (use the **HuggingFace CLI**) **reverses** that
  mechanism: the download becomes an `hf download` child and occurs **before** the venv exists
  (new stage 2), when today `snapshot_download` runs with the flow's Python.
- [ADR-022](../adr/adr-022-instalacion-staging-atomico.md): atomic staging **with no journal or
  backup**. The request **reintroduces an explicit backup** in Update (stage 1: copy of
  `tepochcalli.toml` and `opencode.json` to the vault root). It requires an amendment/ADR that partially deprecates it.
- Current Update (H7/§Amendment 2026-12-04): overwrites `.opencode/`, `.tepochcalli/`, `.gitignore`,
  `opencode.json` and `AGENTS.md`; the request limits Update to the three managed entries and leaves the rest
  intact — **retires AGENTS.md and .gitignore from the scope of Update**.
- D8.4/ADR-008 swap: when changing model, the old model is **auto-GC'd** after success
  (`--keep-previous` disables it) and re-index is part of the swap. The request **accumulates
  models** (no GC) and ends the model change at the TOML write (V-17).
- Model location: code and ADRs use `.tepochcalli/models/` (plural: `embedder_gate.rs:335`,
  `update.rs:36`, `home.rs`, `menu.rs`); the owner's uncommitted **opencode.json** fixed
  `"MODEL_DIR": ".tepochcalli/model"` (singular) and neither `mcp/` nor `flow/` **read** `MODEL_DIR` today
  (grep = 0 hits). The request makes `MODEL_DIR` the source of truth read by wizard, MCP and
  flow.
- `wizard-cli-vistas.md` (2026-12-07, uncommitted) already fixes V-19 “Dependency management” and the
  Install graph `V-14 → V-11/12 → V-05 → V-15 → V-19 → V-15 → V-17` and Update
  `V-05 → V-06 → V-19 → V-06 → V-17` — it matches the request.
- CUDA: ADR-015/019/020 and the views already contemplate CPU/CUDA (`cuda:N`); the gap the owner reports
  (“we only have CPU”) is one of implementation/verification, not of written contract.
- Logging today: incremental `state_dir()/install-<pid>.log` (b10, commit `7a98d14`) + milestones per
  subphase; no syslog-style levels and no logging crate (tracing/env_logger absent from
  `Cargo.toml`).
- The F1–F8 / H5–H11 nomenclature lives in APPFLOW (V table with F column), spec-installer-wizard,
  PRD/TRD/TECH_DEBT/WORKFLOW and README; frozen historical items (snapshot, “Before”
  columns) are **not rewritten** (repo rule).

## 3. Options and researched resources

- **Atomicity**: [Codice ADR-003 — atomic staging](https://github.com/Fisherk2/codice-opencode/blob/main/docs/adr/adr-003-atomic-staging.md)
  (cited by the owner; already materialized locally as ADR-022).
- **HF CLI**: `huggingface_hub` **v1.33.0** (pinned version) —
  <https://raw.githubusercontent.com/huggingface/huggingface_hub/v1.33.0/src/huggingface_hub/cli/download.py>
  (read 2026-12-07): `hf download <repo_id> [--revision <sha>] [--include/--exclude <glob>]
  [--local-dir <dir>] [--dry-run] [--force-download]`; snapshot mode uses `snapshot_download`
  internally, `--dry-run` prints files and total size (compatible with R-018/R-020) and
  `--local-dir` allows the `<MODEL_DIR>/<slug>@<sha>/` layout. Proposed invocation path:
  `uvx --from "huggingface_hub[cli]==1.33.0" hf download …` executed from `state_dir()`
  (ADR-017) — `uv/uvx` is a host prerequisite through the `uvx tepochcalli` channel itself (ADR-004/014),
  so it works **before** creating the vault venv.
- **Log4j→Rust**: the requested pattern (TRACE/DEBUG/INFO/WARN/ERROR levels, console+file appenders,
  filtering by environment) is what the `tracing` + `tracing-subscriber` stack covers in Rust
  (`EnvFilter`, stderr and file layers). **New dependencies → require the owner's approval**
  (SPEC.md §Boundaries). Conceptual citation: <https://en.wikipedia.org/wiki/Log4j> (owner's paste).
  The exact APIs will be verified with Context7/docs before the Accepted spec.
- **Discarded alternative (ponytail)**: reorder the model download after the venv to
  keep using in-process `snapshot_download`: it contradicts the explicit instruction “use the
  HuggingFace CLI” and would mix two download mechanisms.

## 4. Proposed changes to the artifacts (confirmed by the owner; FTR Accepted 2026-12-07)

1. `docs/backlog/wizard-cli-flujo-consola.md` — cross-cutting rules + new US-V19 + graph with
   V-19 (aligned to views) + **per-operation stages** (standard English nomenclature, no
   F1–F8).
2. `docs/APPFLOW.md` — target journey: replace the F1–F8 column/anchors with per-operation stages;
   V-06/V-15/V-13/V-09/V-16 tables with their stages, target durations and rollback.
3. `specs/spec-installer-wizard.md` — **Amendment 2026-12-07**: stages I1–I5 (Install),
   C1–C3 (Change), U1–U5 (Update), R1–R4 (Remove) instead of the F1–F8 order for the CLI flow;
   merge vs overwrite; V-19 as the venv gate; Update backup; beta/release leveled log.
4. `specs/spec-mcp-server.md` + `specs/spec-vault-structure.md` + `specs/spec-embeddings.md` —
   `MODEL_DIR` as the canonical variable of the contract (read by wizard + MCP + flow; single default);
   model accumulation in `MODEL_DIR`; layout `<MODEL_DIR>/<slug>@<sha>/`.
5. `docs/adr/` — ADR-023 (stages and `MODEL_DIR`: replaces the in-process download of ADR-020 §4.6 and
   fixes the order), ADR-024 or amendment (verbose beta/release log — if the owner authorizes deps);
   amendment to ADR-022 (explicit Update backup with no journal reintroduced).
6. `README.md` — “Manual RAG setup” section: step-by-step tutorial with the `hf download` CLI +
   `tepochcalli.toml` + `MODEL_DIR` in `opencode.json` (authorized by the owner in the request).
7. [CHANGELOG.md](../../CHANGELOG.md) — record of this request and of the decisions upon confirmation.

## 5. Questions to the owner and answers

| # | Question | Answer (owner, 2026-12-07) |
| --- | --- | --- |
| Q1 | Default of `MODEL_DIR`: `.tepochcalli/models` (plural, the one used by all the code and the ADRs today) or `.tepochcalli/model` (singular, as you wrote it in the uncommitted `opencode.json`)? | **plural `.tepochcalli/models`**; the payload's `opencode.json` (singular, uncommitted) is corrected as an implementation task, not a documentation one |
| Q2 | Is the “in-process” download of ADR-020 §4.6 formally retired in favor of the `hf download` CLI as a subprocess (`uvx --from huggingface_hub[cli]==1.33.0` from `state_dir()`), keeping SHA-pinned, heavy-format exclusions and `%` from the dry-run? | **Yes, CLI via `uvx`**; SHA-pinned, exclusion globs (`onnx`/`tf`/`pytorch`/`openvino`), total from `--dry-run` and zero cross-process resume are kept |
| Q3 | Install merge rule: are `.tepochcalli/` and `.opencode/` overwritten by atomic entry, is `opencode.json` **merged** keeping the user's keys outside `mcp.servers.tepochcalli-rag`, and is nothing else touched? | **The 3 with conservative merge**; `AGENTS.md`, `LICENSE`, `.gitignore`, `00-resources/` and `.obsidian/` are never overwritten (created only if absent) |
| Q4 | Update backup: concrete name and location (proposal `.tepochcalli-backup-<UTC>/` at the vault root, already covered by the payload's deny rules) and do you confirm that Update **stops touching** `AGENTS.md` and `.gitignore`? | **Yes**: `.tepochcalli-backup-<UTC>/` with `tepochcalli.toml` + `opencode.json`; Update scope = only the 3 managed entries; replacement amendment to ADR-022 only for this path (Install/Remove remain with no backup) |
| Q5 | Change Embedder (change model): does the wizard only **warn** in V-17 that the index remains stale until `index_refresh` (aligned with b10 “indexing is the MCP's job”), with no re-index inside the wizard? | **Warning in V-17 only**; the D8.4 §5 swap auto-GC is retired: models accumulate; deletion only via Delete/Remove |
| Q6 | Do you authorize the new Rust logging dependencies (`tracing` + `tracing-subscriber`) with TRACE…ERROR levels, file in `state_dir()` + on-screen trail, beta⇒automatic debug / release⇒clean, override by environment variable? | **Authorized** (explicit owner approval 2026-12-07) |
| Q7 | Do you confirm that `wizard-cli-vistas.md` (with V-19) is the visual norm, that we delete the owner's 2026-12-01 snapshot (today deleted uncommitted) and that `wizard-cli-flujo-consola.md` + APPFLOW are corrected to reflect the views without inventing or deleting elements? | **Yes**: views = definitive norm (committed); the snapshot dies and its reference is retired from the BACKLOG index; console flow and APPFLOW are aligned |

## 6. Recorded decisions (accepted by the owner on 2026-12-07)

- **D-014 (via ADR-023) — Per-operation stages:** the live contract moves to stages with standard
  English nomenclature per operation — Install: `Stage 1 · Copy workspace` → `Stage 2 · Download
  model` → `Stage 3 · Write config` → `Stage 4 · Create venv` (V-19) → `Stage 5 · Install
  dependencies`; Change Embedder: `Stage 1 · List models` (badge `update`/`install`) → `Stage 2 ·
  Download model` → `Stage 3 · Write config`; Delete model: `Stage 1 · List models` (badge
  `delete`) → `Stage 2 · Delete model` → `Stage 3 · Clear config`; Update: `Stage 1 · Backup
  configs` → `Stage 2 · Refresh managed config` → `Stage 3 · Copy payload` → `Stage 4 · Update
  venv` (V-19) → `Stage 5 · Update dependencies`; Remove: `Stage 1 · List models` → `Stage 2 ·
  Remove harness` → `Stage 3 · Remove models` → `Stage 4 · Remove runtime`. Retirement of F1–F8 /
  H5–H11 in live docs (frozen historical items intact). Relocation fixed by the Phase 1
  analysis (P1–P6): preflight/prereqs = unnumbered preamble; `mcp.servers` merge = I1 (defines
  `MODEL_DIR` before I2); pinned `uv` = sub-step of I4; `test-embed` gate + `index-meta.json`
  (gaining a `revision` field) + structural verification = end of I5; I3 writes only
  `tepochcalli.toml`. Cancellation in I4/I5 or “No” at V-19 **keeps the complete snapshot** of the
  model (express exception to R-offline-3); `--non-interactive` accepts V-19 implicitly with
  WARN.
- **D-015 (via ADR-023) — Canonical `MODEL_DIR`:** variable of the
  `mcp.servers["tepochcalli-rag"].environment` block of `opencode.json`; default `.tepochcalli/models`
  (plural); read by wizard, MCP and flow; snapshot layout `<MODEL_DIR>/<slug>@<sha>/`; models
  **accumulative** (no auto-GC on change; `Delete model` and Remove are the only deletion
  paths); Update **never** touches `MODEL_DIR`.
- **D-016 (via ADR-023; replaces ADR-020 §4.6) — Download via the HF CLI:** subprocess
  `uvx --from "huggingface_hub==1.33.0" hf download <id> --revision <sha> --exclude <globs>
  --local-dir <MODEL_DIR>/<slug>@<sha>` executed from `state_dir()` (ADR-017); the child's stderr
  tqdm feeds the bar (b9 pattern); `%` with total from `--dry-run` (R-018/R-020 intact; the
  `--dry-run` throws `DryRunError` with no network ⇒ no network, no %, consistent with R-offline-1); no
  cross-process resume; `test-embed` gate and `trust_remote_code` with no semantic change.
  *(Erratum 2026-12-07, source v1.33.0: the `[cli]` extra does not exist — the form with the extra was
  invalid; `click>=8.4.2` is a core dependency. Also corrected in §3.)*
- **D-017 (via ADR-024; partial replacement of ADR-022) — Update backup + Install merge:** Update
  creates `.tepochcalli-backup-<UTC>/` (vault root) with `tepochcalli.toml` + `opencode.json` before
  overwriting them; scope of 3 managed entries; `MODEL_DIR` preserved; Install = per-entry overwrite of
  `.tepochcalli/`/`.opencode/` + `opencode.json` merge + no-touch of the rest; Install/Remove with no
  own backup (atomic staging intact).
- **D-018 (spec, authorized deps; no ADR — internal observability) — Syslog-style leveled
  log:** `tracing` + `tracing-subscriber` (EnvFilter) with two layers: file in
  `state_dir()/tepochcalli/` (replaces/extends b10's `install-<pid>.log`) and visible trail
  `[HH:MM:SS.mmm LEVEL stage] message` in the operation views (V-06/V-09/V-13/V-15/V-16 +
  V-18); default by version: `*beta*` ⇒ DEBUG, stable ⇒ WARN/INFO; `RUST_LOG` or
  `TEPOCHCALLI_LOG` override; mandatory redaction of secrets (`hf_…`, `sk-…`) from the file and the trail.
- **D-019 (docs) — Re-index remains the harness's job:** the model change ends at the TOML;
  V-17 warns “stale index until `index_refresh`”; the D8.4 swap's `--keep-previous` stops being
  needed (accumulation is the default).
- **D-020 (docs) — Normative views:** `docs/backlog/wizard-cli-vistas.md` (V-01…V-19) governs the
  UI; `wizard-cli-flujo-consola.md` (US-V + graph + cross-cutting rules) and `docs/APPFLOW.md`
  (target journey v2, V tables) are corrected to it; the 2026-12-01 snapshot is deleted.
- **CUDA:** no new decision — ADR-015/019/020 already contracted it; implementation gap reported
  by the owner (today only CPU visible): the implementation wave ensures CPU/CUDA/`cuda:N` in
  V-08/V-10/V-14 and in the TOML `device`.
- **Target durations (NFR `declarado`, not SLA):** payload <1 min; model <10 min per GB; config
  <10 s; venv <30 s; deps <6 min (install) / <5 min (update); listings <3 s; model removal 1 GB
  <2 min and runtime <5 min.

> **Erratum 2026-12-07 (post-analysis, source `huggingface_hub` v1.33.0 read):** the
> `huggingface_hub[cli]` extra does not exist in that version (`setup.py: extras = {}` with no `cli`; `click` is a
> core dependency). The canonical form of the download is
> `uvx --from "huggingface_hub==1.33.0" hf download …` — it corrects Q2 and §3 above. Also verified:
> with `--local-dir` nothing touches the global cache and a `.cache/huggingface/` bookkeeping remains **inside**
> each snapshot (keep: it enables the offline no-op re-download,
> `file_download.py:1342-1360`); `--dry-run` fails with no network (`DryRunError`), so the `%` requires
> connectivity (consistent with R-offline-1); the HEAD SHA is queried with
> `hf models info <id> --format json` (there are no `hf repo info`/`hf rev-parse`).

## 7. Phase 1 — analysts' findings and points of tension

Fan-out analysis 2026-12-07: `software-architect` (F1–F8→stages relocation, risks, ADR map),
`cli-developer` (UI nomenclature, V-19, verified `tracing` architecture: `tracing 0.1.44`,
`tracing-subscriber 0.3.23`, `tracing-appender 0.2.5`; discarded `LocalTime` because of
`unsound_local_offset` — own UTC timer), `python-pro` (`MODEL_DIR` contract + `hf download
--local-dir` + README tutorial — pending dump).

**Canonical relocation adopted from the architect** (refines D-014): preflight/prereqs and destination remain
as an **unnumbered preamble** before V-05; the F8 `mcp.servers` merge lives inside **I1** (so that
`MODEL_DIR` exists before I2); the F4 `uv` bootstrap = sub-step of **I4**; `test-embed` gate +
`index-meta.json` + structural verification = **end of I5** (the gate requires `sentence-transformers`
from the venv: it is the only legal reinterpretation of the owner's order); I2 uses the **host's `uvx`**
(channel prerequisite), not the pinned `uv`; Update U2 = refresh of managed TOML keys
(the payload does not carry the real TOML, only `.example`).

Points requiring owner confirmation (merged from both analyses):

| # | Tension | Options |
| --- | --- | --- |
| P1 | Install over existing files in `.tepochcalli/`/`.opencode/`: does the payload win (per-entry overwrite, tree union) or the user (skip)? Q3 (“conservative merge”) vs D-017 (“per-entry overwrite”) | A) Tree union: payload files overwrite; user extras (own skills, `models/`, `db/`) survive; `opencode.json` key-by-key merge. B) Skip-if-exists on the 3 |
| P2 | Cancellation/error in I4–I5 (or “No” at V-19): does V-18 **keep** the complete model snapshot of this run (“Kept: reused on next install”, consistent with D-015 accumulation and network saving) or **delete** it (literal R-offline-3: byte-identical workspace, “no remnants”)? | A) Keep the complete snapshot, purge only partials, and declare it a written exception in ADR-023. B) Delete everything (strict) |
| P3 | `--non-interactive` vs V-19: is `--confirm` mandatory to accept the gate (without it, typed usage failure before the first write — existing pattern) or is Yes implicit with `--non-interactive`? | A) `--confirm` required (twin in update). B) Implicit Yes |
| P4 | U2 semantics: confirm managed TOML refresh keeping `[embedding]`/`api_key` + new `.example` if it changed, with U1 backup | A) Yes. B) Other (describe) |
| P5 | Orphan `.gitignore`: U3 no longer touches it and the payload template does not ignore `.tepochcalli-staging/` or `.tepochcalli-backup-*` — old vaults would accumulate git junk | A) Fix template + single 2-line merge exception in Update. B) Fix only the template (old vaults live with it). C) V-17 informs the user |
| P6 | Confirmed defensible Remove R2→R3→R4 order (avoids broken config); the V-18 promise in Remove must be rewritten: there is no restore, cancellation leaves staging and the menu offers “finish Remove” | A) Yes, fix it in the spec. B) Adjust order |

**Owner answers (2026-12-07, question tool):** P1=**union with the payload winning on conflict** (user extras in `.tepochcalli/`/`.opencode/` survive; `opencode.json` key-by-key merge; nothing else is touched). P2=**keep the complete model snapshot** on cancellation of I4/I5 or “No” at V-19 (only partials are purged; express exception to R-offline-3 written in ADR-023). P3=**implicit yes + WARN** under `--non-interactive` (does not break CI; `--skip-model` only skips the embedder branch). P4=**managed refresh**: U2 keeps the user's TOML `[embedding]`/`api_key` and updates `tepochcalli.toml.example` if it changed, all backed up beforehand in `.tepochcalli-backup-<UTC>/`. P5=**template + 2-line exception** (Update adds `.tepochcalli-staging*/` and `.tepochcalli-backup-*/` to `.gitignore` only if missing; the payload also gains the `edit` deny rule `*.tepochcalli-staging*` as an implementation task). P6=**owner's I1…R4 order with honest V-18 semantics in Remove** (no restore; the menu detects partial state and offers “Finish removal”). Tacitly accepted with the merged report: **`index-meta.json` will record `revision`** (mismatch by name+SHA, not only by name).

## 8. Writing map (Phase 2 draft, after confirming §7)

- `docs/adr/adr-023-instalacion-por-etapas.md` (new): I/U/C/D/R stages + canonical `MODEL_DIR` +
  `uvx hf download` download (replaces ADR-020 §4.6) + accumulation with no GC (replaces ADR-008 D8.4
  §5) + V-19 gate + resolution of P1–P3; pointer amendments to ADR-008/016/019/020.
- `docs/adr/adr-024-update-backup-alcance.md` (new): `.tepochcalli-backup-<UTC>/` backup in
  Update + scope of 3 managed entries + Install merge (partial replacement of ADR-022; rewrites its
  verification grep); pointer amendment to ADR-022.
- `specs/spec-installer-wizard.md`: Amendment 2026-12-07 + **split required by threshold** (589
  lines >500): move old §Amendments to `specs/spec-installer-historial.md` or create
  `specs/spec-installer-etapas.md` with the new contract; re-index links.
- `specs/spec-mcp-server.md` + `specs/spec-embeddings.md` + `specs/spec-vault-structure.md`:
  `MODEL_DIR` amendments, `<slug>@<sha>` layout, accumulation, gitignore (P5).
- `docs/backlog/wizard-cli-flujo-consola.md`: US-V19, cross-cutting rules (CLI download,
  per-operation stages), graph = normative views; `docs/APPFLOW.md`: target journey v2 +
  journey (f) rewritten with stages and no F1–F8.
- Record in [CHANGELOG.md](../../CHANGELOG.md) + `docs/backlog/decisiones.md` rows D-014…D-020.
- `README.md`: new “Manual RAG setup” section (`hf download` + TOML + `MODEL_DIR` tutorial) —
  owner authorization in the request.
- Leveled log (D-018): contract in `spec-installer-wizard` §Amendment (no ADR); crates and
  line format per the `cli-developer` analysis.

## 9. FTR (2026-12-07)

- The owner granted the gate: [ADR-023](../adr/adr-023-instalacion-por-etapas.md) and
  [ADR-024](../adr/adr-024-update-backup-merge.md) **Accepted 2026-12-07**, together with the 5
  spec amendments (installer, mcp, embeddings, vault, rag) and the pointers of
  ADR-008/016/019/020/022. D-014…D-020 ratified (`docs/backlog/decisiones.md`). WORKFLOW §Phase 6.13 is **enabled** (7 slices S1–S7,
  target `0.1.0-beta.11`); zero code in this cycle — TD-83/84/85 remain pending execution.
