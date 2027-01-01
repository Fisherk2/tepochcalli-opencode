# ADR-010: Index multiple vault roots and cite vault-relative paths

* **Status:** Accepted (amended 2026-11-03; **rev. 2** 2026-11-03 — edited **in place** by explicit owner order, see §4.1)
* **Date:** 2026-11-02
* **Decision Makers:** Repo owner (Product Owner), Architect
* **Consulted:** Installed source of `cocoindex==1.0.25` (`localfs` connector), `docs/TRD.md` §budgets
* **Informed:** Authors of T2/T3/T8, authors of vault agents/commands
* **Traceability:** docs/BACKLOG.md (criteria 2, 5, 6, 7), specs/spec-rag-engine.md (D32/D41), specs/spec-mcp-server.md (D42/D64/D67; formerly tasks/plan.md D32-D67)

## 1. Context and Problem Statement

The engine today indexes a single fixed root —`00-resources/`— and only four extensions
(`.md/.markdown/.txt/.pdf`); `citation.normalize_source_path` **prefixes** `00-resources/` to every
citation. The owner decided that the RAG index **any** vault directory, recursively, with
the roots declared by the user in `INDEXER_DIR` (rev. 2; originally they were chosen at call
time), and that it index the documents **in their original form** without converting them to Markdown first.

The change touches two frozen contracts at once: the signature of `index_refresh` and the semantics of
`source_path`. How are N arbitrary roots indexed without introducing hidden state and without two
different roots producing ambiguous citations?

## 2. Decision Drivers

* **No state in the engine (D32/D42, rev. 2):** the set of roots is declared by the harness in
  `INDEXER_DIR`; neither `tepochcalli.toml` nor the wizard changes and the MCP cannot modify it.
* **Unambiguous citation with N roots (D41):** `source_path` must locate the file with no possible ambiguity.
* **Original document (D43/D49):** the RAG reads `.docx/.pptx/.xlsx/.xls/.pdf` directly; the converter remains the path of the `.md` artifact.
* **Honest accounting:** `scanned == indexed + skipped` remains the identity of the report.
* **B′ trust boundary (D16/D31/D47):** what enters the index cannot leave the vault.
* **Defensible Δ<30 s (D51):** only the measurable is promised; binaries are measured separately.
* **Zero reinvention (R1):** nothing that the `localfs` connector already resolves is reimplemented.
* **Wizard intact:** changing folders does not require reinstalling.

## 3. Considered Options

* **A — Roots declared in the environment, no state in the engine, vault-relative `source_path`.** `index_refresh()` walks the set declared by `INDEXER_DIR` (rev. 2; formerly passed per call); each pass validates and walks that set; the citation is normalized against the vault root.
* **B — Persistent config.** `index.roots` in `tepochcalli.toml`, written by the wizard; the MCP reads the list at startup.
* **C — Root-relative `source_path`.** The current form is kept and each root contributes its own logical prefix.
* **D — One index per root.** One LanceDB table (`chunks_<slug>`) per root; federated search across tables.

## 4. Decision Outcome

**Chosen option: A**, because it is the only one that simultaneously satisfies "no state in the engine" and "unambiguous citation":
the set of roots lives in the harness's environment variable (rev. 2; nothing to persist in the
engine) and the citation is anchored to the vault, the only common frame for all roots.

### 4.1 The `index_refresh()` contract

* `index_refresh()` — **no arguments**. The set of roots is declared by **`INDEXER_DIR`**
  (harness environment variable, `opencode.json` → `environment`; comma-separated multi-value, `strip`,
  empties discarded), with `00-resources` as **fallback** when absent or empty (D32). The roots live
  **only** in the process environment: they are not written to `tepochcalli.toml`, they do not touch the
  wizard and the MCP cannot add or remove them. Changing folders is editing the variable and restarting the MCP, not a reinstall.
* **Amendment 2026-11-03 — the harness declares the default, the engine does not persist it.** The literal
  `00-resources` stops being the contract's default and becomes `INDEXER_DIR`'s fallback.
  That list is **not** written to `tepochcalli.toml`, the wizard does not touch it and the server reads it from the
  process environment. Reason: the owner wants to change the default roots without editing the toml or
  re-running the wizard, and without giving state back to the engine (option B stays discarded: the toml
  may contain secrets and is not a record of an operation). The multi-root/dedup of §4.4 does not change.
* **Amendment 2026-11-03 (rev. 2) — the per-call override is retired.** `index_refresh` stops
  accepting `directories`: the set of roots is **exclusively** `INDEXER_DIR`. Reason: with the
  CocoIndex target one pass declares the complete state of the index, so accepting a
  subset ("index only `documentos/`") would **purge** the rows of the other roots — allowing it
  contradicted the rule that only the user changes the set. Moreover the delta is already memoized:
  rescanning the complete set costs only what changed, so no performance is lost.
  This ADR was **edited in place** —explicit owner exception to the rule of not re-editing an *Accepted* ADR—
  instead of creating an ADR-012 by his decision: the change only retires D32's override
  and does not re-litigate D41/D43/D47/D50/D51/D54/D62/D64/D65/D67.
* The report gains `roots` as an **additive** field (`{scanned, indexed, skipped, elapsed_ms, locked, roots}`):
  a new field does not break consumers; removing or renaming it does (ADR-005, Hyrum).
* Each pass **declares the complete set** of roots —the one fixed by `INDEXER_DIR`—; the index
  reflects that pass (the CocoIndex target reconciles the declared state). `rag_status` publishes
  `index.last_refresh_roots` —from the session, D42— in addition to `index.available_roots` (D67): the
  agent that wants to widen the scope asks what exists and what is indexed, and asks the user to
  edit the variable; it does not change it itself.
* **Atomic fail-fast (D65):** the N roots are validated **before** walking any of them. If one fails,
  none is indexed and the error names the bad root, those that do exist and the suggestions. An
  unrequested partial index is worse than an error: the user corrects and retries once, and
  `scanned == indexed + skipped` always describes a complete operation.

### 4.2 VAULT-relative `source_path` (D41)

`normalize_source_path` stops prefixing `00-resources/`: it returns the POSIX path relative to the
vault root (`materiales/a.pdf`, `documentos/a.pdf`, `00-resources/nota.md`).

* **Decisive reason:** with N roots, two different roots may contain the **same relative**.
  `materiales/a.pdf` and `documentos/a.pdf` only do not collide if the citation keeps the vault-relative path;
  the root-relative one would collapse both rows into `a.pdf` and the citation would stop locating
  anything.
* It is isomorphic to CocoIndex's `FilePath = base_dir + relative` model: the walk's `base_dir` is
  the requested root, and the citation is that same relative re-anchored to the vault. The difference is of
  **anchoring**, not of shape.
* It changes the `search` contract: `source_path`s stop starting with `00-resources/` except
  for material that truly lives there. It is a **breaking** change of the field, assumed by the
  owner; `path_filter` comes to be interpreted against the vault, not against the resource.

### 4.3 Sources: widened whitelist and native parsing (D43/D48/D50/D54)

* Whitelist: `md`, `markdown`, `txt`, `pdf`, `docx`, `pptx`, `xlsx`, `xls` — a single place to
  widen it (`WHITELIST_PATTERNS`), and `DocKind` mirrors the same closed set.
* `md/markdown/txt` are read in strict UTF-8 ⇒ `offsets_ref = "source"` (the slice of the original
  reproduces `text`). The rest is extracted with markitdown ⇒ `offsets_ref = "extract"` (the binary is not
  citation space). `offsets_ref_for` stays: `{md,markdown,txt} → "source"`, rest →
  `"extract"` (D50).
* **Explicit cost (D54):** markitdown extracts plain text, so a PDF loses the heading hierarchy
  ⇒ `heading` **null** in its citations. D13 already admits null; criterion 5 rests on
  `source_path` + offsets. It is not disguised with the file title: an invented heading is a
  false citation.
* `doc_kind` gains the new types as a text column (additive), with no schema migration.

### 4.4 Recursion, file-root and dedup (D46)

* Recursion already exists in the connector (`walk_dir(recursive=True)` + `**/*`); multi-root preserves it
  at any depth. No depth limit is added.
* A root may be a **loose file**: it is emitted as an entry without going through `walk_dir`
  (which throws `ValueError` if it is not a directory). The edge already validated that it exists and that its extension
  is whitelisted.
* Overlapping roots of the configured set (one inside another, or the same twice) are
  **deduplicated** before walking: without dedup, the same file would count twice and
  `scanned == indexed + skipped` would lie.

### 4.5 The symlink boundary is the VAULT (D47)

`classify_file` rejects the symlink whose resolved target leaves the **vault**, not the requested root.
With a single root both limits coincided; with N roots, a link from `documentos/` to
`materiales/x.pdf` is legitimate (both inside the vault and both indexable). The trust limit
of the system was always the vault (D16/B′); the root is a walking convenience.

### 4.6 Budgets (D51)

Binary documents stay **outside** the Δ<30 s and are measured separately: markitdown parses at
seconds per document and a 200-page `.docx` does not fit in the 50 md/txt budget. Two measures are
published —text Δ and document Δ— instead of one promise that breaks by itself.

### 4.7 Memo identity per root (D62)

Each root is materialized as `ContextKey[Path]` (a **stable** key per root), and every
`FilePath` of that root is built with `base_dir=` that key — **never** with a bare `Path`:
verified in pin `1.0.25`, `to_file_path` resolves a `Path` against the **process CWD**
(`connectors/localfs/_common.py:69-75`), so the memo key would depend on where the
server was launched. With the explicit key, moving the tree does not invalidate the index.

### 4.8 Existence and type at the MCP edge (D64)

Root validation (exists, is a directory or a file with a supported extension, inside the
vault, no `..`) lives in `paths.py`, **pure**, before touching disk. Verified reason:
`localfs.walk_dir` throws `ValueError("Path is not a directory: …")`
(`connectors/localfs/_source.py:109-110`); if the engine let it through, the `internal_guard` would
turn it into `INTERNAL` and the user who mistyped a folder would read "internal failure". At the
edge it is `VALIDATION_ERROR` with `details.suggestions` — the taxonomy does not grow (D39).

### 4.9 Ledger: what the connector ALREADY resolves (R1)

Verified against the `cocoindex==1.0.25` installed in the payload. **It is not reimplemented.**

| Verified fact | Source | Why we do NOT write it |
| --- | --- | --- |
| Excluded directories are **pruned**: they are not descended into | `_source.py:136-138` (`is_dir_included` before enqueueing) + `PatternFilePathMatcher` docstring | `**/.*` excludes the **subtree** ⇒ indexing the vault root does not traverse `.tepochcalli/venv/` (2.4 GB), `.obsidian/` or `.trash/`. No new patterns are needed |
| Symlink loops are cut with the ancestor chain `(dev, ino)` | `_source.py:113-145` | A visited-set of our own would be a worse duplicate: it does not know the inodes and does not cut the cycle before opening the directory |
| `PermissionError` is swallowed in silence (`continue`) | `_source.py:121-123` | It is already accounted as `unreadable_dir` in `source.unvisited_skips`; what is missing is **counting**, not traversing |

What is ours and is kept with its reason: whitelist and exclusions (product policy),
100 MB threshold and `SkipReason` (the connector offers neither size nor an error hook), the vault
symlink boundary, and citation normalization.

### 4.10 Confirmation

* **Golden-vault, `offsets_ref="source"`:** indexing `materiales/` produces rows with
  `source_path == "materiales/<file>"` and, reading that file from the vault,
  `text[char_start:char_end] == chunk.text` (F1 identity).
* **Golden-vault, document:** a `.docx` under `documentos/` produces rows with
  `doc_kind == "docx"`, `offsets_ref == "extract"` and `heading is None`; the slice of the **extract**
  reproduces `text`.
* **Impossible collision:** `materiales/a.md` and `documentos/a.md` in the same pass ⇒ two rows,
  two different `source_path`s; neither is lost.
* **Compatibility:** `index_refresh()` with `INDEXER_DIR` absent or empty ⇒ `roots == ["00-resources"]`
  and the same `scanned` as the previous version over the same vault.
* **Atomicity (D65):** `INDEXER_DIR="materiales,no-existe"` ⇒ `VALIDATION_ERROR` and the row count of
  the index **does not change**.
* **No override:** `index_refresh` accepts no roots; the retired `directories` **has no effect**
  (the SDK validates by signature and discards unknown keys ⇒ the tool indexes the configured
  set, with no error — fixed by test). The wire cannot change the set.
* **Never `INTERNAL`:** a nonexistent root, a file with an unsupported extension and a
  directory where a file was expected return `VALIDATION_ERROR` with
  non-empty `details.suggestions`.
* **Stable memo key:** two passes from different `chdir`s over the same vault ⇒ the
  second returns `indexed == 0` and `scanned == skipped`.
* **Pruning:** indexing the vault root produces no rows or skips under `.tepochcalli/venv/`,
  `.obsidian/` or `.trash/`, and time does not scale with their size.
* **Symlink:** a directory with a link to itself ends the walk (no own visited-set).
* **Dedup:** `INDEXER_DIR="00-resources,00-resources/sub"` ⇒ `scanned == indexed + skipped`
  and no duplicate entry.
* **`rag_status`:** exposes `index.available_roots` with the visible top-level directories and
  fits in <200 tokens.

## 5. Pros and Cons of the Options

### Option A — Roots declared in the environment, vault-relative citation (chosen)

* ✅ **Pros:** Zero state in the engine; changing folders is editing a harness variable; the citation locates the file even if there are N roots with the same relative; the wizard is untouched; the report declares what was indexed.
* ⚠️ **Cons:** The agent **cannot** widen or narrow the scope per call: any folder change requires editing `INDEXER_DIR` and restarting the MCP (rev. 2); `source_path` is a breaking change for `search` and `path_filter`; more validation cases (N roots, dedup).
* ⚖️ **Neutral:** The root stops being a product constant and becomes user configuration data.

### Option B — Persistent config (`index.roots` in the toml)

* ✅ **Pros:** The agent does not repeat arguments; one preference per vault.
* ⚠️ **Cons:** Hidden state: changing folders forces editing the toml or re-running the wizard (exactly what D32 eliminates); the index and the config can diverge unseen by anyone; `tepochcalli.toml` may contain secrets and must not be the record of an operation.
* ⚖️ **Neutral:** The file would have to be versioned in the wizard and migrated.

### Option C — Root-relative `source_path`

* ✅ **Pros:** It does not change the current `search` contract; citations are shorter.
* ⚠️ **Cons:** It collides with N roots (`materiales/a.pdf` and `documentos/a.pdf` become the same `a.pdf`); the citation stops locating the file and criterion 5 rests on an ambiguous identifier.
* ⚖️ **Neutral:** It would force an extra `root` field on every row to disambiguate — a pair where today one suffices.

### Option D — One LanceDB table per root

* ✅ **Pros:** Isolation: deleting a root is deleting its table; reindexing one does not touch the others.
* ⚠️ **Cons:** It multiplies the search cost (N ANN + N FTS + fusion across tables) and breaks the single ANN+FTS ranking that sustains <500 ms; global `top_k` requires mixing results from identical schemas; the table list is state to maintain.
* ⚖️ **Neutral:** Coherent if one day a root belonged to another user or another embedding policy; today it does not.

## 6. Consequences

* ✅ **Positives:** The user researches over their real structure (not only `00-resources/`); office documents enter with no conversion step; the agent discovers folders with `rag_status`; the citation remains a single locatable string; the incremental index is not invalidated by moving the vault.
* ⚠️ **Negatives / Risks:** The PDF loses the heading hierarchy (D54) — criterion 5 depends on `source_path` + offsets, not on the heading. Binary documents do not enter the 30 s Δ (D51) and a vault full of `.docx` will have slow, visible refreshes. **The set of roots is declared by the user**: the agent cannot widen or narrow it, and to index another folder `INDEXER_DIR` must be edited and the MCP restarted (rev. 2). The CocoIndex declarative target reconciles per pass, which is exactly the reason for not accepting subsets: a call with fewer roots would purge the others. Breaking `source_path`: `path_filter`s and prompts that assumed the `00-resources/` prefix must be reviewed.
* ⚖️ **Neutral:** The root moves from constant to user configuration; the §4.9 ledger becomes the mandatory reference before "optimizing" the walk; the whitelist and `DocKind` grow together or not at all.

## 7. Related Decisions

* **ADR-001** — same engine (CocoIndex): memoized incrementalism is what makes re-anchoring N roots cheap.
* **ADR-002** — LanceDB with no daemon: a single `chunks` table remains valid with N roots (option D discarded); nothing to start.
* **ADR-005** — the `ChunkReader`/`search` port consumes these citations: vault-relative `source_path` is the field that crosses the boundary and therefore the change is frozen here.
* **ADR-009** — document→Markdown converter: it remains the path of the **artifact**; this ADR is the path of the **index** (the converted `.md` is not indexed, the original is).
* **ADR-011** — dependency and single-embedder policy: widening formats adds no libraries (markitdown is already there); the §4.9 ledger complements its no-reinvention ledger.
* **D9.1** — folder convention: with multi-root, `00-resources/` stops being the only indexable one but remains `INDEXER_DIR`'s fallback (§4.1) and `add_source`'s destination.

## 8. Compliance and Review

* **Success metrics:** 0 responses with an ambiguous `source_path` over a vault with two homonymous roots; 0 `INTERNAL` for a mistyped root; text Δ p95 <30 s after the change; `scanned == indexed + skipped` in 100% of the suite's refreshes.
* **Next review date:** 2027-05-02
* **Revisit triggers:** The user asks to change the set of roots without restarting the MCP (editing `opencode.json` requires respawn) ⇒ evaluate hot-reloading the variable; ranking degrades as the number of roots grows ⇒ reevaluate D; a format appears that markitdown does not extract faithfully ⇒ reevaluate the whitelist, not the contract.

---
*Template based on [MADR v4.0](https://adr.github.io/madr/) and [Nygard's ADR format](https://cognitect.com/blog/2011/11/15/documenting-architecture-decisions).*
