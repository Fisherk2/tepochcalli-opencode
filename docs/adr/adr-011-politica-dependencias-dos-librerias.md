# ADR-011: Fix the dependency policy in two libraries with a no-reinvention ledger

* **Status:** Accepted (2026-11-03)
* **Date:** 2026-11-02
* **Decision Makers:** Product Owner (repo owner), Architect
* **Consulted:** Installed backend (`cocoindex==1.0.25`, `markitdown==0.1.9`), `specs/spec-rag-engine.md` §Sources and `specs/spec-markitdown.md` §Format catalog (formerly tasks/plan.md §2.1-§2.2 and §5.6)
* **Informed:** Maintainers of the flow and the MCP `tepochcalli-rag`, author of the wizard (ADR-003/004)
* **Traceability:** docs/BACKLOG.md (criteria 1-7), specs/spec-rag-engine.md (D53/D58-D62), specs/spec-mcp-server.md, specs/spec-embeddings.md (D59), specs/spec-markitdown.md (D55), this ADR §§4.2-4.7 (D52-D63; formerly tasks/plan.md D52-D56/D58-D63), docs/TECH_DEBT.md TD-16 (D56)

## 1. Context and Problem Statement

The payload venv occupies 2.3 GB and drags two complete stacks the product does not use: `docling`
(with `opencv` and `rapidocr`) stopped being the engine's extractor, and `markitdown-mcp` was used only for
its library, with the `[all]` extra pulling in audio, video and Azure parsers that are never invoked.
How is a rule fixed that prevents every future revision from fattening the venv again, and that also
writes down why the project's own code around the backend is not "duplication to be removed"?

## 2. Decision Drivers

* Installation and disk cost for the user (`docs/TRD.md` budgets 1-2 GB of venv).
* Peak RSS of the Δ cycle, competing with Obsidian on the same 8 GB machine.
* Attack surface: every format parser is an untrusted-input decoder.
* One library per responsibility: a RAG engine and a document→markdown extractor.
* R1 of AGENTS.md: do not reinvent what the backend already gives; and conversely, do not delete what the
  backend does not give.
* The index must be invalidated when **our** parsing or chunking logic changes, not only the file.
* The binary that indexes and the one that embeds the query must be the same (criterion 5: correct citations).
* No daemons or watchers (ADR-002).

## 3. Considered Options

* **Option A:** Two functional libraries (`cocoindex[lancedb,sentence-transformers]` +
  `markitdown[...]`), plus what they drag in, with an **explicit ledger** of what is delegated and what
  is kept with its reason.
* **Option B:** Keep `markitdown[all]` for convenience, accepting all the extractors.
* **Option C:** Keep `docling` as the quality PDF extractor (heading hierarchy).
* **Option D:** Write our own extractor over `pypdf`/`python-docx` to not depend on
  `markitdown`.

## 4. Decision Outcome

**Chosen option:** A. It delegates everything the backend does well (parsing, chunking, memoization,
index writing) and keeps —documented— only what the backend does not offer; any
new dependency requires a new ADR.

### 4.1 Confirmation

* `uv tree` (from `.tepochcalli/`) **does not show** `docling`, `docling-ibm-models`, `torchvision` or
  `markitdown-mcp`; the command fails the gate if they appear.
* `uv run python -c "import markitdown, importlib.metadata as m; print(m.version('markitdown'))"`
  prints `0.1.9` with the new lock, with no network.
* `du -sh venv/` ≤ **1.95 GB** and `uv lock --check` + `uv sync --frozen` green.
* `grep -rn "litellm\." mcp/ flow/` returns nothing; `pyproject.toml` declares `litellm` **only** in
  `[tool.uv] constraint-dependencies`.
* Change-detection test: edit `parsers.extract_text`, rerun the refresh and check that the
  file is re-indexed (today it is not: the memo goes silently stale).
* Single-embedder test: `write` and `read` resolve **the same path** of model (`Path.resolve()`).
* PR review: any new dependency without rectified ADR-011 ⇒ change rejected.

### 4.2 The golden rule (D52)

Two **functional** libraries and nothing else on our own account:

| Library | Role | What it drags in |
| --- | --- | --- |
| `cocoindex[lancedb,sentence-transformers]==1.0.25` | The engine: walk, memo, chunking, index writing | `torch` (pinned CPU), `lancedb`, `pyarrow`, `sentence-transformers` |
| `markitdown[docx,pptx,xlsx,xls,pdf]==0.1.9` | The document→markdown extractor | `mammoth`+`lxml`, `python-pptx`, `openpyxl`, `xlrd`, `pdfminer.six`+`pdfplumber`, `pandas`+`numpy` (the last two via the `xlsx`/`xls` extras; verified in the installed `METADATA`) |

Plus the two that are contract or platform, not product functionality: `mcp==2.3.0` (the wire) and
`torch==2.14.1` (CPU index pin; without a direct declaration uv drags in the ~5 GB CUDA stack).
Any other dependency requires a **new ADR** justifying it; the rule is not relaxed "because it is
small".

### 4.3 Extractor and formats (D53, D54, D55)

* **D53 — `docling` out:** the engine already parses with `markitdown` (D48). Saving **≈225 MB**
  (`opencv` 153, `docling_parse` 33, `rapidocr` 32) and **≈2.0 GB of peak RSS** in the Δ cycle.
  `torchvision` leaves with it (only `docling-ibm-models` brought it, −7 MB).
* **D55 — `markitdown-mcp` out:** we only used the **library**; the server contributed ~2 MB plus
  `starlette`/`uvicorn` and a second MCP process that the payload no longer registers. Granular
  extras `[docx,pptx,xlsx,xls,pdf]` instead of `[all]`: **−125 MB** (Azure 63,
  `speech_recognition` 43, YouTube 3, `pydub`/`olefile`).
* **D54 — the PDF loses the heading hierarchy:** `markitdown` extracts plain text, so
  `heading` becomes **null** in PDF citations. It is an **asserted and measured-at-the-FTR cost**, not a
  side effect: criterion 5 rests on `source_path`, `doc_kind` and the character offsets
  (`offsets_ref="extract"`), not on the heading. Recovering the hierarchy (docling or another extractor)
  requires reverting this ADR with a new one that pays the 225 MB and the 2.0 GB of RSS.

### 4.4 Change detection on our own logic (D58, D60)

* **D58:** `extract_text`, `chunk_document` and the citation helpers are decorated with `@coco.fn` (without
  `memo=True`). Without the decorator, a helper is **invisible** to the fingerprint: changing the parser does **not**
  invalidate the file memo and the index goes silently stale — a real bug, not an
  aesthetic precaution. With the decorator, the logic enters the memo identity.
* **D60:** `@coco.fn.as_async` instead of manual thread hops, and **batching** of embeddings per the
  op. The server event loop is not blocked during the refresh, and batching is the backend's, not
  our code.

### 4.5 A single embedder (D59, D61)

* **D59:** write and read use **the same** implementation,
  `cocoindex.ops.sentence_transformers.SentenceTransformerEmbedder`, and the model is referenced by
  **materialized local path** `<models>/<slug>@<sha>/`. The bug it closes: today write uses the op without
  `revision` (⇒ "main") and read uses `SentenceTransformer(revision=MODEL_REVISION)`; if upstream
  moves `main`, the binary that indexes and the one that embeds the query **are not the same file** and the
  vector space misaligns with no visible error. The op accepts "name **or path**" ⇒ the local path
  is the pin, without inventing an API. Missing snapshot ⇒ `E_MODEL_INVALID` with guidance; **never** a
  silent download of another model.
* **D61:** **no** per-chunk embedding memo. The cost is quantified: ~6 KB/vector ⇒ ~600 MB
  per 100k chunks to cover rare reruns, when the per-file memo already covers the steady case. The
  chunk is re-embedded when the file changes; it is cheaper than maintaining a coherent cache.

### 4.6 LiteLLM as a feature, not a direct dependency (D56)

`litellm` leaves `dependencies`; the op `cocoindex.ops.litellm.LiteLLMEmbedder` supplies it via
`cocoindex[litellm]` and our code stops calling it. The cocoindex extra declares
`litellm>=1.81.0` **with no ceiling**, so simply removing the declaration would leave uv resolving the
compromised series: the security pin is expressed as a resolution constraint, not as a
dependency —`[tool.uv] constraint-dependencies = ["litellm>=1.106.2,<1.107.0"]`
(GHSA-92x9-889m-jgmw)— reaching the **whole** graph. The ~129 MB stay (the op needs the
package); what disappears is our declaration and our code. The op additionally provides retries with
backoff (1 s, ×2, 30 s cap) inside a `timeout` window of 10 min ⇒ **closes TD-16**.

### 4.7 No-reinvention ledger (D63)

No future revision may "optimize" one of these pieces toward the backend without reading this table:

| We keep | Why it is NOT delegated |
| --- | --- |
| The ANN + FTS + RRF fusion reader (`adapters/lancedb_reader.py`) | The cocoindex connector is **write-only**: there is no search API. Without our own reader there is no `search`. |
| `heading_before` and the citation metadata (`citation.py`) | CocoIndex does not produce `heading`: it delivers chunk text and offsets, not the document structure. |
| The typed skips (`SkippedSource`, `source.py`) | The connector swallows broken and unreadable files **in silence**; with no typed reason the user does not know what was left out. |
| `paths.py` (D16/B′ boundary) | It is the only gate for `file:` and for roots; the connector validates neither containment, type nor extension. |
| `write_atomic` (idempotent converter writing) | `declare_file` is *target state* of the index, not an atomic write with on-disk idempotency. |
| The token estimator (`budget.py`, `chars/4 + 25`, 1600 ceiling) | There is no backend equivalent: the budget is a wire contract (criterion 4). |
| The absence of watchers | ADR-002 forbids them: `localfs` live-watch would open a resident process. |

**Method:** each row was verified by reading the **installed** backend (`cocoindex==1.0.25`,
`markitdown==0.1.9`), not from memory or the PyPI documentation. If a future version gains the
capability (e.g. a search API in the connector), an ADR is opened that adopts it and **deletes** our
piece; until then, the row is the reason for the code to exist.

## 5. Pros and Cons of the Options

### Option A — Two libraries + ledger (chosen)

* ✅ **Pros:** venv 2.3 GB → **≈1.95 GB** (−350 MB, 624 → ~560 packages) and −2.0 GB of peak RSS;
  one library per responsibility; the attack surface shrinks to the formats the
  product offers; the ledger prevents our own code from being deleted by mistake and from being added excessively.
* ⚠️ **Cons:** the ledger must be maintained; the policy is narrow and sometimes one must say "no"
  to a comfortable library; the saving (350 MB) is real but modest against the 1.95 GB that remain.
* ⚖️ **Neutral:** the extractor becomes a third-party dependency with versioned output.

### Option B — `markitdown[all]`

* ✅ **Pros:** zero decisions: any format enters without touching the pyproject.
* ⚠️ **Cons:** **−125 MB** of extractors that are never invoked (Azure 63, `speech_recognition` 43,
  YouTube 3, `pydub`/`olefile`), and each one is an unused untrusted-input decoder:
  pure attack surface. Moreover it contradicts the rule that the format catalog is curated
  data.
* ⚖️ **Neutral:** adding a new format would be free, but also invisible in review.

### Option C — Keep `docling`

* ✅ **Pros:** heading hierarchy in PDF and better table extraction.
* ⚠️ **Cons:** **≈225 MB** (opencv 153, docling_parse 33, rapidocr 32) and **≈2.0 GB of peak RSS** in
  the Δ for a hierarchy that criterion 5 **does not require**; two parsing paths producing different text
  for the same file (the index and the converter's `.md` would stop coinciding).
* ⚖️ **Neutral:** the cost is measured and accepted (D54); reverting requires an ADR.

### Option D — Own extractor (`pypdf`/`python-docx`)

* ✅ **Pros:** minimal surface and total control of the extracted text.
* ⚠️ **Cons:** reinventing the wheel (R1): we would lose the five formats `markitdown` already covers and
  maintenance of each parser would be ours, forever, across every version of every format.
* ⚖️ **Neutral:** no advantage that A does not already have.

## 6. Consequences

* ✅ **Positives:** lighter and faster installation; less RSS competing with Obsidian; a single
  parsing path ⇒ the indexed text and the converted `.md` coincide; TD-16 closed; the
  embedding misalignment bug disappears by construction.
* ⚠️ **Negatives / Risks:** **the PDF loses the headings** (`heading` null; cost asserted in the
  FTR); **a new format requires an ADR** (there is no "I add the extra and done"); the extractor is from
  third parties and **may change its output between minor versions** (OM-3: `MarkItDown().convert` and
  `result.markdown` are anchored against the installed source, never against memory); no OCR (out of
  v1 scope) and no audio/video, which are now not even installed.
* ⚖️ **Neutral:** the format catalog becomes curated data (`list_formats`), not the lock's
  extras list.

## 7. Related Decisions

* **ADR-001** — the engine is cocoindex; this ADR fixes what is delegated to it and what is not (D63).
* **ADR-002** — no daemon: hence the watchers row of the ledger.
* **ADR-004** — uv + venv + lockfile: the vehicle where the diet and the `constraint-dependencies` apply.
* **ADR-006 / ADR-007 / ADR-008** — the embedding model and its selection; D59 materializes them as a
  stable local path, and the provenance (`<slug>@<sha>`) is the one the config already declared.
* **ADR-009** (in-process markitdown converter) and **ADR-010** (multi-root index and
  vault-relative citation) — written in the same milestone; they share with this ADR the rule of a single
  extraction library and the citation contract.

## 8. Compliance and Review

* **Success metrics:** venv ≤ 1.95 GB measured; 0 dependencies outside the rule without an ADR; Δ p95 < 30 s
  with the new peak RSS published; 0 embedding misalignment incidents; TD-16 closed.
* **Next review date:** 2027-05-02
* **Revisit triggers:** (a) criterion 5 comes to require headings in PDF; (b) a format the
  product needs is not covered by the granular extras; (c) `cocoindex` gains a search API
  or an extraction API that empties a ledger row; (d) the real saving measured in T13 drifts from the
  1.95 GB budget.

## Amendment 2026-12-21 (beta.24 cycle) — partial supersession

Owner authorization 2026-12-21: partially outdated Accepted ADRs may be edited; original text above remains intact.

* **Superseded (values only):** the §4.2 pin values and the §4.6 `litellm` pin → [ADR-029](adr-029-refresco-pins-beta20.md) (beta.20 full refresh; current pins live in `obsidian-workspace/.tepochcalli/pyproject.toml`, including `[tool.uv] constraint-dependencies`).
* **Remains in force:** the two-library policy (cocoindex + markitdown), the no-reinvention ledger and the pin/refresh mechanism.

---
*Based on [MADR v4.0](https://adr.github.io/madr/) and Nygard's format.*
