# Base stories — §2 (US-001…US-010, US-H1…US-H4), §3 and §6

> Index and sources: [docs/BACKLOG.md](../BACKLOG.md). The text of these sections is the
> frozen snapshot of `docs/UH.md` (345 lines) migrated on 2026-11-19, without summary.
> US-H5…US-H11 (target TUI flow) live in [wizard-flujo-destino.md](wizard-flujo-destino.md);
> the 2026-12-01 console flow (US-V01…US-V18) in [wizard-cli-flujo-consola.md](wizard-cli-flujo-consola.md).

## 2. User stories

| ID | As [role] | I want [action] | So that [benefit] | Priority [high/mid/low] | Complexity [S/M/L] | Status [open/accepted/deferred] | Source [question N] |
| ---- | ---------- | ---------------- | ------------------- | ------------------------- | -------------------- | --------------------------------- | -------------------- |
| US-001 | researcher | an Obsidian vault that does not interfere with my flow and with numbered folders | work with notes and PDFs with automatic indexing of `00-Resources/` | high | M | accepted | UH §1 / C1, C2 |
| US-002 | researcher | incremental indexing of my materials | semantic queries with minimal token consumption | high | L | accepted | UH §1 / C2, C3 |
| US-003 | agent | the MCP server `tepochcalli-rag` | query the vector index from Opencode | high | M | accepted | UH §1 / C3, C4 |
| US-004 | user | Opencode V2 orchestrating the LLM with enriched context | cited answers about my sources | high | M | accepted | UH §1 / C5 |
| US-005 | user | an atomic, versioned Rust TUI wizard | install the workspace without interfering with the harness meta-configuration | high | L | accepted | Installation wizard |
| US-006 | user | a Markdown converter via MCP | convert my own resources or URLs to markdown and add them to the index | mid | M | accepted | UH §1 / C7 |
| US-007 | user | the wizard to manage dependencies automatically | start using the workspace without installing anything on the host | high | L | deferred | Q-003, Q-004 |
| US-008 | researcher | the 9 commands of the research workflow | cover definition, collection, evaluation, analysis, citations, drafting, review, dissemination and maintenance | high | L | accepted | Agent Workflow |
| US-009 | researcher | 5 primary agents with defined roles and permissions | delegate each phase of the workflow to a specialized agent | high | L | accepted | Agent Workflow |
| US-010 | agent | research skills installed locally | have research, OSINT, synthesis, graphics and Obsidian capabilities | mid | M | accepted | UH §skills (14 categories) |
| US-H1 | researcher | convert documents to Markdown with the same semantics as `local-doc-to-markdown` | reuse the known conversion with anydoc as fallback | high | M | accepted | H1 (2026-10-30) |
| US-H2 | user | conversion responses that do not flood the LLM context | keep ~200 tokens per conversion response | high | S | accepted | H2 (2026-10-30) |
| US-H3 | user | indicate which directory to scan or where to write the result | give direct scanning and conversion orders inside the vault | high | M | accepted | H3 / B′ (2026-10-30) |
| US-H4 | agent | a mirror skill of `local-doc-to-markdown` | decide when and how to convert without guessing | high | M | accepted | H4 (2026-10-30) |
| US-H5 | user | see version, state and embedder installation before acting | know what the wizard manages and what options I have | high | M | deferred | H5 (2026-11-18) |
| US-H6 | user | cleanly install the payload in my target workspace | have the `.tepochcalli/` runtime ready with `cocoindex` and `markitdown` | high | M | deferred | H6 (2026-11-18) |
| US-H7 | user | update a workspace with an older version | keep my work while the payload is updated | high | M | deferred | H7 (2026-11-18) |
| US-H8 | user | remove only the installer's artifacts | clean the workspace without touching my notes | mid | S | deferred | H8 (2026-11-18) |
| US-H9 | user | reinstall or change the embedder model without reinstalling the workspace | manage local models and API keys with hardware transparency | high | L | deferred | H9 (2026-11-18) |
| US-H10 | user | leave the wizard without changes | abort without materializing or modifying anything | low | S | deferred | H10 (2026-11-18) |
| US-H11 | user | the installer to close in a confirmed and friendly way | finish the operation with thanks to Tepochcalli | low | S | deferred | H11 (2026-11-18) |

The literal details of each story are preserved in the following subsections; the text of H1–H11 and of the workflow tables and diagrams is that of the original source, without summary. (Split 2026-12-01: subsections US-H5…US-H11 live in [wizard-flujo-destino.md](wizard-flujo-destino.md); the US-V01…US-V18 rows of the 2026-12-01 console flow, in [wizard-cli-flujo-consola.md](wizard-cli-flujo-consola.md).)

### US-005 — Installation wizard

We will use a TUI in the form of an atomic, versioned installer to download the Obsidian workspace, which will include everything mentioned above, developed in Rust.
For the purpose of not interfering with the meta-configuration of the development harness, I have a project with the same installation architecture with a package manager:

<https://github.com/Fisherk2/codice-opencode>

In it, the files that are installed are in a directory called `template/`, we will do the same, all the content in `obsidian-workspace/` will be installed to the user with the mentioned requirements

The `obsidian-workspace/` directory must mandatorily contain the following directories:

- `00-Resources/`: It is where the user must add their resources that must be embedded, we could leave it empty or with a markdown and a PDF with sample information to test the RAG, it is basically a placeholder
- `.opencode/`: It is where the harness will be configured, it must include the directory of skills, commands and agents (Soon a [plugin](https://opencode.ai/v2/docs/build/plugins/) or tool to ensure the use of the MCP)
- `opencode.json`: It is the general configuration file of the harness, only from your part, you are going to help me how to add the [MCP](https://opencode.ai/v2/docs/mcp-servers/) locally.
- `.<Directory with the name of the RAG engine>/`: It is where the RAG engine will be.
- `AGENTS.md`: It is the instruction file for the AI agents, which will serve as system prompt. In it must be established how to use the Vault, which tools to use and which resources to consult to give the user the best answer to their requests. It must prioritize first using the MCP that will be designed to connect the RAG engine with Opencode, afterwards it can use the remaining tools or other MCPs that the user may configure. This file may be modifiable by the user at will, so in that sense we cannot restrict its modification (For future implementations, we will leave this file only with a placeholder when we add a [plugin](https://opencode.ai/v2/docs/build/plugins/) or tool that can use the RAG with Opencode)

### US-007 — Dependency installation

Dependency management and its automatic installation by the wizard is raised in the cognitive debt (Q-003 and Q-004, §3): the user must not natively install dependencies on their host and the installer must be ready-to-use for Opencode. The source does not close these questions, so the story remains `deferred`; the channel and runtime decisions that are documented are recorded in §4.

### US-008 — Agent Workflow: 9 commands of the research workflow

To enrich the workspace workflow we have to design these commands and agents for the general research methodology

| Command | Methodological Phase | Description and Formal Purpose |
| :--- | :--- | :--- |
| `/rubric` | **Definition** | Generates the research matrix: defines the central question, objectives, scope, source inclusion/exclusion criteria and the methodology to apply. |
| `/research` | **Collection** | Runs the exhaustive search of information in authorized sources, extracting relevant data, citations and contexts according to the rubric. |
| `/validate` | **Critical Evaluation** | Analyzes the collected information to detect contradictions, biases, obsolescence and verifies the authority of the sources. Generates a data quality report. |
| `/synthesize` | **Analysis** | Structures the validated information into thematic axes, identifies patterns and generates the logical outline that will guide the drafting. |
| `/cite` | **Bibliographic Management** | Compiles, formats (APA, MLA, Chicago, etc.) and links all the references used, ensuring the traceability of each claim. |
| `/draft` | **Drafting** | Writes the initial document following the `/synthesize` outline, integrating the citations managed by `/cite`. |
| `/review` | **Refinement** | Simulates a peer review. Evaluates the draft for spelling mistakes, argumentative coherence, clarity and suggests substantive improvements. |
| `/transform` | **Dissemination** | Converts the research into specific requested formats: spreadsheet (CSV/Excel for data), Python notebook (Jupyter for analysis), presentation or mind map. |
| `/update` | **Maintenance** | Allows injecting new information or correcting specific data in the final document without having to restart the whole workflow. |

```mermaid
graph TD
    A[User: Define topic] -->|/rubric| B(Research Matrix)
    B -->|/research| C[Exhaustive Data Collection]
    C -->|/validate| D{Valid data with no contradictions?}
    D -->|No| C
    D -->|/synthesize| E[Structuring and Analysis]
    E -->|/cite| F[Bibliographic Reference Management]
    E -->|/draft| G[Initial Draft Writing]
    G -->|/review| H{Meets quality standards?}
    H -->|No: Corrections| E
    H -->|Yes| I[Validated Final Document]
    I -->|/transform| J[Multiple Outputs: CSV, Python, Markdown, PDF]
    I -->|/update| K[Punctual Content Update]

    style B fill:#e1f5fe,stroke:#01579b
    style D fill:#fff9c4,stroke:#fbc02d
    style H fill:#fff9c4,stroke:#fbc02d
    style I fill:#e8f5e9,stroke:#2e7d32
```

```mermaid
graph TD
    subgraph "Phases of the Systematic Review (Deep Methodology)"
        F1[1. Protocol Definition]
        F2[2. Exhaustive Literature Search]
        F3[3. Selection and Critical Evaluation]
        F4[4. Data Extraction and Synthesis]
        F5[5. Writing and Reporting]
        F6[6. Peer Review and Publication]
    end

    subgraph "Opencode Workspace Commands"
        C1(/rubric)
        C2(/research)
        C3(/validate)
        C4(/synthesize)
        C5(/cite)
        C6(/draft)
        C7(/review)
        C8(/transform)
    end

    F1 === C1
    F2 === C2
    F3 === C3
    F4 === C4
    F5 === C5
    F5 === C6
    F6 === C7
    F6 === C8

    style F1 fill:#f3e5f5,stroke:#4a148c
    style F3 fill:#f3e5f5,stroke:#4a148c
    style F6 fill:#f3e5f5,stroke:#4a148c
```

### US-009 — Primary Agents

| Primary Agent Name | Historical Justification | Purpose in the Workflow | Assigned Commands | Permissions |
| :--- | :--- | :--- | :--- | :--- |
| **Kukulkán**<br>*(General Agent / Orchestrator)* | In Maya mythology, he is the supreme god, creator and patron of knowledge, writing and wisdom. He acts as the primordial source of guidance and the bridge between the divine (the system) and the priests (the specialized agents). | He is the main interface with the user. He resolves general doubts, offers contextual suggestions, explains the state of the workspace and routes requests to the specialized agents without executing the research pipeline. | **None**<br>*(General interaction management and routing)* | **Read/Write (Context):** He can read the general state of the workspace to offer informed suggestions and make reviews. |
| **Nezahualcóyotl**<br>*(The Architect)* | Poet-king of Texcoco, recognized for his profound philosophy, his genius in hydraulic engineering and the codification of laws. He represents the strategic vision, structural design and logical order. | Defines the scope of the research, designs the methodology and structures the logical skeleton (outline) of the knowledge before its execution. | `/rubric`<br>`/synthesize` | **Read/Write (Planning):** He can create and modify planning documents (rubrics, outlines, structure plans). No access to the web or to final drafting. |
| **Pochteca**<br>*(The Explorer)* | Long-distance merchants of the Mexica Empire. Their secondary and most critical function was to act as the “eyes and ears” of the Tlatoani, gathering intelligence and data from distant territories without altering their own environment. | Navigates the web, searches for information and extracts raw data from external sources according to the strict parameters defined by Nezahualcóyotl. | `/research` | **Read-Only (Workspace) / Navigation (External):** Total access to MCPs and search tools, browsers and document readers. **Strictly no write permissions** in the user's workspace. |
| **Chilam**<br>*(The Auditor)* | Title of the Maya high priest and prophet. The *Chilam Balam* were the sacred books where these sages compiled, validated and preserved historical, astronomical and medical knowledge, filtering the truth. | Evaluates data quality, detects contradictions, formats bibliographic citations and performs peer review of the content to ensure its veracity and coherence. | `/validate`<br>`/cite`<br>`/review` | **Read (Total) / Write (Audit):** Reads all data and drafts. He can only write to audit log files, citation databases or review notes. |
| **Tlacuilo**<br>*(The Engineer)* | The Nahuatl scribe and craftsman (*tlacuiloa*: writing/painting). He was the master of formats, pigments and physically shaping knowledge in the codices, adapting it to the material (stone, amate paper, skin). | Materializes the research. Writes the final text, formats the documents and transforms the data into the requested technical artifacts (Markdown, CSV, Python notebooks). | `/draft`<br>`/transform`<br>`/update` | **Read/Write (Workspace):** Exclusive permissions to create, overwrite and modify the final files in the workspace (documents, spreadsheets, code). No access to web navigation. |

### US-010 — Research skills (14 categories)

For the skills, we need you to load the `find-skills` skill to find the most appropriate skills:

- Research
- Research
- Exhaustive OSINT search for information and resources
- Critical selection and evaluation
- Data extraction and synthesis
- Research writing and reporting
- Research protocol definition
- Peer review
- Data transformation to spreadsheets
- Data plotting and analysis (Jupyter Notebook and R)
- LaTeX
- Obsidian Vault Administration
- Markdown Syntax
- Mermaid, Graphviz and PlantUML diagrams

Install the skills locally, not globally, in the project and move what was downloaded to the `obsidian-workspace/.opencode/skills` directory.

Check that there are no redundant or duplicated skills.

### Markdown conversion stories + tepochcalli-mcp skill (2026-10-30)

### US-H1 — anydoc parity

As a researcher I want to convert documents to Markdown with the same semantics as the `local-doc-to-markdown` skill.

- The tool exposes `convert_document(path[, output_path, format])`, `convert_base64` and `list_formats` with the same semantics as `local-doc-to-markdown`.
- Bulk conversion writes to disk via `output_path` and only a summary travels over the wire.
- anydoc acts as the FALLBACK of the converter.
- Scanned document with no text layer ⇒ “OCR not supported” response.

### US-H2 — Summary-only

As a user I want conversion responses that do not flood the LLM context.

- The tool returns only `{written_to, source_uri, bytes/chars, preview≤500, truncated}`.
- Approximate cost of ~200 tokens per response.
- Source failure ⇒ `SOURCE_UNREACHABLE` with a solution guide, no partials to the LLM.

### US-H3 — Parameterized directories

As a user I want to indicate which directory to scan or where to write the result.

- “Scan `sources/` and index” and “convert `prueba.docx` to `convertidos/prueba.md`” work as direct orders.
- `00-Resources/` remains the default convention when no other directory is indicated.
- Fisherk2 decision (2026-10-30, by question tool): **B′ — boundary = the full vault, nothing outside.** The converter scans/writes in ANY directory of the vault, never in external directories; outside the vault ⇒ typed error (`VALIDATION_ERROR`, same D16 style). `00-Resources/` remains the default convention for indexable sources (MCP-first/D9.1); writing with an explicit `output_path` can point to any internal vault path. The extension of the D16 domain to the OUTPUT of the converter is formalized as a spec amendment (`spec-markitdown` §Security + `spec-mcp-server` §Security, whose D16 wording remains pending FTR) or a new ADR when it lands in Phase 3.5 — the stories are implemented in that phase.

### US-H4 — Skill `tepochcalli-mcp`

As an agent I want a mirror skill of `local-doc-to-markdown` to decide when and how to convert.

- The skill includes Tools, Workflow, Defaults, Error, Rules, decision table, fallback and summary-only.
- It lands local-first; the frozen payload (`obsidian-workspace/`, Phase 4/5) is not touched.
- Full catalog of tools the skill must index (converter = H1 target state; the standalone was retired — see `spec-markitdown.md:58`):

| MCP / server | Tool | What it is for |
| :------------- | :--- | :------------- |
| `tepochcalli-rag` | `search` | Cited semantic search over the index |
| `tepochcalli-rag` | `index_refresh` | Re-index deltas (only new/modified files) |
| `tepochcalli-rag` | `add_source` | Convert URI→markdown, write to `00-Resources/` and index |
| `tepochcalli-rag` | `rag_status` | Embedder and index diagnostics |
| markitdown converter (H1 target) | `convert_document` | Convert by path (`path` + `output_path`; the MCP writes to disk) |
| markitdown converter (H1 target) | `convert_base64` | Convert bytes already in context (requires `format` or name) |
| markitdown converter (H1 target) | `list_formats` | Query supported formats |
| fallback | anydoc | Only if the own converter fails |

- The Tools section of the skill lists the full catalog above with a decision rule per tool (when to use each one without guessing); every future project MCP/tool must be added to that table (single source of truth for the agent).

## 3. Open questions and answers

| ID | Question | Answer | Asked by | Resolved [yes/no] | Date | Affects [story ID] |
| ---- | --------- | ------- | --------- | ------------------- | ----- | ------------------- |
| Q-001 | What package manager do you recommend I use? in the repository you provided me, I have used bunx since the installer works with Typescript, but I would like to know if I can use the same, pnpm, or cargo. | Single channel `uvx tepochcalli` (ADR-014, Accepted 2026-11-19; refresh `uvx --refresh tepochcalli`), replacing bunx/pnpm/cargo; published on PyPI: `0.1.0b1` (2026-11-24), `0.1.0b2` (2026-11-25) and `0.1.0b3` (2026-11-25, latest). | Fisherk2 | yes | 2026-10-21 | US-005, US-H5 |
| Q-002 | In case of using cargo, what extra conditions must I meet to use its package manager? Must I register on some website to host the package as is done with Bunx with npmjs? | Moot: the doubt arose from cargo, a channel retired by D-005/ADR-014; hosting moved to PyPI (package `tepochcalli`, owner Fisherk2), so there is no cargo registration to answer about. | Fisherk2 | yes | 2026-10-21 | US-005, US-H5 |
| Q-003 | Both the MCP and the RAG engine itself may contain or be, in itself, a dependency. What can we do to manage dependencies when the user installs the workspace? My intention is to avoid as much as possible that the user has to install dependencies natively on their host, preferably as is done with .venv when developing with Python, but neither should the user have to run extra commands to start using the workspace. | uv + isolated venv at `<vault>/.tepochcalli/venv/` with pinned deps (`uv sync --frozen`); ADR-004 and ADR-017: the user installs neither Python nor dependencies on the host. | Fisherk2 | yes | 2026-10-21 | US-007 |
| Q-004 | Can we make the installation wizard manage the dependencies that are installed automatically without the user intervening or manually installing the dependencies needed to run the MCP or the RAG engine? The installer must be ready-to-use for Opencode. Is it possible that the wizard performs that installation including the dependencies or will we have to establish in the project README the extra step of installing the dependencies in a safe environment (or directly on the host)? I mention this in case the previous point cannot implement a virtual and safe environment | Yes: F4/F5 install and validate managed Python, venv and dependencies, and F8 leaves the MCP pointing at the venv; the user's only step: `uvx tepochcalli`, no extra step in the README. | Fisherk2 | yes | 2026-10-21 | US-007 |
| Q-005 | The MCP — in which directory would we be adding it in `obsidian-workspace/`? Inside `.<Directory with the name of the RAG engine>/`? If so, I would like that directory to be divided into 2, one for the mcp, another for the RAG engine. It is not an option to create a directory called `.mcp/` or similar at the root of the `obsidian-workspace/` directory so that the end user does not manipulate its content. | Yes: `.tepochcalli/mcp/tepochcalli_mcp/` (server) and `.tepochcalli/flow/tepochcalli_flow/` (engine), under the engine-neutral hidden directory D2 of spec-vault-structure; there is no `.mcp/` at the root (verified in checkout and `git ls-files`). | Fisherk2 | yes | 2026-10-21 | US-003, US-005 |
| Q-006 | How can we manage embeddings so that it processes documents in the RAG? Where can we make the user configure and place their local models for embeddings? Is it possible to do it in a directory called `.<Directory with the name of the RAG engine>/models`? if so, is it possible to create a configuration file where the user can add an API key for external embedding models? If the model is local, what would be the minimum requirements for the user to be able to use the workspace? | Yes: local models in `.tepochcalli/models/` from `presets.toml`, external API key by `env_name_api_key` and elective `[embedding].device` applied to indexing and search (ADR-015). | Fisherk2 | yes | 2026-10-21 | US-H9 |

> Status reviewed 2026-11-25 against ADRs, code and the public PyPI registry: the six questions are closed.
> What remains open is operational (Windows/clean VM and real Change Embedder e2e), not conceptual; it is recorded in `docs/TECH_DEBT.md`.

The following questions are my doubts about how we have to run the project, the user experience and how the installation wizard will present itself:

The questions arose in the “Cognitive debt” section of the source: “I would like you to answer these questions first before making concrete decisions and continuing, research on the web to provide me with up-to-date answers.”

## 6. FAQs

No FAQs yet: the source contains no frequently asked questions with a stable answer. Open questions and their answers (or their `pending` status) are in §3.

| ID | Question | Answer | Last reviewed |
| ---- | --------- | ------- | -------------- |
| — | No FAQs with a stable answer in the source; see the questions of §3 | — | 2026-11-19 |
