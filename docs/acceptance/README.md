# Acceptance evidence (Phase 6 — E2E Acceptance)

**Measured** evidence of the E2E acceptance of the 7 criteria of [BACKLOG.md](../BACKLOG.md): what was measured,
with what method, on what host and with what result. Each figure carries its command; what was not
measured is declared as such.

**It is not a diagnosis.** A diagnosis ([`docs/diagnosis/`](../diagnosis/README.md)) explains the
root cause of an issue; here acceptance evidence is published, even if along the way a
finding appears that ends up as debt.

**Evidence hierarchy (D8):** `measured > estimated > declared`. What was measured is published with its
method; what is estimated and declared is labelled and is never presented as a measurement.

| File | What it contains | BACKLOG.md criteria |
| --- | --- | --- |
| [protocol.md](protocol.md) | Protocol and thresholds: reference host, contrast filesystem, gaps per criterion, D9 gate | 1-7 (base of all) + D9 gate |
| [corpus.md](corpus.md) | Scale corpus 10 000 notes + 1 000 PDFs, with a reproducible hash manifest | 6 |
| [documents.md](documents.md) | Real cost of extracting binary documents with markitdown (30/335/1 313-page PDF) | 2 and 7 |
| [payload-refs.md](payload-refs.md) | Audit of the payload's 111 refs to skills/agents (0 orphans) | 1 + D9 gate |
| [search-scale.md](search-scale.md) | `search` at 10k/1k scale (p95) and ES/EN FTS index drift | 3 and 6 |
| [scale-ratio.md](scale-ratio.md) | 10 % vs 100 % arms: indexing Δ and `search` (ratio vs 2× bound), walk-only and fuseblk/NTFS-3G limit | 6 (+2 and 3) |
| [token-budget.md](token-budget.md) | Tokens per query with a real tokenizer: server payload (estimator vs real) and e2e total with the cited answer | 4 |
| [citations.md](citations.md) | F1 identity re-verified against the live file (`verify.py --spot-check`): reproducible-citation rate, exit 0/≠0 pair and read-only access to `db/` | 5 |
| [pdf-heading.md](pdf-heading.md) | Impact of D54 (TD-27): what part of the PDF citation with no `heading` belongs to the policy and what part to the extractor — 8 real PDFs, 6 303 chunks, the case "query whose only material is a PDF" and the recommendation **signed 2026-11-13** (D54 is reaffirmed) | 5 (diagnosis of the citation anchor) |
| [format-matrix.md](format-matrix.md) | Executable matrix of 9 formats (index vs converter) with `doc_kind`/`offsets_ref`/indexability/`source_path`, the `written_to` vs citation distinction, and the GAPs with their real message (`.doc`, `.ppt`, scanned PDF, `url` with no egress) | 7 |
| [no-interference.md](no-interference.md) | Criterion 1 on a vault **installed by the wizard**: `.obsidian/` byte-identical, 0 new ports (the two `ss -ltnp` lists published), 0 hidden litter, valid vault — with the guard's RED (`--fault obsidian` and `--fault port`) and the `00-Resources` / `00-resources` alias finding | 1 |

The acceptance runs are **measured evidence**: the `.json` files and the tables on these pages
record the paths as they were on disk when measured (the historical `00-Resources/` alias in
several of them) and **are not rewritten**. The canonical one since 2026-11-13 is `00-resources/`
(upper and lower case were different folders in the measured vault); see
[spec-vault-structure](../../specs/spec-vault-structure.md) §Amendment 2026-11-13.

If another acceptance phase arrives, this directory is split into subfolders `acceptance/phaseN/` so as not to mix evidence.

The method and thresholds protocol also lives in [TRD.md](../TRD.md) §6.1-§6.2 and the methodology
of the run in [WORKFLOW.md](../WORKFLOW.md) §Phase 6.
