# Tepochcalli: Obsidian workspace

<p align="center">
  <img src="docs/img/banner.png" alt="Tepochcalli — cited semantic search over your Obsidian vault">
</p>

<h3 align="center">Distributed Obsidian workspace using OpenCode with local RAG engine powered by CocoIndex, Markitdown and LanceDB.</h3>

<p align="center">
  <a href="https://github.com/Fisherk2/tepochcalli-opencode">
    <img src="https://img.shields.io/github/stars/Fisherk2/tepochcalli-opencode?style=social" alt="GitHub Stars">
  </a>
  <a href="https://github.com/Fisherk2/tepochcalli-opencode/actions/workflows/ci.yml">
    <img src="https://github.com/Fisherk2/tepochcalli-opencode/actions/workflows/ci.yml/badge.svg" alt="CI">
  </a>
  <a href="https://pypi.org/project/tepochcalli/">
    <img src="https://img.shields.io/pypi/v/tepochcalli?color=0076D6" alt="PyPI">
  </a>
  <a href="https://github.com/Fisherk2/tepochcalli-opencode/releases">
    <img src="https://img.shields.io/github/v/release/Fisherk2/tepochcalli-opencode?color=0076D6" alt="GitHub Release">
  </a>
  <a href="LICENSE">
    <img src="https://img.shields.io/github/license/Fisherk2/tepochcalli-opencode" alt="License: MIT">
  </a>
</p>

<p align="center">
  <a href="https://opencode.ai">
    <img src="https://img.shields.io/badge/OpenCode-%23000000?style=for-the-badge&logo=opencode&logoColor=ffffff" alt="OpenCode">
  </a>
  <a href="https://www.rust-lang.org">
    <img src="https://img.shields.io/badge/Rust-DEA584?style=for-the-badge&logo=rust&logoColor=ffffff" alt="Rust">
  </a>
  <a href="https://www.python.org">
    <img src="https://img.shields.io/badge/Python-3776AB?style=for-the-badge&logo=python&logoColor=ffffff" alt="Python">
  </a>
  <a href="https://docs.astral.sh/uv/">
    <img src="https://img.shields.io/badge/uv-46137D?style=for-the-badge" alt="uv">
  </a>
  <a href="https://github.com/Fisherk2/tepochcalli-opencode/actions">
    <img src="https://img.shields.io/badge/GitHub%20Actions-2088FF?style=for-the-badge&logo=githubactions&logoColor=ffffff" alt="GitHub Actions">
  </a>
  <a href="https://github.com/casey/just">
    <img src="https://img.shields.io/badge/Just-000000?style=for-the-badge&logo=just&logoColor=ffffff" alt="Just">
  </a>
  <a href="https://semver.org">
    <img src="https://img.shields.io/badge/semver-3F3F3F?style=for-the-badge&logo=semver&logoColor=ffffff" alt="semver">
  </a>
  <a href="https://gitdiagram.com/fisherk2/tepochcalli-opencode?utm_source=readme&utm_medium=badge"><img src="https://gitdiagram.com/diagram-badge.svg" alt="semver"></a>
</p>

<p align="center">
A production-grade workspace integrating researching and learning skills organized in slash commands and specialized agents to accelerate AI-assisted researching with RAG and semantic search approaches. Designed for students, researchers, and professionals who want consistent quality in AI-assisted Obsidian vaults.
</p>

---

## Features

<table width="100%">
  <tr>
    <td width="33%" valign="top" align="center">
      <br>
      <h3 align="center"><img src="https://api.iconify.design/boxicons/brain-filled.svg?color=%2355ffff" alt="" width="24" height="24">&nbsp; Skills</h3>
      <p align="center"><b>40</b> installed in the vault, including the dedicated <code>tepochcalli-mcp</code> decision catalogue.</p>
      <br>
    </td>
    <td width="33%" valign="top" align="center">
      <br>
      <h3 align="center"><img src="https://api.iconify.design/boxicons/terminal-filled.svg?color=%2355ffff" alt="" width="24" height="24">&nbsp; Commands</h3>
      <p align="center"><b>9</b> commands covering the full research methodology.</p>
      <br>
    </td>
    <td width="33%" valign="top" align="center">
      <br>
      <h3 align="center"><img src="https://api.iconify.design/boxicons/robot-filled.svg?color=%2355ffff" alt="" width="24" height="24">&nbsp; Agents</h3>
      <p align="center"><b>5</b> primary agents + <b>164</b> subagents = <b>169</b> in the payload.</p>
      <br>
    </td>
  </tr>
</table>

---

<details>
  <summary>Table of Contents</summary>
  <ol>
    <li><a href="#features">Features</a></li>
    <li><a href="#main-agents">Main Agents</a></li>
    <li><a href="#install--update--uninstall">Install / Update / Uninstall</a></li>
    <li><a href="#configuration">Configuration</a></li>
    <li><a href="#research-workflow">Research Workflow</a></li>
    <li><a href="#commands">Commands</a></li>
    <li><a href="#mcp">MCP</a></li>
    <li><a href="#limits">Limits</a></li>
    <li><a href="#troubleshooting">Troubleshooting</a></li>
    <li><a href="#acknowledgments">Acknowledgments</a></li>
  </ol>
</details>

---

## Main Agents

Five primary agents, named after figures from Mexican mythology, orchestrate the research cycle; each owns a fixed set of commands and permissions.

> **Model configuration:** Run `opencode models` to list available LLMs, or `/connect` inside the OpenCode TUI to add providers ([providers docs](https://opencode.ai/v2/docs/providers/)). The recommended models below are optional swaps (the defaults stay as shipped in `opencode.json`).

### Kukulkán — General Orchestrator

<table>
  <tr>
    <td width="30%" align="center" valign="top">
      <img src="docs/img/kukulkan.png" alt="Kukulkán" width="240" style="border-radius: 10px;">
      <br><sub><i>Keeper of interaction and routing.</i></sub>
    </td>
    <td width="70%" valign="top">
      Kukulkán is the general orchestrator and the main interface with the user: it resolves general questions, offers contextual suggestions, explains the state of the workspace and routes requests to the specialized agents without executing the research pipeline. Named after the supreme Maya deity, patron of knowledge, writing and wisdom, it may read and review the general workspace context.
    </td>
  </tr>
  <tr><td colspan="2"><b>Role:</b> <code>General orchestrator — interaction and routing</code></td></tr>
  <tr><td colspan="2"><b>Prompt:</b> <a href="obsidian-workspace/.opencode/agents/kukulkan.md"><code>.opencode/agents/kukulkan.md</code></a></td></tr>
  <tr><td colspan="2"><b>Default Model:</b> <code>opencode/big-pickle</code></td></tr>
  <tr><td colspan="2"><b>Recommended Models:</b> <code>big-pickle</code> <code>hy4-flash</code> <code>deepseek-v4.1-flash</code> <code>glm-5.3-flash</code> <code>qwen3.8-flash</code> <code>nemotron-3.5-lightning</code></td></tr>
  <tr><td colspan="2"><b>Model Guide:</b> Keep free <code>big-pickle</code> for trivial greeting/routing; for latency-sensitive orchestration prefer <code>hy4-flash</code> or <code>deepseek-v4.1-flash</code>, and use <code>qwen3.8-flash</code> or the low-cost <code>glm-5.3-flash</code> when the router must obey a strict tool/schema contract. A router benchmark found routed calls did not beat one strong single model; <code>big-pickle</code>/<code>hy4-flash</code>/<code>nemotron-3.5-lightning</code> are catalog defaults with specs unverified.</td></tr>
</table>

### Nezahualcóyotl — The Architect

<table>
  <tr>
    <td width="30%" align="center" valign="top">
      <img src="docs/img/nezahualcoyotl.png" alt="Nezahualcóyotl" width="240" style="border-radius: 10px;">
      <br><sub><i>Designer of the research plan and outline.</i></sub>
    </td>
    <td width="70%" valign="top">
      Nezahualcóyotl defines the scope of the research, designs the methodology and structures the logical outline of the knowledge before execution. Named after the poet-king of Texcoco, known for strategic vision and hydraulic engineering, it can create and modify planning documents (rubrics, outlines, structure plans) but has no web access and does not write the final draft.
    </td>
  </tr>
  <tr><td colspan="2"><b>Role:</b> <code>Architect — rubric, methodology and outline</code></td></tr>
  <tr><td colspan="2"><b>Prompt:</b> <a href="obsidian-workspace/.opencode/agents/nezahualcoyotl.md"><code>.opencode/agents/nezahualcoyotl.md</code></a></td></tr>
  <tr><td colspan="2"><b>Default Model:</b> <code>opencode/nemotron-3.5-lightning-free</code></td></tr>
  <tr><td colspan="2"><b>Recommended Models:</b> <code>nemotron-3.5-lightning</code> <code>gemini-4-neon</code> <code>qwen3.8-max</code> <code>kimi-k3.1-pro</code> <code>deepseek-v4-pro</code> <code>glm-5.3</code></td></tr>
  <tr><td colspan="2"><b>Model Guide:</b> Keep the free Nemotron for short rubric skeletons; escalate to <code>gemini-4-neon</code> (1M context) or <code>kimi-k3.1-pro</code> when the outline must hold many sources, and use <code>qwen3.8-max</code>, <code>deepseek-v4-pro</code> or <code>glm-5.3</code> for long, cost-controlled specs. The exact Nemotron variant is catalog-only with specs unverified.</td></tr>
</table>

### Pochteca — The Explorer

<table>
  <tr>
    <td width="30%" align="center" valign="top">
      <img src="docs/img/pochteca.png" alt="Pochteca" width="240" style="border-radius: 10px;">
      <br><sub><i>Collector of evidence from external sources.</i></sub>
    </td>
    <td width="70%" valign="top">
      Pochteca navigates the web, searches for information and extracts raw data from external sources under the strict parameters defined by Nezahualcóyotl. Named after the long-distance Mexica merchants who also served as the ruler's eyes and ears, it has full access to MCPs, search tools, browsers and document readers, with strictly no write permissions in the user's workspace.
    </td>
  </tr>
  <tr><td colspan="2"><b>Role:</b> <code>Web explorer — read-only workspace, external navigation</code></td></tr>
  <tr><td colspan="2"><b>Prompt:</b> <a href="obsidian-workspace/.opencode/agents/pochteca.md"><code>.opencode/agents/pochteca.md</code></a></td></tr>
  <tr><td colspan="2"><b>Default Model:</b> <code>opencode/mimo-v2.6-flash-free</code></td></tr>
  <tr><td colspan="2"><b>Recommended Models:</b> <code>mimo-v2.6-flash</code> <code>gemini-4-neon</code> <code>qwen3.8-flash</code> <code>claude-sonnet-5.5</code> <code>perplexity/sonar-pro-search</code> <code>google/deep-research-preview-04-2026</code></td></tr>
  <tr><td colspan="2"><b>Model Guide:</b> Keep the free default for routine lookups; use <code>gemini-4-neon</code>/<code>qwen3.8-flash</code> when many pages must fit in one pass, and for evidence that must survive citation checking use <code>claude-sonnet-5.5</code> or retrieval-native <code>perplexity/sonar-pro-search</code> / <code>google/deep-research-preview-04-2026</code>. A well-formatted cited report is not proof — sampled studies found unreachable citations and snippets that did not contain the attached fact; the exact Google deep-research catalog ID is spec-unverified.</td></tr>
</table>

### Chilam — The Auditor

<table>
  <tr>
    <td width="30%" align="center" valign="top">
      <img src="docs/img/chilam.png" alt="Chilam" width="240" style="border-radius: 10px;">
      <br><sub><i>Auditor of quality, citations and peer review.</i></sub>
    </td>
    <td width="70%" valign="top">
      Chilam evaluates the quality of the data, detects contradictions, formats bibliographic citations and peer-reviews the content to ensure its veracity and coherence. Named after the Maya Chilam Balam sages who compiled and validated knowledge, it reads all data and drafts and writes only to audit logs, citation databases and review notes.
    </td>
  </tr>
  <tr><td colspan="2"><b>Role:</b> <code>Auditor — validation, citations and peer review</code></td></tr>
  <tr><td colspan="2"><b>Prompt:</b> <a href="obsidian-workspace/.opencode/agents/chilam.md"><code>.opencode/agents/chilam.md</code></a></td></tr>
  <tr><td colspan="2"><b>Default Model:</b> <code>opencode/hy4-flash-free</code></td></tr>
  <tr><td colspan="2"><b>Recommended Models:</b> <code>hy4-flash</code> <code>gemini-4-neon</code> <code>glm-5.3</code> <code>kimi-k3.1-pro</code> <code>qwen3.8-flash</code> <code>claude-sonnet-5.5</code></td></tr>
  <tr><td colspan="2"><b>Model Guide:</b> <code>hy4-flash</code> is fine for fast sanity checks but has no published independent score; for real citation audits use <code>gemini-4-neon</code> or <code>claude-sonnet-5.5</code>, which lead claim-support/groundedness evaluations. Use <code>glm-5.3</code>/<code>kimi-k3.1-pro</code> when the hard part is missing evidence and <code>qwen3.8-flash</code> for rubric adherence, but same-case pinpoint mismatches are still missed often, so "verified" must require opening the source; GLM/Kimi evidence is family-level, not exact-variant.</td></tr>
</table>

### Tlacuilo — The Engineer

<table>
  <tr>
    <td width="30%" align="center" valign="top">
      <img src="docs/img/tlacuilo.png" alt="Tlacuilo" width="240" style="border-radius: 10px;">
      <br><sub><i>Writer of final drafts and output formats.</i></sub>
    </td>
    <td width="70%" valign="top">
      Tlacuilo materializes the research: it writes the final text, formats the documents and transforms the data into the requested technical artifacts (Markdown, CSV, Python notebooks). Named after the Nahua scribe-artisan (tlacuiloa: writing by painting), it has read/write access to the final workspace files and no web navigation.
    </td>
  </tr>
  <tr><td colspan="2"><b>Role:</b> <code>Writer — drafting, transformation and updates</code></td></tr>
  <tr><td colspan="2"><b>Prompt:</b> <a href="obsidian-workspace/.opencode/agents/tlacuilo.md"><code>.opencode/agents/tlacuilo.md</code></a></td></tr>
  <tr><td colspan="2"><b>Default Model:</b> <code>opencode/deepseek-v4.1-flash</code></td></tr>
  <tr><td colspan="2"><b>Recommended Models:</b> <code>opencode/deepseek-v4.1-flash</code> <code>opencode/kimi-k3.1-pro</code> <code>opencode/glm-5.3</code> <code>muse-wonder-1.0</code> <code>opencode/gemini-4-neon</code> <code>claude-sonnet-5.5</code></td></tr>
  <tr><td colspan="2"><b>Model Guide:</b> Keep the free default for first drafts; for final long-form polish use <code>kimi-k3.1-pro</code>, <code>muse-wonder-1.0</code> or <code>gemini-4-neon</code>, and for structured documents/explanatory prose use <code>claude-sonnet-5.5</code> or the cheap 1M <code>glm-5.3</code>. Exact-variant evidence for <code>muse-wonder-1.0</code>/<code>deepseek-v4.1-flash</code> is family-level.</td></tr>
</table>

Alongside them, **164 subagents** ship in the payload (**169 agent files** total), invoked via `task()` from a primary agent.

<p align="right">(<a href="#tepochcalli-obsidian-workspace">back to top</a>)</p>

---

## Install / Update / Uninstall

**Tepochcalli** is a Rust CLI that materializes the Obsidian workspace into a target vault atomically.

### Quick install

Requires [uv](https://docs.astral.sh/uv/getting-started/installation/) on the host and Python ≥ 3.11; the wizard bootstraps the pinned `uv` and a managed CPython.

```bash
uvx tepochcalli
```

> **Note:** preflight cancels before the first write with rollback if user are offline; exit **41** = cancelled, **42** = failure with leftovers.

From source (Rust 1.99.1):

```bash
cargo install --path crates/tepochcalli --locked
```

### Subcommands

| Command | Effect |
| --- | --- |
| `install` | Install the payload into the target vault |
| `update` | Replace payload files via atomic staging; backs up `tepochcalli.toml` and `opencode.json` to `.tepochcalli-backup-<UTC>/` |
| `config embedder` | Pick provider / model / device; `--confirm` required; rebuilds the index |
| `remove` | Remove the installer artifacts; `--confirm` required. |

### Flags

| Flag | Meaning |
| --- | --- |
| `--vault <dir>` | Vault directory (default: current directory) |
| `--payload <dir>` | Local payload tree (dev/tests) |
| `--payload-url <url>` + `--payload-sha256 <hex>` | Compatibility override for older releases: fetch a payload tarball at this URL and check its SHA-256; by default the payload ships **inside the uvx wheel** |
| `--non-interactive` | Never prompt; a missing answer is a typed error. The dependency gate is auto-accepted with a WARN |
| `--skip-model` | Preselect "configure later" (degraded, model download stage skipped); it does **not** skip the gate — the MCP needs the venv for `rag_status` |
| `--resume` | Skip stages already done |
| `--offline` | No network: local payload + cached model only |
| `--confirm` | Mandatory for destructive operations (`config embedder`, `reindex`, `remove`) |
| `--help` / `--version` | Usage / version |

Docs: [spec-installer-wizard](specs/spec-installer-wizard.md)

### Recommended models

The RAG does not accept every Hugging Face model.
[CocoIndex's `SentenceTransformerEmbedder`](https://cocoindex.io/docs/ops/sentence_transformers) asks the model for **one fixed-size float32 vector per text chunk**, and our snapshot materializer loads it with `SentenceTransformer` under a pinned 40-hex commit SHA. The vector column takes its dimension from the embedder, so swapping models forces a re-index. These are compatibility requirements, not style preferences.

| Requirement | Accepted | Rejected | Why |
| --- | --- | --- | --- |
| Output shape | One dense vector per chunk (`pipeline_tag: feature-extraction` / `sentence-similarity`) | Multi-vector / late-interaction (ColBERT, MaxSim) with one vector per token | LanceDB stores one vector per row and `embed()` returns a single array |
| Code execution | Plain `config.json`, no `auto_map` / `custom_code` | `trust_remote_code`, `auto_map`, unknown `model_type` | The wizard denies custom code by default and the loader does not enable it |
| Modality | Text-only embeddings | Page-image / multimodal retrievers | The index only sees Markdown text extracted by markitdown, never page images |
| Revision | 40-hex commit SHA (`revision = "44399559…"`) | Branch or tag (`main`, `v1`) | A mutable ref breaks the reproducible `<models>/<slug>@<sha>/` snapshot |
| Resource fit | The wizard probes your real RAM/GPU and shows a ✅/⚠️/⛔ badge; pick the tier that fits **your** host | A model needing more memory than the host or a device you do not have | Hardware varies from a few GB to 32 GB+; the gate reports what the model needs instead of assuming a fixed 8 GB |
| Provider | `local` via sentence-transformers, or `litellm` for an API model | Chat/completion-only LLMs | The flow needs embeddings, not text generation |
| Query convention | Symmetric models usable without prefixes | Asymmetric models needing `query:` / `passage:` prefixes | v1 sends the raw chunk and query text; such models install but rank worse |

All models below are plain sentence-transformers text embedders (no `custom_code`), pinned to the commit SHA shown. Dimensions come from the embedder, so changing model forces a re-index.

| Tier | Model (Hugging Face) | Params | Dims | Languages | Pinned revision | When to pick it |
| --- | --- | --- | --- | --- | --- | --- |
| Light | [sentence-transformers/all-MiniLM-L6-v2](https://huggingface.co/sentence-transformers/all-MiniLM-L6-v2) | 23 M | 384 | English | `1110a243fdf4706b3f48f1d95db1a4f5529b4d41` | Smallest index and fastest CPU indexing; good for small English vaults |
| Light | [BAAI/bge-small-en-v1.5](https://huggingface.co/BAAI/bge-small-en-v1.5) | 33 M | 384 | English | `5c38ec7c405ec4b44b94cc5a9bb96e735b38267a` | Stronger English retrieval at still-small size |
| Light | [ibm-granite/granite-embedding-97m-multilingual-r2](https://huggingface.co/ibm-granite/granite-embedding-97m-multilingual-r2) | 97 M | from embedder | Multilingual (100+) | `d0638e6c9b1f30388df3fd3187951b547c422883` | Light tier with multilingual queries |
| Recommended | [ibm-granite/granite-embedding-311m-multilingual-r2](https://huggingface.co/ibm-granite/granite-embedding-311m-multilingual-r2) | 311 M | 768 | Multilingual (100+) | `44399559930365213510b1ee2eb15ded83374f0e` | Best balance of quality, size and CPU latency |
| Recommended | [sentence-transformers/paraphrase-multilingual-mpnet-base-v2](https://huggingface.co/sentence-transformers/paraphrase-multilingual-mpnet-base-v2) | 278 M | 768 | Multilingual (50+) | `4328cf26390c98c5e3c738b4460a05b95f4911f5` | Proven multilingual sentence embeddings |
| Recommended | [intfloat/multilingual-e5-base](https://huggingface.co/intfloat/multilingual-e5-base) | 278 M | 768 | Multilingual (100+) | `d128750597153bb5987e10b1c3493a34e5a4502a` | Broad language coverage; add `query:` / `passage:` prefixes when you control the text |
| High hardware (8–32 GB) | [BAAI/bge-m3](https://huggingface.co/BAAI/bge-m3) | 568 M | 1024 | Multilingual (100+) | `5617a9f61b028005a4858fdac845db406aefb181` | Long passages and high recall when RAM/disk allow |
| High hardware (8–32 GB) | [intfloat/multilingual-e5-large](https://huggingface.co/intfloat/multilingual-e5-large) | 560 M | 1024 | Multilingual (100+) | `3d7cfbdacd47fdda877c5cd8a79fbcc4f2a574f3` | Highest multilingual quality; needs the same prefixes as e5-base |
| High hardware (8–32 GB) | [mixedbread-ai/mxbai-embed-large-v1](https://huggingface.co/mixedbread-ai/mxbai-embed-large-v1) | 335 M | 1024 | English | `b33106f585b9ce46904ad7443a3b52b7a63e231c` | Top English retrieval scores; heavier index (1024 dims) |

> The HF tag filter (`embeddings`, `text-embeddings-inference`, `text-embeddings`, `embedding`) only suggests rows in the menu; it is not a security gate. You may type any model ID — the `test-embed` gate decides whether it actually works before anything is written.

<p align="right">(<a href="#tepochcalli-obsidian-workspace">back to top</a>)</p>

---

## Configuration

The RAG is configured in two non-overlapping places: the **harness environment** (`opencode.json` → `mcp.servers.tepochcalli-rag.environment`) and **`tepochcalli.toml`**, at the `.tepochcalli/` root.

### MCP server - opencode.json

| Parameter | Location | Allowed values / format | Required or optional (default) | What it does — when you change it |
| --- | --- | --- | --- | --- |
| `TEPOCHCALLI_ROOT` | `opencode.json` → `mcp.servers.tepochcalli-rag.environment` | Vault root path; `.` = the folder OpenCode was opened from (the process `cwd` is used if the variable is missing) | Optional; default `.` | The vault root. Every path in the contract is validated against it, so keep it pointing at your vault root and open OpenCode from there. Changing it requires restarting the MCP. |
| `INDEXER_DIR` | `opencode.json` → `mcp.servers.tepochcalli-rag.environment` | Comma-separated vault-relative paths (a root may be a folder or a loose file); an absolute path is accepted only inside the vault | Optional; default `00-resources` (also used when empty or only commas) | **Complete set** of index roots: the only thing that decides what is indexed — declaring a root replaces the default, it does not add to it. `index_refresh()` accepts no arguments and the MCP never modifies the variable. Change it to index more folders; restart the MCP afterwards. |
| `MODEL_DIR` | `opencode.json` → `mcp.servers.tepochcalli-rag.environment` | Vault-relative or absolute path **inside** the vault (`..` or a symlink escaping the vault is rejected before any write) | Optional; default `.tepochcalli/models` | Where local model snapshots are stored. The wizard writes the canonical `.tepochcalli/models`; change it only to keep models on another disk inside the vault, then restart the MCP. |
| `TEPOCHCALLI_TOP_K` | `opencode.json` → `mcp.servers.tepochcalli-rag.environment` | Integer in a string (for example `"5"`) | Optional; default `5` | Default `top_k` in `search`; the agent may override it per call. Read at MCP startup, so changing it requires restarting the MCP. |

Exact snippet from the payload (`opencode.json`):

```json
"tepochcalli-rag": {
  "type": "local",
  "command": [".tepochcalli/venv/bin/python", "-P", "-m", "tepochcalli_mcp"],
  "cwd": ".",
  "environment": {
    "TEPOCHCALLI_ROOT": ".",
    "INDEXER_DIR": "00-resources",
    "MODEL_DIR": ".tepochcalli/models",
    "TEPOCHCALLI_TOP_K": "5"
  }
}
```

> [!NOTE]
>
> - `INDEXER_DIR` accepts several roots: `"INDEXER_DIR": "00-resources,09-materials"`.
> - Paths are **relative to the vault**; an absolute path is accepted only if it falls **inside** the vault.
> - A root may be a **loose file**, and overlaps are deduplicated.
> - Changing the variable requires **restarting the MCP** (the process receives its `environment` at startup).
> - **`INDEXER_DIR` is the complete index set, not an addition to the default.** If you declare `"09-materials/"`, `00-resources/` stops being indexed unless you include it: `"00-resources,09-materials"`.
> - **`add_source` requires `00-resources` to be declared.** It writes there, so if it is not in `INDEXER_DIR` it rejects with `VALIDATION_ERROR` **before writing** (`details: {requested, allowed, hint}`): add it to the variable, or use `convert_document` with an `output_path` inside an indexed root.
> - **Empty `INDEXER_DIR`** (`""` or only commas) ⇒ `00-resources` is used.
> - **`TEPOCHCALLI_TOP_K` is read at MCP process startup**: changing it requires **restarting the server** (the `search` schema `default` reflects the startup value).
> - **If something is misspelled, `rag_status()` says so** before indexing anything: `config.valid` becomes `false` and `config.problems` / `config.unknown_env` name the failure (non-existent root, misspelling such as `INDEXER_DRI`). No guessing about why the index is not changing.

### RAG setup - Tepochcalli.toml

| Parameter | Location | Allowed values / format | Required or optional (default) | What it does — when you change it |
| --- | --- | --- | --- | --- |
| `provider` | `[embedding]` | `none` \| `local` \| `litellm` | Optional; default `none` (degraded) | Chooses the embedder: a local Hugging Face model, an API model via LiteLLM, or none. Unknown values fall back to `none`. Change it through `config embedder`, then re-index. |
| `model` | `[embedding]` | `local`: Hugging Face id (`org/name`); `litellm`: `provider/model` with no URL — the loader rejects ids containing `://`, `http` or `@` | Required for `local` and `litellm`; **no default** | The embedding model. Empty ⇒ degraded (`E_NO_EMBEDDER`); nothing is ever substituted for you. Changing it ⇒ re-index. |
| `revision` | `[embedding]` | 40-hex commit SHA (never a branch or tag such as `main`) | Required for `local`; **no default** | Pins the exact local model snapshot. A branch, tag or missing SHA degrades `local` to `none`. Ignored for `litellm`. |
| `device` | `[embedding]` | `cpu` \| `cuda` \| `cuda:N` (integer `N` ≥ 0) \| `mps` \| `auto`, exact lowercase | Optional; default `cpu`; `local` only | Device the local model runs on. Anything else ⇒ warning and `cpu`, your provider and model stay intact. Change it when your hardware differs from the default. |
| `env_name_api_key` | `[embedding]` | Environment-variable name matching `^[A-Za-z_][A-Za-z0-9_]*$` | Optional; default `TEPOCHCALLI_EMBED_API_KEY`; `litellm` only | Name of the environment variable holding your provider key. Invalid names fall back to the default; the variable's value takes precedence over `api_key`. |
| `api_key` | `[embedding]` | The literal key value your provider issued (written by the wizard) | Optional; `litellm` only, and unnecessary if `env_name_api_key` is set | Fallback provider key, used only when the named environment variable is unset. It lives in this gitignored file, which must have `600` permissions. Never share it. |
| `api_base` | `[embedding]` | `https` URL (plain `http` only on loopback); no userinfo, query, fragment or `/embeddings` suffix | Optional; `litellm` only | OpenAI-compatible endpoint. When set, the effective model becomes `openai/<id>`; when absent, the id passes to LiteLLM as-is. An invalid value degrades the RAG to `none`. |
| `api_version` | `[embedding]` | Non-empty string with no spaces | Optional; `litellm` on the Azure route only | Tells LiteLLM the Azure API version; on that route your `model` is the Azure deployment name. Absent on every other route. |
| `precision` | `[embedding]` | `fp32` \| `fp16`, exact lowercase | Optional; default `fp32`; `local` only | Load precision of the local model. `fp16` takes effect only on CUDA (half the load allocation in the measured evidence) and is ignored elsewhere; the VRAM preflight estimate does not change. Invalid ⇒ `fp32`. Try it when a CUDA load is tight on memory. |
| `idle_unload_seconds` | `[embedding]` | Integer in `[0, 86400]` | Optional; default `300`; `0` disables | Seconds the MCP read model stays loaded while idle before its GPU memory is released (it reloads on the next query). Release after a local write always applies. Invalid ⇒ `300`. Raise it if queries feel slow to wake; set `0` to keep the model resident. |
| `trust_remote_code` | `[embedding]` | `true` \| `false` | Optional; default `false` | Record of your explicit consent to run a model repository's custom code. Only the wizard writes `true`, after you accept in the prompt; do not set it by hand to skip that consent. |
| `last_probe_dims` | `[embedding]` | Integer ≥ 0 | Wizard-written; absent or `0` = never probed | Evidence of the last successful API probe (embedding dimensions), published by `rag_status`. Do not edit by hand. |
| `last_probe_latency_ms` | `[embedding]` | Integer ≥ 0 | Wizard-written; absent or `0` = never probed | Pair of `last_probe_dims`: latency of that probe in milliseconds. Do not edit by hand. |
| `last_probe_cause` | `[embedding]` | Short token string, or absent | Probe-written; absent by default | Classified cause of the last failed probe. Do not edit by hand. |
| `max_chunk_size` | `[chunking]` | Integer **bytes** in `[256, 32768]` (bytes, not characters) | Optional; default `1536` | Maximum chunk size when documents are split for indexing. Out of range or non-integer ⇒ `1536` with a warning. Changing it ⇒ re-index. |
| `overlap` | `[chunking]` | Integer **bytes** in `[0, 32767]`, always less than the effective `max_chunk_size` | Optional; default `192` | Overlap between consecutive chunks. If `overlap` ≥ `max_chunk_size`, both chunking defaults (`1536`/`192`) are restored. Changing it ⇒ re-index. |
| `max_file_bytes` | `[extraction]` | Integer bytes in `[1048576, 1073741824]`, uncomment to override | Optional; default `104857600` (100 MiB) | Per-file size cap during the indexing walk. Larger files are skipped; raise it only for genuinely large sources you own. |
| `max_total_chars` | `[extraction]` | Integer in `[1000000, 200000000]` | Optional; default `20000000` | Total-scope glyph budget for PDF extraction (it counts the converter's two passes, roughly double the output). Raise it only together with `max_output_chars`. |
| `max_output_chars` | `[extraction]` | Integer in `[1000000, 100000000]` | Optional; default `10000000` | Extracted-output characters allowed per PDF. This cap binds before the glyph budget, so raising `max_total_chars` above 2× this value does not help. |

> [!NOTE]
>
> - **No default model.** With no model configured, `provider` resolves to `none`, the RAG stays degraded (`E_NO_EMBEDDER`), and search answers nothing until you configure one.
> - **The loader never fails you.** A missing file, malformed TOML or an invalid value only logs a warning and falls back to that key's default; valid sibling keys are kept. The pair `[chunking]` is the exception: an invalid pair restores *both* defaults.
> - **Changing `provider`, `model`, `revision` or `[chunking]` requires a re-index**: ask the agent in OpenCode to run `index_refresh()`, or change the embedder through `uvx tepochcalli config embedder`, which rebuilds the index for you. Never swap the model by hand without re-indexing.
> - **A key for an API provider is resolved environment-first**: the environment variable named by `env_name_api_key` wins over the literal `api_key` in the file. Never paste a real key into this README, a chat or a commit — fill `api_key` only in the gitignored file on your own machine, or set the environment variable instead.
> - `max_chars_per_page` (100000) is internal and not configurable; it is not a key you can set.
> - Keys you do not declare use the defaults above. Unknown keys or sections are ignored with a warning — a typo such as `provder` silently leaves that key at its default, so if the RAG stays degraded after editing the file, re-check the spelling or re-run `uvx tepochcalli config embedder`.
> - Prefer the wizard (`uvx tepochcalli config embedder`) for `provider`, `model`, `revision`, `device` and any key: it validates the model before writing and rebuilds the index, which a hand edit cannot do.

<p align="right">(<a href="#tepochcalli-obsidian-workspace">back to top</a>)</p>

---

## Research Workflow

Nine commands implement a research methodology — define, collect, evaluate, analyze, cite, draft, review, disseminate, maintain. Rejected validation loops back to collection; a review that needs rework loops back to synthesis.

```mermaid
graph TD
    A["User: define topic"] -->|/rubric| B("Research rubric")
    B -->|/research| C["Exhaustive data collection"]
    C -->|/validate| D{"Valid data with no contradictions?"}
    D -->|No| C
    D -->|/synthesize| E["Structuring and analysis"]
    E -->|/cite| F["Bibliographic reference management"]
    E -->|/draft| G["Initial draft writing"]
    G -->|/review| H{"Meets quality standards?"}
    H -->|"No: corrections"| E
    H -->|Yes| I["Validated final document"]
    I -->|/transform| J["Multiple outputs: CSV, Python, Markdown, PDF"]
    I -->|/update| K["Targeted content update"]

    style B fill:#e1f5fe,stroke:#01579b
    style D fill:#fff9c4,stroke:#fbc02d
    style H fill:#fff9c4,stroke:#fbc02d
    style I fill:#e8f5e9,stroke:#2e7d32
```

```mermaid
graph TD
    subgraph "Systematic review phases (deep methodology)"
        F1["1. Protocol definition"]
        F2["2. Exhaustive literature search"]
        F3["3. Selection and critical evaluation"]
        F4["4. Data extraction and synthesis"]
        F5["5. Writing and reporting"]
        F6["6. Peer review and publication"]
    end

    subgraph "OpenCode workspace commands"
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

<p align="right">(<a href="#tepochcalli-obsidian-workspace">back to top</a>)</p>

---

## Commands

| Phase | Command | Agent | What it does | Main skills |
| --- | --- | --- | --- | --- |
| Definition | `/rubric` | nezahualcoyotl | Builds the research rubric: central question, objectives, scope, inclusion/exclusion criteria and method | `interview-me`, `idea-refine`, `planning-and-task-breakdown`, `what-if-oracle` |
| Collection | `/research` | pochteca | Collects evidence against the rubric, recording per-source provenance | `research-search-protocol`, `research-grants`, `tepochcalli-mcp`, `osint-skills` |
| Critical evaluation | `/validate` | chilam | Audits contradictions, bias and every claim against the index | `scholar-evaluation`, `tepochcalli-mcp`, `peer-review` |
| Analysis | `/synthesize` | nezahualcoyotl | Turns validated evidence into thematic axes and the outline | `doc-coauthoring`, `tepochcalli-mcp`, `obsidian-markdown` |
| Bibliography | `/cite` | chilam | Compiles and formats references behind a deterministic provenance gate | `tepochcalli-mcp`, `citation-management` |
| Writing | `/draft` | tlacuilo | Writes the draft from the outline and the compiled citations | `tepochcalli-mcp`, `scientific-writing`, `obsidian-markdown` |
| Refinement | `/review` | chilam | Peer-reviews spelling, argument, clarity and evidence, then writes the next revision | `tepochcalli-mcp`, `peer-review`, `scholar-evaluation` |
| Dissemination | `/transform` | tlacuilo | Produces Markdown, spreadsheets, posters, HTML, PDFs or plots | `spreadsheet-analysis`, `posters-generator`, `pdf`, `data-plotting`, `tepochcalli-mcp` |
| Maintenance | `/update` | tlacuilo | Injects new information or corrects specific data without restarting the workflow | `tepochcalli-mcp`, `osint-skills`, `obsidian-markdown` |

<p align="right">(<a href="#tepochcalli-obsidian-workspace">back to top</a>)</p>

---

## MCP

Every index query and every conversion goes through one local stdio MCP server, **`tepochcalli-rag`**, with **7 tools**. The [`tepochcalli-mcp` skill](obsidian-workspace/.opencode/skills/tepochcalli-mcp/SKILL.md) is the single decision catalogue for when to use each one. `markitdown` runs **in process**.

| Tool | When to use it |
| --- | --- |
| `search(query, top_k=5, path_filter=None)` | Answer with citations over already-indexed material; not to read a whole file or unindexed material |
| `index_refresh()` | Bring new or modified material into the index; walks exactly the set declared in `INDEXER_DIR` |
| `add_source(uri, subdir=None)` | Ingest a URL or a vault `file:` in one step: convert, write with traceability frontmatter, index |
| `convert_document(path, output_path=None, format=None)` | Get a readable `.md` on disk from a document already in the vault |
| `convert_base64(data, output_path=None, format=None, filename=None)` | Convert bytes already in context, given a `format` or `filename` hint |
| `list_formats()` | Check whether an extension can be converted or indexed before promising it |
| `rag_status()` | Diagnose any `E_*`, an empty index, the configured roots or the last refresh |

<p align="right">(<a href="#tepochcalli-obsidian-workspace">back to top</a>)</p>

---

## Limits

There is no page cap as such. PDF extraction is bounded **per file** — not per vault — by the limits below (`markitdown` `PdfLimits`). The values are **defaults configurable** via the `[extraction]` section of `.tepochcalli/tepochcalli.toml`; out-of-range values fall back to the default with a warning, and the effective limits are reported back in `index_refresh` (`files[]`).

| Limit | Default value | Notes |
| --- | --- | --- |
| Input file size | 100 MB (`max_file_bytes`) | Above this the file is skipped (`skipped`, with `size_bytes`/`limit_bytes` in `files[]`); the library input guard follows this cap |
| Extracted text (output) | 10 000 000 chars per PDF (`max_output_chars`) | Output cap; raising the glyph budget above 2× this cap does not help — this cap binds first |
| Total glyph budget | 20 000 000 (`max_total_chars`) | Counts glyphs including repeated extraction (the converter makes two passes, pdfplumber + pdfminer), so 20M glyphs ≈ 10M output chars in normal prose |
| Glyphs per page | 100 000 | `max_chars_per_page`; internal, not configurable; not binding on normal pages |

> If a PDF exceeds a character cap it is not indexed, and `files[]` records which limit bound (`limit_kind`/`limit_chars`, plus the file size) — not corruption; the converter tools answer with that same limit instead of an unreachable-source error. Image-heavy PDFs may hit the file-size cap before the character cap.

<p align="right">(<a href="#tepochcalli-obsidian-workspace">back to top</a>)</p>

---

## Troubleshooting

| Problem | Solution |
| --- | --- |
| Model download stalls at 0% for minutes before `Fetching`, with an `unauthenticated` warning | Wait: this is Hugging Face's anonymous metadata phase before the first `Fetching`, the bar shows no percentage during it, and rate-limit retries can extend it. Keep the connection and give it several minutes. Pressing Ctrl+C cancels safely with rollback, and you can retry; exporting a token in your terminal does not speed up this wizard download. |
| Download or installation interrupted | Pressing Ctrl+C cancels safely with rollback. Re-run `uvx tepochcalli` (use `--resume` when the wizard suggests it); do not delete `.tepochcalli/` by hand. If you cancelled or something failed, check the message shown, then retry |
| Installed in the wrong folder | Re-run `uvx tepochcalli --vault <dir>`, or run `uvx tepochcalli` from the vault root you intended |
| No network during install / update / embedder change | Reconnect and retry. Preflight cancels before the first write with rollback; there is no degraded installation |
| `uvx tepochcalli` runs an old version | `uvx --refresh tepochcalli` (or `uvx tepochcalli@latest`) |
| macOS / Windows: `uvx tepochcalli` fails | Tepochcalli is only available for Linux x86_64; run the wizard on a Linux x86_64 machine |
| `uv` bootstrap fails | Check that `HOME` is set and writable, then retry; reinstall `uv` if it still fails |
| MCP `tepochcalli-rag` reports failed / NotFound right after a (re)install on the same path | Restart the OpenCode services and reopen OpenCode from the vault root; this clears the retained registration for that path |
| OpenCode was opened from a subdirectory and the MCP cannot find its runtime | Always open OpenCode from the vault root — the folder containing `opencode.json` and `.tepochcalli/` — not from a subdirectory |
| `rag_status` shows `config.valid == false` | Ask the agent in OpenCode for `rag_status` and read `config.problems` / `config.unknown_env`; fix typos such as `INDEXER_DRI` in `opencode.json`, then restart the MCP |
| Search returns nothing, or the index looks empty | The files may be outside the indexed roots: move them into `00-resources/` (or another declared root), review `INDEXER_DIR` in `opencode.json` — it is the **whole** index set, not an addition to the default — then restart the MCP and ask the agent to reindex |
| `add_source` rejected with `VALIDATION_ERROR` | `00-resources/` must be declared in `INDEXER_DIR`; add it in `opencode.json` and restart the MCP, or ask the agent to use `convert_document` with an `output_path` inside an indexed root |
| `E_NO_EMBEDDER` / RAG degraded with no model configured | Run `uvx tepochcalli config embedder` and choose a local model or an API provider; until a model is configured, search stays degraded |
| `E_MODEL_MISMATCH` after changing the model by editing the TOML by hand | The index was built with a different model. Ask the agent in OpenCode to run `index_refresh()` to rebuild it with the configured model; if that fails, check `.tepochcalli/logs/tepochcalli-rag.log` and re-run `uvx tepochcalli config embedder` to fix the model/device through the wizard. Do not swap provider/model in the TOML without re-indexing |
| `E_INSUFFICIENT_VRAM` (GPU out of memory, or CUDA requested with no CUDA device available) | Free GPU memory (close other applications using the GPU), pick a smaller embedding model, or set `device = "cpu"` in `.tepochcalli/tepochcalli.toml` — or re-run `uvx tepochcalli config embedder` and choose a compatible device. On CUDA you can also try `precision = "fp16"` in `[embedding]`, which lowers the load allocation; note the preflight estimate itself does not change, so a still-too-large model will be refused again |
| Model download fails or the disk fills up during install | Free disk space (model snapshots live under `.tepochcalli/models/`, the default `MODEL_DIR`), then retry. Pressing Ctrl+C cancels safely with rollback, so you can stop, free space and re-run `uvx tepochcalli config embedder` to resume the download; do not delete `.tepochcalli/` by hand |
| `tepochcalli.toml` is readable by other users on the host (`ls -l` does not show `-rw-------`) | The file may contain a literal `api_key`, so it must be owner-only: run `chmod 600 .tepochcalli/tepochcalli.toml`. If you created it with `cp`, redo it with `install -m 600 .tepochcalli/tepochcalli.toml.example .tepochcalli/tepochcalli.toml`. Never share the key or paste it into a chat |
| Something fails and the message is not enough | Ask the agent in OpenCode for `rag_status` first — it reports the health, the indexed roots and the last refresh without exposing your home path. Wizard runs log to `~/.local/state/tepochcalli/run-<pid>.log` (or `$XDG_STATE_HOME/tepochcalli/` when that variable is set), outside the vault; the MCP server logs to `.tepochcalli/logs/tepochcalli-rag.log` inside the vault |
| Invalid API key or `429` from the embedding provider | Correct the key in `.tepochcalli/tepochcalli.toml` under `[embedding]` (`api_key` / `env_name_api_key`), or via `uvx tepochcalli config embedder`; on `429`, wait for the provider limit to reset and ask the agent to reindex. Never share the key or paste it into the chat |
| A large PDF is skipped during indexing | Check `files[]` in the refresh result: `limit_bytes` / `limit_chars` names the bound that was hit. Raise the `[extraction]` values in `.tepochcalli/tepochcalli.toml` within the documented ranges (see [Limits](#limits)) and ask the agent to reindex |

<p align="right">(<a href="#tepochcalli-obsidian-workspace">back to top</a>)</p>

---

### Top contributors

<a href="https://github.com/Fisherk2/tepochcalli-opencode/graphs/contributors">
  <img src="https://contrib.rocks/image?repo=Fisherk2/tepochcalli-opencode" alt="contrib.rocks image" />
</a>

<p align="right">(<a href="#tepochcalli-obsidian-workspace">back to top</a>)</p>

---

## Acknowledgments

This project builds on the work of:

- **[CocoIndex](https://github.com/cocoindex-io/cocoindex)** — the incremental RAG engine behind the index.
- **[LanceDB](https://github.com/lancedb/lancedb)** — embedded vector store, no daemon and no port.
- **[markitdown](https://github.com/microsoft/markitdown)** — in-process conversion of documents to Markdown.
- **[Codice-opencode](https://github.com/Fisherk2/codice-opencode)** — reference architecture and inspiration for the Rust installer.

Thanks to their authors and contributors.

<p align="right">(<a href="#tepochcalli-obsidian-workspace">back to top</a>)</p>
