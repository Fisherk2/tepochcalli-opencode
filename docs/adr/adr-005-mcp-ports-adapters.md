# ADR-005: Expose the RAG to the agent via MCP with ports/adapters contracts (`tepochcalli-rag`)

* **Status:** Accepted
* **Date:** 2026-10-21
* **Decision Makers:** Architect (/spec interview), Product Owner (user)
* **Consulted:** OpenCode V2 documentation on MCP servers; hexagonal ports/adapters pattern
* **Informed:** Authors of vault agents/commands, harness users
* **Traceability:** docs/BACKLOG.md ("MCP Server" layer), specs/spec-mcp-server.md, specs/spec-agent-workflow.md, ADR-001/002

## 1. Context and Problem Statement

OpenCode V2 (agent layer) needs to query the vector index built by CocoIndex (processing layer). If the agent imported the CocoIndex/LanceDB API directly, every engine or store change would break prompts, agents and flow. An explicit, stable boundary is required that also guarantees the output criteria: precise citations (criterion 5) and a budget of ≤2000 tokens per query (criterion 4).

## 2. Decision Drivers

* Stable contract between agent and engine: the engine (ADR-001) must be interchangeable without touching the harness.
* OpenCode V2 supports local MCP servers (stdio) configured in `opencode.json` under `mcp.servers`.
* Tool contracts must fix the token budget and the citation shape (not leave it to the model's discretion).
* No exposed network: local stdio transport, coherent with ADR-002 (no ports).
* "MCP-first" rule in the vault's AGENTS.md: the agent must prefer these tools over reading raw files.

## 3. Considered Options

* **Dedicated MCP server `tepochcalli-rag`** (adapter layer): three tools with a fixed contract — `search(query, top_k=5, path_filter?)`, `index_refresh()`, `add_source(uri, subdir?)` — over local stdio transport.
* **OpenCode V2 plugin** that injects RAG context automatically: couples the harness lifecycle to the engine; BACKLOG.md documentation foresees it only as a future evolution (the AGENTS.md would then become a placeholder).
* **CLI tool invoked by the agent via bash** (e.g. `tepochcalli search --json`): works, but without a tool schema the model reinvents flags and parses text; worse budget/citation guarantees.
* **Local HTTP server with REST**: exposes a port and a daemon — contradicts Obsidian-safe (ADR-002) and adds a service lifecycle.

## 4. Decision Outcome

**Chosen option: MCP server `tepochcalli-rag` with ports/adapters contracts.** The three D6 tools are the system's *ports*; CocoIndex+LanceDB are the internal *adapter*. The `search` contract always returns chunks with `{text, source_path, heading, char_start, char_end, score}` — the precise citation is structural, not optional — and the server is responsible for trimming `top_k`/size so as not to exceed ~1600 context tokens per response (margin over the 2000 limit). Local stdio satisfies zero-port. The plugin is documented as the natural future migration of the same contract.

### 4.1 Confirmation

* Phase 2 of docs/WORKFLOW.md: OpenCode connects the server, `search` returns citable chunks in <500ms and fixtures assert the token budget.
* Changing the vector target (ADR-002) or the engine (ADR-001) does not require modifying tool schemas or `opencode.json` beyond `command`.

## 5. Pros and Cons of the Options

### MCP `tepochcalli-rag` (chosen)

* ✅ **Pros:** Typed schemas that the harness validates; token budget and citations guaranteed on the server (a single place); portable between harnesses that speak MCP; stdio with no ports; versionable contract alongside the vault.
* ⚠️ **Cons:** The server must be built and maintained (debt recorded in TECH_DEBT: cocoindex-code only covers code search, not vault RAG); process overhead per session.
* ⚖️ **Neutral:** RAG domain knowledge lives in `.tepochcalli/mcp/`, outside prompts.

### OpenCode plugin

* ✅ **Pros:** Deeper integration (automatic context injection, fewer instructions in AGENTS.md).
* ⚠️ **Cons:** Couples the product to a specific harness at an early stage; the V2 plugin API is still moving.
* ⚖️ **Neutral:** Decided as a post-v1 evolution (BACKLOG.md anticipates it).

### CLI via bash

* ✅ **Pros:** Zero MCP infrastructure.
* ⚠️ **Cons:** No schema contract; the model may omit citations or truncate badly; latency per process per invocation.
* ⚖️ **Neutral:** —

### Local HTTP REST

* ✅ **Pros:** Reusable from any client.
* ⚠️ **Cons:** Daemon + port + CORS/local security; violates non-interference and Obsidian-safe.
* ⚖️ **Neutral:** —

## 6. Consequences

* ✅ **Positives:** The engine and the store can be migrated (LEANN, pgvector) without rewriting prompts or agent configuration; contract tests run against a vault fixture with no LLM.
* ⚠️ **Negatives / Risks:** The server is a single point of failure of the communication layer → typed errors and degraded fallback (reply with `error.code`, never malformed free text); Hyrum's law: returned fields are frozen as contract — extensions additive only.
* ⚖️ **Neutral:** The vault AGENTS.md's "MCP-first" rule is the usage guarantee; a future plugin will replace it (TECH_DEBT).

## 7. Related Decisions

* ADR-001 — engine behind the adapter.
* ADR-002 — store read by the `search` port.
* ADR-004 — the server is packaged in the project venv.
* ADR-006 — the embedding configuration that the server reports in debug mode.

## 8. Compliance and Review

* **Success metrics:** 100% of `search` responses with structured citations; 0 queries exceeding 2000 tokens in fixtures; tool-call→response latency <500ms p95.
* **Next review date:** 2027-04-21
* **Revisit triggers:** OpenCode matures stable plugins → migrate MCP-first to a plugin keeping contracts; need for multiple engines → add an aggregating `search` port.

---
