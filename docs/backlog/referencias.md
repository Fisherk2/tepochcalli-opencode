# External references — §5 (R-001…R-022)

> Index and sources: [docs/BACKLOG.md](../BACKLOG.md). R-001…R-017 are not rewritten; R-018…R-022
> are the new sources of the 2026-12-01 console flow (stories in
> [wizard-cli-flujo-consola.md](wizard-cli-flujo-consola.md), decisions in
> [decisiones.md](decisiones.md)).

## 5. External references and research

Reference repositories of the converter (R-013 to R-016) and the rest of the sources consulted:

| ID | Source | What was consulted | URL / citation | Related [story ID / question ID] |
| ---- | ------- | ------------------- | --------------- | ---------------------------------- |
| R-001 | Opencode V2 docs | harness documentation (Agent component and general purpose) | <https://opencode.ai/v2/docs> | US-001, US-004 |
| R-002 | CocoIndex (GitHub) | one of the 5 RAG engine options | <https://github.com/cocoindex-io/cocoindex> | D-001 |
| R-003 | LEANN (GitHub) | one of the 5 RAG engine options | <https://github.com/StarTrail-org/LEANN> | D-001 |
| R-004 | LightRAG (GitHub) | one of the 5 RAG engine options | <https://github.com/HKUDS/LightRAG> | D-001 |
| R-005 | RAG-Anything (GitHub) | one of the 5 RAG engine options | <https://github.com/HKUDS/RAG-Anything> | D-001 |
| R-006 | PageIndex (GitHub) | one of the 5 RAG engine options | <https://github.com/VectifyAI/PageIndex> | D-001 |
| R-007 | CocoIndex docs | documentation read of the chosen engine; basis of the comparison table | <https://cocoindex.io/docs/> | D-001 |
| R-008 | Opencode MCP servers | how to configure an MCP in Opencode (in `obsidian-workspace/opencode.json`) | <https://opencode.ai/v2/docs/mcp-servers/> | US-003, US-006, US-005 |
| R-009 | Markdown converter (mcp/microsoft/markitdown) | Markdown converter as an additional tool | <https://github.com/mcp/microsoft/markitdown> | US-006, D-003 |
| R-010 | markitdown-mcp installation guide | converter installation guide | <https://mcp.directory/blog/markitdown-mcp-complete-guide-2026> | US-006, D-003 |
| R-011 | Opencode plugins | future plugin/tool to ensure use of the MCP and the RAG | <https://opencode.ai/v2/docs/build/plugins/> | US-005 |
| R-012 | codice-opencode | reference project with the same installation architecture and package manager (`template/`, bunx) | <https://github.com/Fisherk2/codice-opencode> | US-005, D-005, D-006 |
| R-013 | firecrawl/anydoc | Rust conversion engine, fallback of the converter | <https://github.com/firecrawl/anydoc> | US-H1 |
| R-014 | ofershap/mcp-server-anydoc | reference/fallback anydoc MCP | <https://github.com/ofershap/mcp-server-anydoc> | US-H1 |
| R-015 | microsoft/markitdown | incumbent converter | <https://github.com/microsoft/markitdown> | US-H1 |
| R-016 | codice-opencode `src/` | mapping of Codice modules to Rust (annex of §4) | <https://github.com/Fisherk2/codice-opencode/tree/main/src> | D-006, annex §4 |
| R-017 | tepochcalli-opencode | project repository; wizard link and contact info | <https://github.com/Fisherk2/tepochcalli-opencode> | US-H5 |
| R-018 | huggingface_hub tag `v1.33.0` | implementation of the in-process download: `src/huggingface_hub/_snapshot_download.py`, `file_download.py`, `constants.py` (no cross-process resume; `dry_run` for the real total) | <https://github.com/huggingface/huggingface_hub/releases/tag/v1.33.0> | US-V11, US-V13, D-012 |
| R-019 | huggingface_hub PR #4228 → #4306 | end of cross-process resume: the `1.33.0` cache does not resume in a new process; the download restarts from the beginning | <https://github.com/huggingface/huggingface_hub/pull/4306> | US-V13, D-012 |
| R-020 | Hugging Face Hub — live API, consulted 2026-12-01 | `mistralai/Mistral-Multimodal-Embed-1B`: 1.241.620.224 params, BF16 ≈ 2,48 GB, `embeddings` tag, `custom_code` (⇒ `trust_remote_code`), `lastModified` 2026-12-01 (⇒ mutable repo, SHA pinning mandatory); `Qwen/Qwen3-Embedding-8B`: 7.567.295.488 params, BF16 ≈ 15,1 GB in 4 shards, `text-embeddings-inference` tag, 4096 dims (⇒ full re-index; exceeds F1 RAM ≥ 8 GB); full MiniLM repo ≈ 4,62 GB versus ~470 MB of the weight (⇒ the % is computed with `dry_run=True`, never with the preset's `size_mb`) | <https://huggingface.co/mistralai/Mistral-Multimodal-Embed-1B> · <https://huggingface.co/Qwen/Qwen3-Embedding-8B> | US-V11, US-V13, D-012 |
| R-021 | Opencode docs — OpenCode Go console (embedding models) | API mode: endpoint `https://opencode.ai/inference/go/openai/v1/embeddings`, `Bearer $OPENCODE_API_KEY`; models `text-embedding-3-small`, `qwen3-embedding-8b`, `gemini-embedding-2` (the `qwen3-embedding-8b` example of V-12 is a Go ID, not an HF one) | <https://opencode.ai/docs/console/go/#embedding-models> | US-V12, D-012 |
| R-022 | dev-solve — HF download guide (DISCARDED) | discarded by the owner 2026-12-01: recommends `huggingface-cli` (renamed to `hf`) and the `hf_transfer` extra, nonexistent in huggingface_hub 1.33.0; it grounds no requirement | <https://dev-solve.com/posts/4076cec> | — (anti-reference of US-V13) |

Notes of 2026-12-01:

* **R-022 discarded:** recorded only as an anti-reference (do not use it in specs or code).
* **Recorded ambiguity:** the owner pasted the OpenCode Go URL twice; it is resolved as a single
  source (R-021). If the second paste intended to point to another page, R-021 must be split.
* **R-020:** shas and sizes measured against the live API on 2026-12-01; since `mistralai/...` is a
  mutable repo, any download requirement must pin the commit SHA before downloading weights.
