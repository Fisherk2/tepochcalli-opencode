# ADR-020: Embedder catalog with no default model — the contract does not know the model

* **Status:** Accepted 2026-12-01 — the owner granted the FTR on 2026-12-01; decision 2
  (`custom_code`/`trust_remote_code`, including the typed blocking under `--non-interactive`) is
  **endorsed** (pattern: ADR-014/015 were born *Proposed* on 2026-11-18 and became *Accepted* on
  2026-11-19)
* **Date:** 2026-12-01
* **Decision Makers:** Fisherk2 (owner; screens V-10…V-13 and order of 2026-12-01 to remove the
  default); Architect (drafting)
* **Consulted:** `obsidian-workspace/.tepochcalli/.venv/…/huggingface_hub` **1.33.0** read in the
  installed source (2026-12-01): `file_download.py:2003,2042-2045,317-321,343,377-378,441-445,488-493,182-205` ·
  `_snapshot_download.py:262-279` · `errors.py:486` · `constants.py:169,341` ·
  [ADR-006](deprecated/adr-006-minilm-multilingue-default.md) §4 · [ADR-007](adr-007-seleccion-embedder-instalacion.md)
  D7.1 · [ADR-016](adr-016-resiliencia-offline-y-rollback.md) §2.2/§2.3 ·
  [ADR-011](adr-011-politica-dependencias-dos-librerias.md) §4.5 (a single embedder)
* **Informed:** wizard author (Rust), flow maintainer (`tepochcalli_flow.model_store`), QA,
  authors of docs/BACKLOG.md §4 (re-numbering D-011/D-012/D-013)
* **Traceability:** [spec-embeddings](../../specs/spec-embeddings.md) §Amendment 2026-12-01 ·
  [spec-installer-wizard](../../specs/spec-installer-wizard.md) §Amendment 2026-12-01 ·
  [ADR-019](adr-019-asistente-cli-consola.md) (sister: who paints progress) ·
  [ADR-021](adr-021-config-tepochcalli-toml.md) (sister: where `revision`/`api_key` live)

> **Scope note:** this ADR **REPLACES the preselected default model** of
> [ADR-006](deprecated/adr-006-minilm-multilingue-default.md) §4 (the choice of `paraphrase-multilingual-MiniLM-L12-v2`
> as the system default) and the **D7.1** of
> [ADR-007](adr-007-seleccion-embedder-instalacion.md) §4.1 ("Embedding provider menu with a preselected
> default"; reminder: ADR-007 already replaced in its day only ADR-006 §4.1). ADR-006 and ADR-007
> stay **byte-identical** (Accepted ADRs are not re-edited): MiniLM remains a **catalog row**, not the
> contract's default. Administrative consequence: **forces re-numbering D-006 and D7.1** in
> docs/BACKLOG.md §4, which another agent writes with the agreed vocabulary `D-011`/`D-012`/`D-013`.
> It also **refutes a claim of the current code** (§4.6) without rewriting
> [ADR-016](adr-016-resiliencia-offline-y-rollback.md).

## 1. Context and Problem Statement

The wizard and flow contract **hardcode the model**: `presets.toml:9-10` fixes `size_mb`/`disk_mb`,
`config/presets.toml` pins a `revision` and output 1 of the D7.1 menu is preselected. With that,
the numbers the user sees are `declarado` by a maintainer, not `medido` by the machine, and the
catalog rules over the HuggingFace repo reality.

When preparing the target flow V-10…V-13 it was verified against the pinned source
(`huggingface_hub` **1.33.0**, transitive via `uv.lock:1071-1073`, **not declared** in the
vault's `pyproject.toml`) that three taken-for-granted things are not so:

1. **There is no cross-process resumption.** The partial file is named
   `<stem>.<nonce-uuid>.incomplete` (`file_download.py:2003`) —the nonce is unique per run— and the
   `finally` deletes it: *"On failure, do not keep a partial file around: it could not be reused anyway
   since the temporary name is unique to this download"* (`file_download.py:2042-2045`). Within a single
   run there is a retry with a `Range:` header up to 5 times
   (`file_download.py:343,377-378,467-483`). `resume_download` and `local_dir_use_symlinks` **do not exist**
   in 1.33.0.
2. **The percentage total may not exist.** If `Content-Encoding ≠ identity` the uncompressed size is
   unknown and the library returns `None` (`file_download.py:317-321`): a bar with
   `total=None` cannot print an honest percentage.
3. **Post-download verification is by size, not re-hash** (`file_download.py:441-445,488-493`);
   strong integrity comes from Xet (content-addressable), not from `huggingface_hub`.

Missing besides is a definition of "default": the V-11/V-12 mockups ask the user for an **ID** (from HF or from the
API provider), so preselecting MiniLM contradicts the canonical screen.

## 2. Decision Drivers

* **The contract does not know the model:** no number, neither the progress denominator, nor the file prefilter,
  nor the disk bound may come from a catalog literal.
* **Reproducibility:** `revision` ALWAYS a 40-hex commit SHA. With a SHA, and already cached, the library
  **does no network** (`_snapshot_download.py:262-279`: `REGEX_COMMIT_HASH.fullmatch(revision)` skips
  `repo_info`); with a branch or tag the repo is mutable and the materialized snapshot may not be what was pinned.
* **Honesty of figures (ADR-008 D8.1):** `medido`/`estimado`/`declarado` labels every number.
* **A single embedder (ADR-011 §4.5):** changing dims requires a full re-index — LanceDB does not mix
  dimensions (consequence recorded in ADR-006 §6 and spec-installer-wizard §Swap).
* **F1 prerequisite:** RAM ≥ 8 GB; if a hand-written ID exceeds the floor, the screen says so with the
  measured figure before downloading the first byte (guidance is the badge, not a catalog row).
* **Zero new dependency:** `huggingface_hub` is already in the lock as a transitive of `cocoindex`/
  `sentence-transformers`; it is not declared, its behavior is read.

## 3. Considered Options

* **Option A — no default: repo-derived contract, example IDs only in the prompt (chosen).**
* **Option B — keep MiniLM preselected** (status quo of ADR-006/007 D7.1).
* **Option C — default derived from detected hardware** (choose a model by RAM/VRAM).
* **Option D — resolve `revision` to the `main` branch/tag** and let HF resolve the SHA at runtime.

## 4. Decision Outcome

**Chosen option: A**, because it is the only one simultaneously satisfying the canonical screen (V-11/V-12 ask for
an ID), the F1 prerequisite (the user sees what the model requires before downloading it) and the figure policy:
the contract stops depending on catalog literals.

### 4.1 No preselected default model

The embedder menu **does not preselect** any model. `paraphrase-multilingual-MiniLM-L12-v2`
(384 dims, ~470 MB, CPU) remains as a **catalog row** with its `revision`
`e8f8c211226b894fcb81acc59f3b34ba3efd5f42`; choosing a provider/model is an explicit user decision.
This **replaces** ADR-006 §4's default and ADR-007 D7.1's preselection without re-editing them.

**`recommended_flag` leaves the contract** (owner's explicit decision on 2026-12-01; replaces the
recommendation that this ADR's first draft had left in its §Open questions). Measured in
`crates/tepochcalli/src/config/presets.toml`: `:3` `name = "MiniLM multilingüe (default)"`, `:14`
`recommended_flag = true`, `:30` `recommended_flag = false`. Destination:

* The **`recommended_flag` field is retired** and the "(default)" suffix from `name`: if nothing marks an option
  by default, no second disguised-as-data preselection mechanism remains.
* **ADR-007 D7.2** ("`recommended_flag`: marks RECOMMENDED / pre-selected (exactly one preset)")
  is **replaced at that point** by this ADR: [ADR-007](adr-007-seleccion-embedder-instalacion.md) is linked,
  not re-edited. The rest of D7.2 (catalog as data, `presets.toml` embedded via `include_str!`) stands.
* User guidance **does not disappear**: it becomes only the screens' `Recomendable: ✅/⚠️/⛔` badge, computed
  with **measured weight + host hardware** (owner's snapshot `:172,:205,:261`),
  which is the already-current D8.2/D8.3 rule — warn, never block.

### 4.2 The cited IDs are prompt EXAMPLES, not contractual catalog rows

Verified in the owner's snapshot: `docs/backlog/wizard-cli-instantanea-dueno-2026-12-01.md:287`
says "Enter the HuggingFace embedder model ID (**e.g.** `mistralai/Mistral-Multimodal-Embed-1B`)" and
`:313` "Enter your OpenAI API embedder model ID (**e.g.** `qwen3-embedding-8b`)". They are **illustrative prompt
text**: the contract does not require either to exist in `presets.toml`, nor to be
installable. What the contract does fix is the path: the user writes an ID, passes the tag filter
and the `test-embed` gate, and the figures they see are measured at that moment.

If one of those two IDs is ever listed as a suggestion, its figures are labeled
`declarado (API HF, 2026-12-01)` and **with no installability promise**:

| ID cited as example | Parameters / weights (declarado) | Revision SHA to pin if adopted | HF tags | Limit that must be stated |
| --- | --- | --- | --- | --- |
| `mistralai/Mistral-Multimodal-Embed-1B` | 1.241.620.224 BF16 params ⇒ ~2.48 GB | `bfdaf7bd6fd65a1c3c5cbb3cecf884ce153751ff` | `embeddings`, `multilingual`, `sentence-transformers`, **`custom_code`** | mutable repo (`lastModified` 2026-12-01T16:42:58Z) ⇒ mandatory SHA; **does not load without `trust_remote_code`** (§4.4) |
| `Qwen/Qwen3-Embedding-8B` | 7.567.295.488 BF16 params ⇒ ~15.1 GB in 4 shards; **4096 dims** | `1d8ad4ca9b3dd8059ad90a75d4983776a23d44af` | `text-embeddings-inference`, `sentence-transformers` | **exceeds the F1 prerequisite (RAM ≥ 8 GB: bf16 asks ~16 GB)**; with 4096 dims it requires a full re-index (LanceDB does not mix dims) |

The canonical RAM formula remains `params × 4 bytes × 1.3` (ADR-008 D8.1) for fp32; in bf16 the
weights are ~2 bytes/param, hence the figures above. **No row is preselected** (§4.1).

### 4.3 No contract number depends on the model

| Surface | New rule | Number source |
| --- | --- | --- |
| Download `allow_patterns` | derived from **what the repo lists** (weights + `config.json` + tokenizer); excludes `onnx/`, `openvino/`, `tf/`, `pytorch/` duplicates | `list_repo_tree(revision=<sha>)` |
| Total weight to download | NEVER the `size_mb`/`disk_mb` of `crates/tepochcalli/src/config/presets.toml:9-10` | `snapshot_download(..., dry_run=True)` → `DryRunFileInfo.file_size` / `will_download` / `is_cached` (`file_download.py:182-205`) |
| Download % denominator | total = sum of `file_size` for whatever `will_download` is `True`; **if the total does not exist (compression), there is no %: status is shown** | `dry_run` before the first byte; fallback `list_repo_tree` → per-file `size` |
| 💾 / 🧠 / 🎮 badges for IDs outside the catalog | go from `declarado` to `medido` (test-embed gate RSS + real `models/` disk) | already-existing gate (spec-embeddings §Three sources) |
| Stable directory name | `<models>/<slug>@<sha>/` with a required 40-hex SHA | T6/D59 invariant, reinforced |

Datum justifying the filter: **MiniLM's full repo is 4.62 GB vs the preset's 470 MB**
—if the download pattern is "the whole repo", the catalog's `declarado` lies by 10×.

### 4.4 `custom_code` / `trust_remote_code` guard — **decided: deny by default, with warning and confirmation** (owner 2026-12-01)

V-11's tag filter (accepts `other=embeddings`, `other=text-embeddings-inference`,
`other=text-embeddings`, `other=embedding`) **is NOT a security guard**: a model tagged
`embeddings` may require `trust_remote_code=True` and then **executes Python written by the repo author
inside the vault venv**. `embeddings` ✓ does not imply safety: the filter decides *candidate validity*, not
*trust*.

Wizard and flow contract:

1. **`trust_remote_code` disabled by default** (deny by default).
2. If the chosen repo carries the `custom_code` tag **or** an `auto_map` in its `config.json`, the wizard
   must: (a) **list the `.py` files to be executed**; (b) **require explicit user confirmation**
   with the visible warning (names the repo, the SHA and that the code is a third party's);
   (c) **force pinning by 40-hex commit SHA** — never a branch or tag; (d) **record the
   grant** in `.tepochcalli/tepochcalli.toml` (`[embedding] trust_remote_code = true`,
   [ADR-021](adr-021-config-tepochcalli-toml.md)) so re-entry and `rag_status` report it.
3. The catalog's `custom_code` row is a **visible flag**, not silent metadata.

Concrete case motivating the decision: `mistralai/Mistral-Multimodal-Embed-1B` defines
`model_type: mistral_contrastive` with an `auto_map` toward `configuration_mistral_contrastive.py`,
`modeling_mistral_contrastive.py`, `image_processing_mistral_contrastive.py` and
`processing_mistral_contrastive.py`. **Without `trust_remote_code` it does not load**, so an absolute denial
would leave it out of the catalog; the repo is also mutable (`lastModified` 2026-12-01T16:42:58Z), which is
why (c) is mandatory.

Residual risk **declared by name**: the author's code, once granted, runs in the vault venv
and can read `00-resources/` (the researcher's material), `.tepochcalli/db/` (the index) and the
`.tepochcalli/tepochcalli.toml` itself, which carries the **plaintext API key**
([ADR-021](adr-021-config-tepochcalli-toml.md)). That is why the warning **is not optional** nor can it be
taken for granted.

**`--non-interactive` facing a candidate requiring `trust_remote_code`: block and fail typed**
(owner 2026-12-01). With no TTY there is nobody to confirm with, so deny-by-default is absolute:

* The wizard **does not download or materialize** that model in `--non-interactive` mode (CI, re-installation,
  `--offline` with a new candidate): it fails with the typed rejected-candidate error — model band of
  `domain/error.rs:89-111`, **with no new exit code opened** (the matrix stays intact)— and with the
  explicit corrective action: return to the interactive run and execute `tepochcalli config embedder`.
* **The grant is not silently inherited:** `[embedding] trust_remote_code = true` written in a
  previous interactive run does **not** authorize a new non-interactive download; that download requires
  re-warning and, with no TTY, fails as above. The only thing the record authorizes unasked is
  **loading the already-materialized `<slug>@<sha>/` snapshot** — i.e. the MCP runtime (`search`,
  `index_refresh`) keeps working in a headless process; otherwise denial would break the already
  installed vault.
* Coherence with current `--non-interactive`: spec-installer-wizard §TUI's rule (D23) —"fails with a
  typed error if it lacks an answer"— is the same family; `custom_code` is a particular case.

Verifiable requirement (acceptance test, slice 6 of
[ADR-019](adr-019-asistente-cli-consola.md) §4.4): a fixture with `auto_map` served by a local mirror
(no network) run with `--non-interactive` ⇒ typed output of band 43-45, zero writes in
`.tepochcalli/models/`, zero network requests beyond loopback, and the panel names `tepochcalli
config embedder` as re-entry. The same fixture in interactive mode, after confirming, does materialize.

### 4.5 API mode: the ID belongs to the provider, not to HuggingFace

API mode (V-12) points at OpenCode Go `https://opencode.ai/inference/go/openai/v1/embeddings` with
`Authorization: Bearer $OPENCODE_API_KEY`, models `text-embedding-3-small`, `qwen3-embedding-8b` and
`gemini-embedding-2`. Vocabulary consequence: V-12's `qwen3-embedding-8b` example is a **Go ID**,
not an HF one — **HF tag validation does not apply to API mode** (there is no repo to query; real
validation is a test-embed against the endpoint with the user's key). The anti-exfiltration guard
already current (reject `://`, `http`, `@` inside `model`, `config.py:357-369`) keeps applying.

### 4.6 Documented refutation: the "resumable" cache is FALSE

The current text claims the download survives a cancellation and resumes:

* `flow/tepochcalli_flow/model_store.py:9-12` — "a STABLE cache inside `<models>/.cache/<slug>@<sha>/`,
  **resumable after a cancellation**"; and `:98` — "shortcut: the HF cache is resumable".
* `application/embedder_gate.rs:102` ("`purge_partials` keeps it to resume"), `:116-118`
  ("Resumable HF cache from the flow … so the next run resumes the partial blob") and the assert at
  `:243-244` ("`.cache/` is kept **to resume**").

In `huggingface_hub` 1.33.0 that is **impossible**: the partial's name carries a per-run nonce
(`file_download.py:2003`) and the `finally` deletes it (`:2042-2045`). What does survive is what is already
**finished**: complete blobs in cache and the stable `<slug>@<sha>/` directory are untouched, so a
re-run **skips already-downloaded files** (that is what is observed today and was confused with
resumption). Correction: the canonical semantics is **"retryable at file level, not resumable at
byte level"**. This **does not rewrite** [ADR-016](adr-016-resiliencia-offline-y-rollback.md): its §2.2/§2.3
("partial artifacts are deleted", "it is verified that no remnants remain") is exactly what the library
does; the ADR is **endorsed** and the code aligns. Live consequence: V-13's progress
cannot promise "it resumes", only "what was already downloaded is not repeated".

Classified detail: `IncompleteSnapshotError` exists in 1.x (`errors.py:486`) and **is not named** in
`_DOWNLOAD_ERROR_NAMES` (`flow/tepochcalli_flow/__main__.py:45-59`), but the taxonomy **does capture it**
because `classify_embed_error` (`:66-77`) crosses the MRO (`{base.__name__ for base in type(exc).__mro__}`) and
the class inherits from `LocalEntryNotFoundError`, which is in the set. A **regression test** of that
fact is required, not adding the name to the frozenset.

## 5. Pros and Cons of the Options

### Option A — no default: repo-derived contract, example IDs in the prompt (chosen)

* ✅ **Pros:** the contract is agnostic; `medido`/`dry_run` figures instead of `declarado`; reproducible
  by SHA (with a cached SHA, zero network); coherent with V-11/V-12; the `custom_code` guard is auditable.
* ⚠️ **Cons:** ADR-006's zero-decision "ready-to-use" is lost (a choice must be made); forces
  re-numbering D-006/D7.1 in BACKLOG §4; `dry_run` adds a network call before the download.
* ⚖️ **Neutral:** `presets.toml` goes from being the **figures source** to a curated reference with no canonical
  figures or recommendation mark; `size_mb`/`disk_mb` remain as human documentation.

### Option B — keep MiniLM preselected

* ✅ **Pros:** zero-decision happy path (ADR-007 D7.1's original reason); zero changes.
* ⚠️ **Cons:** contradicts screens V-11/V-12; leaves the contract tied to the catalog's `size_mb`;
  does not force SHA pinning on mutable repos.
* ⚖️ **Neutral:** it is what there is today; keeping it does not fix the "resumable" cache.

### Option C — default by detected hardware

* ✅ **Pros:** "choose well for me".
* ⚠️ **Cons:** **already rejected three times** (ADR-007/008, ADR-015 §6 and spec-embeddings §Alternatives):
  vector-space non-determinism of the same vault. Proposing it again requires reopening that rejection.
* ⚖️ **Neutral:** hardware detection stays, but only for badges and warnings.

### Option D — `revision = "main"`

* ✅ **Pros:** "latest" always, with no pin maintenance.
* ⚠️ **Cons:** mutable repo (Mistral moved the same 2026-12-01); forces a `repo_info` on every run
  (`_snapshot_download.py:262-279` skips it only with a SHA); breaks `<slug>@<sha>/` and the
  reproducibility promise of docs/SECURITY.md §provenance.
* ⚖️ **Neutral:** it resolves to a SHA once only and pinning is equivalent with less risk.

## 6. Consequences

* ✅ **Positives:** the wizard can show a percentage that exists; ADR-016's "no remnants" stops
  being a promise the code must implement by hand —the library provides it—; a repo's mutability
  stops being able to change the user's weights; free IDs obtain `medido` badges just like
  presets.
* ⚠️ **Negatives / Risks:** "ready-to-use" is lost (first installation requires choosing a model, and
  with no GPU the large choice is outside F1); with §4.4's policy in force, an `embeddings` +
  `custom_code` **can** execute third-party code — not because the guard fails, but because the user
  grants it informed; the `dry_run` total is a photo of the repo (a mutable repo may change between
  the photo and the download — mitigated by the SHA); the screen's `Qwen/Qwen3-Embedding-8B` example **does not
  fit** the F1 prerequisite, so if the user types it by hand the wizard must tell them with the
  measured figure before downloading anything.
* ⚖️ **Paradigm shifts:** the model stops being configuration with a default and becomes identity
  (id + SHA) declared by the user; `huggingface_hub` goes from "opaque library" to known contract
  (cited lines); screens V-11/V-12/V-13 change their cache text (nothing says "it resumes").

## 7. Related Decisions

* [ADR-006](deprecated/adr-006-minilm-multilingue-default.md) — **replaced in its default** (§4/§4.1); remains
  the source of MiniLM's technical choice as a row and of the dims-change cost.
* [ADR-007](adr-007-seleccion-embedder-instalacion.md) — **replaced D7.1's preselection and the
  D7.2 point requiring "exactly one `recommended_flag` preset"**; the
  five-exit menu, D7.2 (`presets.toml` as data), D7.3 (`--offline`) and D7.4 (re-entry) stand.
* [ADR-008](adr-008-transparencia-hardware-cambio-modelo.md) — **endorsed and extended**: D8.1 required
  per-number provenance; here the % denominator becomes `dry_run` and free-ID badges become `medido`.
* [ADR-016](adr-016-resiliencia-offline-y-rollback.md) — **endorsed, not refuted**: R-offline-2/3
  coincide with the library's `finally`; what is refuted is the code comment (§4.6).
* [ADR-011](adr-011-politica-dependencias-dos-librerias.md) §4.5 — a single embedder per index; basis of the
  re-index requirement when changing dims.
* [ADR-019](adr-019-asistente-cli-consola.md) — sister: `indicatif` paints the `tqdm_class` hook this
  ADR defines (aggregate "Downloading bytes"/"Reconstructing" bars).
* [ADR-021](adr-021-config-tepochcalli-toml.md) — sister: `[embedding].revision`,
  `trust_remote_code` and `api_key` live in `.tepochcalli/tepochcalli.toml`.

## 8. Compliance and Review

* **Success metrics:** a user can install with an ID not in the catalog and see disk and RAM
  `medido`; the download % never appears without a real total; two runs of the same id+SHA in a new
  vault do not repeat network for what is already cached; zero references to `resume_download` or
  `local_dir_use_symlinks` in the repo; zero "the download resumes/continues" texts in docs and TUI.
* **Measurable criteria — assigned to slices 5 and 6 of the 7-slice budget of
  [ADR-019](adr-019-asistente-cli-consola.md) §4.4:** slice 5 = non-SHA `revision` rejected before
  touching network and a catalog with no preselection (`int_embedder_menu` rewritten); slice 6 = `dry_run` returns a
  total before the first byte, `allow_patterns` derived from the listing (a repo with `onnx/`/`openvino/`/
  `flax/`/`tf/` downloads only weights + `config.json` + tokenizer) and a fixture with `auto_map` requires
  explicit confirmation and leaves a record in the toml.
* **Other criteria:** `IncompleteSnapshotError` classification via MRO (regression test); the
  `Recomendable` badge comes from the **measured** weight of the queried repo + host RAM/VRAM (not from a catalog
  field); hand-typing the example ID `Qwen/Qwen3-Embedding-8B` shows its RAM figure and the
  dims re-index warning before downloading the first byte.
* **Next review date:** 2027-03-01
* **Revisit triggers:** HF publishes an official resumption (or `hf_xet` supports it) ⇒ reopen §4.6; the
  owner changes the `trust_remote_code` policy (by default or without confirmation) ⇒ reopen §4.4;
  `huggingface_hub` rises in majors in the lock ⇒ reread the cited lines (R3: pinned-version doc);
  a catalog model appears with dims ≠ the active index's LanceDB without warning ⇒ harden
  the re-index guard.

## Verified impact (2026-12-01)

| path:line | what it does | destination |
| --- | --- | --- |
| `obsidian-workspace/.tepochcalli/uv.lock:1071-1073` | pins `huggingface-hub 1.33.0` (transitive, undeclared) | download contract source of truth |
| `.../huggingface_hub/file_download.py:2003` | names the partial with a per-run uuid nonce | proof there is no cross-process resumption |
| `.../huggingface_hub/file_download.py:2042-2045` | `finally` → `tmp_path.unlink(missing_ok=True)` + "could not be reused" comment | refutation of `model_store.py:9-12,98` |
| `.../huggingface_hub/file_download.py:317-321` | `Content-Encoding ≠ identity` ⇒ `None` total | % rules (§4.3) and their fallback |
| `.../huggingface_hub/file_download.py:343,377-378,467-483` | `_nb_retries = 5` and intra-run `Range:` | "retryable, not resumable" semantics |
| `.../huggingface_hub/file_download.py:182-205` | `DryRunFileInfo` (`file_size`, `is_cached`, `will_download`) | honest-total source |
| `.../huggingface_hub/file_download.py:441-445,488-493` | consistency check **by size** (no re-hash) | verification limit; Xet gives strong integrity |
| `.../huggingface_hub/_snapshot_download.py:262-279` | with a 40-hex SHA `repo_info` is skipped (zero network) | requires `revision` = SHA |
| `.../huggingface_hub/errors.py:486` | `IncompleteSnapshotError(LocalEntryNotFoundError)` | captured today via the MRO; requires a test |
| `.../huggingface_hub/constants.py:169,341` | `HF_HOME/hub` and `HF_HOME/xet` | `models/hub/` and `models/xet/` become documented layout (absent from specs today) |
| `obsidian-workspace/.tepochcalli/flow/tepochcalli_flow/model_store.py:9-12,98` | claims a "resumable" cache | **corrected** (docstring + `shortcut:`) |
| `obsidian-workspace/.tepochcalli/flow/tepochcalli_flow/__main__.py:45-59,66-77` | `_DOWNLOAD_ERROR_NAMES` and MRO classification | `IncompleteSnapshotError` regression test |
| `obsidian-workspace/.tepochcalli/flow/tepochcalli_flow/config.py:42,46` | `CONFIG_RELPATH` and `DEFAULT_EMBEDDING_MODEL` | new path (ADR-021) and **default retired** |
| `obsidian-workspace/.tepochcalli/flow/tepochcalli_flow/config.py` (`[embedding]` loader) | recognized keys: `provider`, `model`, `revision`, `device`, `api_key`, `api_key_env` | **`trust_remote_code` enters** (grant record, §4.4); unknown key = warning + default (already-current rule) |
| `crates/tepochcalli/src/application/embedder_config.rs` (`write_config`/`picked_config_body`) | writes the `[embedding]` body | also writes the record when the user confirmed `custom_code` |
| `crates/tepochcalli/src/config/presets.toml:3,14,30` | `name = "MiniLM multilingüe (default)"`, `recommended_flag = true` / `false` | **`recommended_flag` retired from the contract** and "(default)" suffix out of the name (§4.1) |
| `crates/tepochcalli/src/config/presets.toml:9-10` | `size_mb = 470` / `disk_mb = 500` | become a human note; the canonical figure comes from `dry_run` |
| `crates/tepochcalli/src/config/presets.toml` (rows) | two presets: MiniLM and `BAAI/bge-m3` | **no mandatory new rows**: `mistralai/Mistral-Multimodal-Embed-1B` and `Qwen/Qwen3-Embedding-8B` are prompt examples (§4.2), not entries the catalog must materialize |
| `crates/tepochcalli/src/application/embedder_gate.rs:102,116-118,243-244` | keep `.cache/` "to resume" | comment and test rewritten to "what is already finished is not repeated" |
| `crates/tepochcalli/src/application/embedder_options.rs` / `embedder_menu.rs` | build the D7.1 menu with preselection and read `recommended_flag` | menu with no default; the field **leaves** the parser and the menu (computed `Recomendable` badge) |
| docs/backlog/wizard-cli-flujo-consola.md §Criteria (US-V11, US-V12, US-V13) | free-ID, API and download screens | cache and tag text corrected (owner: another agent) |

## Open questions — resolved by the owner on 2026-12-01/02

No open question remains. The 2026-12-01 decisions are recorded in §4.1/§4.2/
§4.4 (tag filter, `custom_code`/`trust_remote_code` with typed blocking under
`--non-interactive`, exit of `recommended_flag` and of the "(default)" suffix) and in the alias table of
[ADR-019](adr-019-asistente-cli-consola.md) §4.5. The owner completes them on 2026-12-02:

1. **Canonical ID cited in V-10…V-13:** it is **the ID the user types**. The concrete names appearing
   in the texts are **only parenthetical examples**, not a default nor a mandatory catalog row;
   there is no ID the contract preselects.
2. **Mistral/Qwen IDs:** they are **prompt examples, never `presets.toml` rows**. The `test-embed`
   gate decides on the user's ID (if the pinned `sentence-transformers` does not know
   `model_type: mistral_contrastive`, it rejects with `E_MODEL_INVALID`). **Declared limit:** the ~2.48 GB were not
   downloaded to measure `mistralai/Mistral-Multimodal-Embed-1B`, and **no example ID is
   promoted to catalog**; it is not a contract gap.
3. **Exact variant of the failure under `--non-interactive`:** §4.4 fixes the band (43-45, no new code);
   which of the three variants is used is **decided by S6's implementation with `just rust-test`**. It is not
   a contract gap.

> **Status correction:** this ADR is **Accepted 2026-12-01** and `huggingface_hub` 1.33.0 was
> **authorized by the owner on 2026-12-01** (it is transitive in the lock; no new dependency is
> declared). It is no longer "subject to approval".

## Amendment 2026-12-02 — recommended prompt example of V-11

The owner replaces the `mistralai/Mistral-Multimodal-Embed-1B` example with
**`ibm-granite/granite-embedding-311m-multilingual-r2`** in the V-11 prompt text, as the
**recommended model**, so the user does not default-choose a model requiring
`trust_remote_code` and whose declared target is images/video. The ID remains **placeholder text**:
it preselects no row, creates no default and adds no catalog row. §4.2 and §4.4
are read with this amendment; the historical Mistral record in R-020/TD-76 and in the owner's frozen
snapshot remains intact.

## Amendment 2026-12-02 (C5.5) — fallback retirement and Granite 748m

Owner's order of 2026-12-02: the **fallback of `paraphrase-multilingual-MiniLM-L12-v2` is retired** from the contracts and live documentation —neither default nor preselection— and **no model is invented** when `tepochcalli.toml` is incomplete: RAG `degraded`, `provider none`, `E_NO_EMBEDDER`. §4.1 is read with this amendment; the Accepted 2026-12-01 text and historical records are not rewritten.

`ibm-granite/granite-embedding-748m-vision-r2` **is not a suggestion**: it is multi-vector, requires `custom_code`/`trust_remote_code` and does not fit CocoIndex's single-vector column; it remains **REJECTED** in README, with no catalog row nor tier-table entry. Today's amendment proposing Granite 311m as a prompt example remains in force and **is not extended to the 748m**.

## Amendment 2026-12-02 (C6) — §4.4 implemented: probe, consent, 43-45 and record

**Status: in progress / pending gates** (slice S6 of `docs/WORKFLOW.md` §6.12); it does not close the ADR
nor rewrite §4.4's Accepted text. The percentage uses the real total of
`snapshot_download(dry_run=True)` (`file_size`/`will_download`), with `allow_patterns` derived from
`list_repo_tree(repo_id, revision=<sha>, recursive=True)` with no `onnx`/`openvino`/`tf`/`pytorch`; with no
total, status text is shown, never an invented `%`. The `custom_code`/`auto_map` guard is
**denied by default**: the `probe-custom-code --model <id> --revision <40-hex sha>` CLI queries
**only metadata** —no weights and no network beyond the configured mirror—, lists the `.py` files, names
repo+SHA and explains that third-party code runs in the vault venv and can read
`00-resources/`, `.tepochcalli/db/` and the TOML with the API key; only an explicit **Yes** activates
`--trust-remote-code` and leaves the record `[embedding] trust_remote_code = true` in
`.tepochcalli/tepochcalli.toml` (runtime root, ADR-021). Under `--non-interactive` ⇒ typed error
in band **43-45**, zero model writes and a panel naming `tepochcalli config embedder`;
the record **is not inherited** for a new non-interactive download (only to load an already-materialized `<slug>@<sha>/` snapshot). `rag_status` exposes a single additive `trust_remote_code`
field (bool). **Declared shortcut:** with `revision=None` the repo cannot be probed — the SHA must be pinned. There is no cross-process resumption: `huggingface_hub` 1.33.0 deletes the `.incomplete` files in `finally`
and retries with `Range:` only within a run (§4.6 intact).

## Amendment 2026-12-03 — the menu offers no models: V-10 chooses the execution mode

**Status: Accepted** (owner's order 2026-12-03, on the 2026-12-01 snapshot —deleted by
D-020/Q7—; current visual standard:
[`docs/backlog/wizard-cli-vistas.md`](../backlog/wizard-cli-vistas.md) V-10/V-11/V-12).
The Accepted 2026-12-01 text and the 2026-12-02 amendments stay **intact**; this amendment
specifies how §4.1 and §4.2 are read.

The snapshot fixes V-10 as an **execution-mode** selector, not models:

| V-10 row | Effect |
| --- | --- |
| `CPU — usar procesador` | local path; the ID is typed in V-11; `device = "cpu"` |
| `CUDA — usar GPU` | idem with `device = "cuda"`; **the row is not offered if the probe sees no GPU** |
| `API Key — usar OpenAI's Embeddings API` | V-12: provider ID + API key |
| `Configurar después (sin índice, RAG degraded)` | no embedder; `provider = none` (§4.1, C5.5) |
| `Cancelar` | aborts with exit 41, no writes |

No row is preselected (`NO_DEFAULT`) and **the HuggingFace ID is always typed** in
V-11/V-12 with the example in the prompt text — which is exactly what §4.2 already declared: the cited
IDs are examples, not contract rows.

**Retirement of the embedded catalog.** `crates/tepochcalli/src/config/presets.toml` and its symbols
(`Preset`, `catalog_rows`, `parse_presets`, `EmbedderChoice::{PresetDefault, PresetLarge}`) are
**removed**: the menu offers no models. The `README.md` tier table is **compatibility documentation**
—which models work if you type them—, never the wizard's option list. The
`PresetDefault` name disappears, whereby debt **TD-81 is closed with no rename**.

**The ✅/⚠️/⛔ badge survives, with another source.** It was not catalog decoration: it is the classification
of the **user-typed** model against host hardware, shown in the **pre-download confirmation**. Its input moves from `presets.toml`'s curated figures to the HuggingFace metadata the probe already reads (`ram_mb = params × 4 B × 1.3`, `disk_mb` = sum of `siblings[].size`, `gated`, `embedding_tag`), with D8.2 thresholds intact (≥1.5× ⇒ ✅; ≥1× ⇒ ⚠️; below ⇒ ⛔; no RAM datum ⇒ `Unknown`) and D8.3 intact (the ⛔ warns, does not block). With no estimate, no invented figure is painted. Confirmation happens **before** the gate materializes the model: a "No" aborts with exit 41 without downloading and without writing config.

**Mandatory consequence: a local pick with no 40-hex SHA writes no config.** With the catalog gone, there is
no fallback revision any more. If the metadata probe does not fix a 40-hex revision, the wizard
**fails typed** and does not write `tepochcalli.toml`; writing it without `revision` produced a `provider =
"local"` that the Python reader degrades to `none` (`config.py:381`) while the panel announced `local`
— a provenance lie that §4.1/C5.5 forbid. No SHA is invented either.

## Replacement amendment (2026-12-07, Accepted)

**Status: Accepted 2026-12-07** — owner's FTR granted on 2026-12-07 (record D-016 in
`docs/backlog/wizard-etapas-instalacion.md`). It prevails over **§4.3 and §4.6** only where they describe the
download **vehicle**: it stops being **in-process** `snapshot_download` and becomes the subprocess
`uvx --from "huggingface_hub==1.33.0" hf download <id> --revision <sha-40> --exclude <globs>
--local-dir <MODEL_DIR>/<slug>@<sha>` from `state_dir()`; the `%` bar consumes the child's stderr `tqdm`
and the total comes from `--dry-run` (no network: `DryRunError` ⇒ no `%`). **Order errata:** the
`huggingface_hub[cli]` extra **does not exist** in v1.33.0 (`click` is a core dependency). Remaining
**intact and in force**: 40-hex SHA `revision`, heavy-format exclusion globs, the
dry-run real total (R-018/R-020), **no cross-process resumption** (the library's `finally`
remains the proof), the `custom_code`/`trust_remote_code` guard (§4.4), the no-default (§4.1 /
C5.5) and the V-10…V-13 contract. Substantive decision: [ADR-023](adr-023-instalacion-por-etapas.md) §4.4.
This Accepted text is not re-edited.

## Amendment 2026-12-21 (beta.24 cycle) — partial supersession

Owner authorization 2026-12-21: partially outdated Accepted ADRs may be edited; original text above remains intact.

* **Superseded:** the §4.3/§4.6 in-process `snapshot_download` vehicle and every `huggingface_hub==1.33.0` pin mention → [ADR-023](adr-023-instalacion-por-etapas.md) §4.4 (download via the HF CLI, `uvx hf download`, from `state_dir()`; `crates/tepochcalli/src/.../hf_cli.rs`) and [ADR-029](adr-029-refresco-pins-beta20.md) (hub pin now 2.x via transformers 5).
* **Remains in force:** no default/preselection, 40-hex SHA `revision`, dry-run real total, the `trust_remote_code` guard and the `test-embed` gate.

## Amendment 2026-12-29 — installed snapshots selectable in V-11 (Phase 6.15 S3)

**Status: amendment (owner seals 2026-12-29; S3b/S3c implement it — this text does not claim they have landed)** — append-only: the Accepted bodies above are not re-edited. It prevails at the points listed over the 2026-12-03 amendment's "the HuggingFace ID is always typed in V-11/V-12" reading, scoped to Change: V-11 becomes typed-or-installed; the retired catalog stays retired and **NO_DEFAULT** stays in force (no row preselected; `(active)` is a label, not a preselection).

* **V-11 snapshot rows:** V-11 lists the installed materialized snapshots as `<hf-id> @ <sha7> (<weight>) [(active)]`, plus "Type a new HuggingFace ID" and "Cancel". Picking a row reuses that snapshot's sha **verbatim** with **no download and no network** (offline-safe); a typed ID keeps the existing HEAD-pin path (HF metadata fixes the 40-hex SHA, §4.1/§4.3 intact). V-10 stays the execution-mode selector (CPU/CUDA/API).
* **C3 key preservation:** Change (C3) rewrites `[embedding]` preserving unknown keys verbatim — `precision` and an existing `trust_remote_code` included — exactly as `[chunking]`/`[extraction]` are preserved; only the managed provider/model/revision/device values change.
* **Honest display:** the weight shown for a snapshot is the [ADR-036](adr-036-retune-vram-precision-fp16.md) preferred-format weight (duplicate formats never count), labelled "Weights" with an honest unit — never the raw directory sum. A persisted `cuda*` device with no NVIDIA GPU detected is annotated unavailable (e.g. "unavailable: no NVIDIA GPU detected"); the annotation changes nothing persisted. `gpu_probe` distinguishes "tool absent" from "probe failed" — the two are never conflated as "no GPU".

## Amendment 2026-12-29 (post-close review) — C3 known keys and display honesty

**Status: amendment (Phase 6.15 post-close review, 2026-12-29)** — append-only over the amendment above; commits `d1657f0` (managed keys) and `4b69d11` (display).

* **C3 managed keys:** the "unknown keys" preserved verbatim are the keys the wizard does not manage. The managed set is one base list (`provider`, `model`, `revision`, `device`, `api_key`, `api_base`, `last_probe_dims`, `last_probe_latency_ms`) plus per-destination keys: an API destination also drops `env_name_api_key`, `api_version`, `trust_remote_code`, so a same-provider API→API Change also drops them (previously a stale `env_name_api_key` could shadow the freshly written `api_key`); a local destination also drops `api_version` and `env_name_api_key`, and `trust_remote_code` only with fresh consent (preserved otherwise). Cross-provider drops stay as before.
* **Display honesty:** the `cuda*` unavailable note is emitted only when no probed GPU backs the device — a probed NVIDIA GPU (CUDA) or AMD GPU (ROCm, which persists `device = "cuda"`, ADR-028) yields no note; with no GPU probed, `ToolAbsent` keeps "unavailable: no NVIDIA GPU detected" and `Failed` reports the GPU-probe-failed text (same wording as the hardware block), never "no NVIDIA GPU detected". Display only, nothing persisted.

## Amendment 2026-12-30 (status) — the 2026-12-29 amendments above have landed

**Status: note only** — the 2026-12-29 amendments above are implemented in Phase 6.15 (`340534c`, `d1657f0`, `4b69d11`); their "does not claim they have landed" wording is superseded by this note. No decision changed.

---
*Format: [adr-template.md](adr-template.md) (MADR v4.0 + Nygard).*
