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

> **Releases:** prereleases (`0.1.0b11`–`0.1.0b15`) ship on **PyPI only**, with no tag or GitHub Release; tag-driven GitHub Releases remain the contractual path for full releases.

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
    <li><a href="#manual-rag-setup-no-wizard">Manual RAG setup (no-wizard)</a></li>
    <li><a href="#workflow">Workflow</a></li>
    <li><a href="#commands">Commands</a></li>
    <li><a href="#mcp">MCP</a></li>
    <li><a href="#performance">Performance</a></li>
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

**Tepochcalli** is a Rust CLI that materializes the Obsidian workspace into a target vault atomically. Its wizard prompts in console with sequential blocks (`dialoguer` + `indicatif`; [ADR-019](docs/adr/adr-019-asistente-cli-consola.md), which retires the full-screen `ratatui` TUI); Ctrl+C is the only interactive cancel trigger — during a prompt it exits **41**, during a write/download phase it announces rollback V-18 and allows a forced exit (`EXIT=130`, leftovers possible).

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
| `update` | Replace payload files via atomic staging; backs up `tepochcalli.toml` and `opencode.json` to `.tepochcalli-backup-<UTC>/` ([ADR-022](docs/adr/adr-022-instalacion-staging-atomico.md), [ADR-024](docs/adr/adr-024-update-backup-merge.md)) |
| `config embedder` | Pick provider / model / device; `--confirm` required; rebuilds the index |
| `reindex` | Full re-index; `--confirm` required |
| `remove` | Remove the installer artifacts; `--confirm` required. Canonical since `0.1.0-beta.7` per [ADR-019](docs/adr/adr-019-asistente-cli-consola.md); `uninstall`/`desinstall` are deprecated aliases that name `remove` and expire at stable `0.1.0` |

### Flags

| Flag | Meaning |
| --- | --- |
| `--vault <dir>` | Vault directory (default: current directory) |
| `--payload <dir>` | Local payload tree (dev/tests) |
| `--payload-url <url>` + `--payload-sha256 <hex>` | Compatibility override for older releases: fetch a payload tarball at this URL and check its SHA-256; by default the payload ships **inside the uvx wheel** |
| `--non-interactive` | Never prompt; a missing answer is a typed error. The V-19 dependency gate is auto-accepted with a WARN |
| `--skip-model` | Preselect "configure later" (degraded, model download stage skipped); it does **not** skip the V-19 gate — the MCP needs the venv for `rag_status` |
| `--resume` | Skip stages already done (I1–I5 / U1–U5) |
| `--offline` | No network: local payload + cached model only |
| `--confirm` | Mandatory for destructive operations (`config embedder`, `reindex`, `remove`) |
| `--keep-previous` | **Obsolete ([ADR-023](docs/adr/adr-023-instalacion-por-etapas.md)):** models accumulate under `MODEL_DIR`; the previous snapshot is retained, deletion only via "Delete model" or Remove |
| `--help` / `--version` | Usage / version |

Docs: [spec-installer-wizard](specs/spec-installer-wizard.md)

### Recommended models

The RAG does not accept every Hugging Face model. [CocoIndex's `SentenceTransformerEmbedder`](https://cocoindex.io/docs/ops/sentence_transformers) asks the model for **one fixed-size float32 vector per text chunk**, and our snapshot materializer loads it with `SentenceTransformer` under a pinned 40-hex commit SHA. The vector column takes its dimension from the embedder, so swapping models forces a re-index. These are compatibility requirements, not style preferences.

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

**These are suggestions, not menu rows.** The wizard never offers a model list and never preselects one: V-10 only asks how to run the embedder (CPU / CUDA / API key / configure later) and V-11 takes the Hugging Face ID as free text. When you type an ID, the wizard reads its metadata (weight and resident RAM) and shows a ✅/⚠️/⛔ classification against **your** hardware in the confirmation, before anything is downloaded. The table below is the compatibility reference for the ID you type — nothing here is installed or highlighted by default.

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

Multi-vector or multimodal models such as `ibm-granite/granite-embedding-748m-vision-r2` are **rejected**: they require `trust_remote_code`, use `MultiVectorEncoder` and produce variable-length vectors for MaxSim over page images, which is a different index from the single-vector column CocoIndex declares here.

The HF tag filter (`embeddings`, `text-embeddings-inference`, `text-embeddings`, `embedding`) only suggests rows in the menu; it is not a security gate. You may type any model ID — the `test-embed` gate decides whether it actually works before anything is written.

Download progress uses the real total from a `dry_run` listing, and heavy framework formats (`onnx`/`openvino`/`tf`/`pytorch`) are excluded from what gets fetched. The wizard denies `custom_code` by default: a metadata-only probe lists the `.py` files and names the repo and pinned SHA before asking for explicit consent, because third-party code would run inside the vault venv. Interrupted downloads are not resumable across processes — `huggingface_hub` 2.7.0 retries within a single run only, so `.cache/` is a workspace, not a resumable transfer.

<p align="right">(<a href="#tepochcalli-obsidian-workspace">back to top</a>)</p>

---

## Configuration

The RAG is configured in two non-overlapping places: the **harness environment** (`opencode.json` → `mcp.servers.tepochcalli-rag.environment`) and **`tepochcalli.toml`**, at the `.tepochcalli/` root per [ADR-021](docs/adr/adr-021-config-tepochcalli-toml.md) (Accepted 2026-12-01: gitignored **per file**, `api_key` in clear text with `600` permissions, global `deny` for vault agents except the `.example`). There is no migration or notice for the old `.tepochcalli/config/` path (no stable version).

### MCP environment

| Variable | Default | Effect |
| --- | --- | --- |
| `TEPOCHCALLI_ROOT` | `.` (falls back to the process `cwd` if missing) | Vault root. Every path in the contract is validated against it. |
| `INDEXER_DIR` | `00-resources` | **Complete set** of index roots: the only thing that decides what is indexed. `index_refresh()` accepts no arguments and the MCP never modifies the variable. Multi-value separated by **commas**; changing it requires restarting the MCP. |
| `TEPOCHCALLI_TOP_K` | `5` | Default `top_k` in `search`; the agent may override it per call. |

Exact snippet from the payload (`opencode.json`):

```json
"tepochcalli-rag": {
  "type": "local",
  "command": [".tepochcalli/venv/bin/python", "-m", "tepochcalli_mcp"],
  "cwd": ".",
  "environment": {
    "TEPOCHCALLI_ROOT": ".",
    "INDEXER_DIR": "00-resources",
    "TEPOCHCALLI_TOP_K": "5"
  }
}
```

> `INDEXER_DIR` accepts several roots: `"INDEXER_DIR": "00-resources,09-materials"` (comma split, `strip`, empty entries discarded — not `os.pathsep`: `:` collides with `C:\`). Paths are **relative to the vault**; an absolute path is accepted only if it falls **inside** the vault. A root may be a **loose file**, and overlaps are deduplicated. Outside the vault, containing `..`, or non-existent ⇒ `VALIDATION_ERROR` with `details.suggestions` and `vault_dirs`. Changing the variable requires **restarting the MCP** (the process receives its `environment` at startup).

- **`INDEXER_DIR` is the complete index set, not an addition to the default.** If you declare `"09-materials/"`, `00-resources/` stops being indexed unless you include it: `"00-resources,09-materials"`. The agent **cannot** add or remove roots per call — `index_refresh()` has no arguments and the MCP never touches the variable.
- **`add_source` requires `00-resources` to be declared.** It writes there, so if it is not in `INDEXER_DIR` it rejects with `VALIDATION_ERROR` **before writing** (`details: {requested, allowed, hint}`): add it to the variable, or use `convert_document` with an `output_path` inside an indexed root.
- **Empty `INDEXER_DIR`** (`""` or only commas) ⇒ `00-resources` is used.
- **`TEPOCHCALLI_TOP_K` is read at MCP process startup**: changing it requires **restarting the server** (the `search` schema `default` reflects the startup value). Useful range 1–8 — the effective cap truncates to 8 —; a non-integer or ≤0 value falls back to 5.
- **If something is misspelled, `rag_status()` says so** before indexing anything: `config.valid` becomes `false` and `config.problems` / `config.unknown_env` name the failure (non-existent root, misspelling such as `INDEXER_DRI`). No guessing about why the index is not changing.

### Changing model or provider

```bash
uvx tepochcalli config embedder     # menu of 5 outputs; atomic swap with re-index
```

> ⚠️ **Reinstalling does not erase your configuration**: the wizard's MCP-config merge (now **Stage 1 · Copy workspace**, [ADR-023](docs/adr/adr-023-instalacion-por-etapas.md)) **preserves** `environment` keys it does not manage and only imposes the managed ones (`TEPOCHCALLI_ROOT`, `MODEL_DIR`), so your `INDEXER_DIR` and `TEPOCHCALLI_TOP_K` edits survive reinstalling.

For `device` or `chunking`, edit `.tepochcalli/tepochcalli.toml` directly ([ADR-021](docs/adr/adr-021-config-tepochcalli-toml.md)) (chunking forces re-index; device does not). The wizard generates `[chunking]` with **1536/192 bytes**, and `rag_status()` reports `index.configured_roots` (from `INDEXER_DIR`) additively next to `available_roots` (ADR-025).

| Key | Section | How it is changed |
| --- | --- | --- |
| `provider`, `model`, `revision`, `env_name_api_key` / `api_key` | `[embedding]` | `uvx tepochcalli config embedder` (never by hand) |
| `device` | `[embedding]` | edit the TOML — one of `"cpu"` \| `"cuda"` \| `"cuda:N"` \| `"mps"`; the wizard maps CUDA by compute capability to `cu126` (5.0 ≤ CC < 7.5) or `cu130` ([ADR-027](docs/adr/adr-027-torch-por-compute-capability.md)), AMD/ROCm to `rocm714` TheRock with `[NVIDIA]`/`[AMD]` badges that block the wrong vendor (Linux only in v1, [ADR-028](docs/adr/adr-028-rocm-amd.md)); Windows/macOS build from source |
| `max_chunk_size`, `overlap` | `[chunking]` | edit the TOML — **forces re-index** (changes chunking) |

> `provider`/`model`/`revision`/`device` are written **atomically** by `uvx tepochcalli config embedder`, and the server **re-reads the TOML on every call** (no caching), invalidating the backend when config changes. A copy in `environment` would be read **once at startup** and **shadow the swap**: a new-model index with old-model queries ⇒ `E_MODEL_INVALID` (or different dimensions if the provider changes).

The `[search]` section of the TOML is **retired**: an old TOML that still has it only gets the unknown-section warning and the value is ignored — `top_k` is declared in `environment`.

<p align="right">(<a href="#tepochcalli-obsidian-workspace">back to top</a>)</p>

---

## Manual RAG setup (no-wizard)

The wizard automates everything below; run this by hand only when you want a reproducible,
scripted install or are debugging one. Model location is the `MODEL_DIR` key of the MCP
`environment` in `opencode.json` (default `.tepochcalli/models`; Amendment 2026-12-07,
[ADR-023](docs/adr/adr-023-instalacion-por-etapas.md)): snapshots accumulate as
`<MODEL_DIR>/<slug>@<sha>/` and nothing is auto-deleted. Which models are compatible is in
§Recommended models; the wizard-managed path stays in §Configuration.

```bash
# You need `uv` on PATH (the only host prerequisite) and the vault materialized
# (opencode.json + .tepochcalli/ present). Everything below runs FROM THE VAULT ROOT.
cd /path/to/your-vault

# 1) Where do models live? opencode.json → mcp.servers["tepochcalli-rag"]
#    → environment.MODEL_DIR  (default: ".tepochcalli/models")
export MODEL_DIR=".tepochcalli/models"
export REPO_ID="BAAI/bge-m3"                     # your HuggingFace model id
export SLUG="$(printf '%s' "$REPO_ID" | sed 's|/|__|g')"

# 2) Pin the exact commit — there is no default model and no branch/tag revisions.
export SHA="$(uvx --from "huggingface_hub==2.7.0" hf models info "$REPO_ID" \
              --format json | jq -r .sha)"

# 3) Inspect the download before fetching (needs network; prints files + total size).
uvx --from "huggingface_hub==2.7.0" hf download "$REPO_ID" --revision "$SHA" \
  --exclude "onnx/*" --exclude "openvino/*" --exclude "openvino_model.*" \
  --exclude "*.h5" --exclude "*.onnx" --exclude "*.msgpack" --dry-run

# 4) Download straight into <MODEL_DIR>/<slug>@<sha>/ — the layout Tepochcalli loads.
#    With --local-dir nothing touches the global HF cache; a small .cache/huggingface/
#    bookkeeping folder stays INSIDE the snapshot dir (keep it: enables offline re-use).
uvx --from "huggingface_hub==2.7.0" hf download "$REPO_ID" --revision "$SHA" \
  --exclude "onnx/*" --exclude "openvino/*" --exclude "openvino_model.*" \
  --exclude "*.h5" --exclude "*.onnx" --exclude "*.msgpack" \
  --local-dir "$MODEL_DIR/$SLUG@$SHA"

# 5) Declare the model (the file may hold an api_key → mode 600):
install -m 600 .tepochcalli/tepochcalli.toml.example .tepochcalli/tepochcalli.toml
# then edit [embedding]:
#   provider = "local"
#   model    = "BAAI/bge-m3"          # == $REPO_ID
#   revision = "<40-hex sha>"         # == $SHA, never a branch/tag
#   device   = "cpu"                  # or "cuda", "cuda:0", "mps"

# 6) Build the environment by hand (what the wizard's dependency stage does):
uv python install 3.12
(cd .tepochcalli && UV_PROJECT_ENVIRONMENT=venv uv venv venv && UV_PROJECT_ENVIRONMENT=venv uv sync --frozen)

# 7) Verify without OpenCode (developer-only, not a user workflow; first put one note in 00-resources/):
.tepochcalli/venv/bin/python -m tepochcalli_flow refresh
TEPOCHCALLI_VAULT_ROOT="$PWD" .tepochcalli/venv/bin/python -m tepochcalli_flow.verify . --query "your question"
du -sh "$MODEL_DIR/$SLUG@$SHA"
# Then restart OpenCode: ask the agent for rag_status() and a search(query=...).
```

### Recommendations

- **Pick embedding-tagged models** (`embeddings`, `text-embeddings`,
  `text-embeddings-inference` / pipeline `sentence-similarity` or `feature-extraction`) and
  single-vector sentence-transformers: the `test-embed` gate, not the tag list, is what decides.
- **Match weight to RAM:** 8 GB is the host floor for venv + engine; a ~2.3 GB / 1024-dim model
  like `BAAI/bge-m3` wants headroom, ideally a GPU.
- **No model means degraded:** with no `[embedding]` configured, `rag_status()` reports
  `provider: none` and `search` returns `E_NO_EMBEDDER` — by design, not an error state.
- **Changing `model` forces a full re-index:** call `index_refresh()` afterwards; until then the
  cross-model guard `E_MODEL_MISMATCH` blocks queries. Snapshots accumulate — there is no
  auto-GC; deleting old ones is yours (wizard `Delete model` / `Remove`, or `rm` by hand).
- **GPU only when detected:** set `device = "cuda"` / `"cuda:N"` with a real CUDA device
  ([ADR-015](docs/adr/adr-015-dispositivo-inferencia-wizard.md)); `"mps"` where the TOML supports
  it; otherwise keep `"cpu"`.

<p align="right">(<a href="#tepochcalli-obsidian-workspace">back to top</a>)</p>

---

## Workflow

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

## Performance

What it costs to ingest material into the index, by size. **First ingestion** = extraction to Markdown + chunking + embeddings + upsert into LanceDB. Afterwards, refresh is incremental: only what changed is reprocessed.

| PDF | Pages | Text extracted | Extraction (p50) | Indexing (p50) | First ingestion | ms/page |
| --- | --- | --- | --- | --- | --- | --- |
| small book | 16 | 53 568 chars | 3,5 s | 6,4 s | **9,9 s** | 221 |
| document | 30 | 51 761 chars | **3,1 s** | ≈5,4 s (derived) | **≈8,5 s** | 105 |
| book | 335 | 1 000 523 chars | 50,6 s | 108,5 s | **≈159 s** | 151 |
| book | 444 | 527 068 chars | 95,1 s | — | — | 214 |
| book | 952 | 2 278 941 chars | 121,5 s | — | — | 128 |
| book | 1 313 | 3 344 734 chars | 128,0 s | — | — | 98 |

`.md`/`.txt` notes are not measured per page: the Δ benchmark touches/creates 50 notes and refreshes in **4,3 s p95**, with embeddings included.

- **Benchmark hardware:** Intel Core i7-8750H @ 2.20 GHz (6C/12T, 12 vCPU), 15.5 GiB RAM, zram swap 7.9 GB, CPython **3.12.14** from the payload venv, Linux 7.3.1. Reference filesystem **btrfs / NVMe** (`/dev/nvme0n1p3`, `/tmp/opencode`); the NTFS-3G mount is a declared limitation, not the measuring target ([protocol](docs/acceptance/protocol.md) §1, [method](docs/acceptance/documents.md) §1). This is the development host, not the clean 8 GB SSD VM in `docs/TRD.md` — the deviation is declared, not hidden.
- **Embedding model:** **you choose it** — a Hugging Face ID for local indexing and queries, or an API provider. There is no default or preselected model; with no model configured the RAG is `degraded` (`provider: none`, `search` → `E_NO_EMBEDDER`). The indexing RSS figures below include loading the model used in that measurement (~1.3-1.8 GiB); the measured variant and dimensions are recorded in [no-interference.md](docs/acceptance/no-interference.md).
- **Method:** n=3 per row, nearest-rank percentile, monotonic clock, `VmHWM` peak of the child process (markitdown 190-255 MiB; indexing ≈1,5-1,8 GiB because it loads the model). Details and raw JSON in [docs/acceptance/documents.md](docs/acceptance/documents.md).
- **Do not extrapolate per page.** Cost per page falls from 221 ms to 98 ms as the document grows (startup is amortized) and **is not monotonic**: a 444-page PDF with 527 k chars takes longer than a 335-page one with 1 M, because PDF composition rules, not page count. The figure that matters is the measurement, not multiplication.
- **Large documents:** above ~300 pages the first ingestion exceeds 30 s. There is no page cap as such, but per-file byte and character limits apply (see [Per-document extraction limits](#per-document-extraction-limits) below). `index_refresh` reports progress per document on `stderr`; refreshing such a book takes minutes, not seconds.

### Per-document extraction limits

There is no page cap as such. PDF extraction is bounded **per file** — not per vault — by the limits below (`markitdown` `PdfLimits`). The values are **defaults configurable** via the `[extraction]` section of `.tepochcalli/tepochcalli.toml` (see the commented example in `obsidian-workspace/.tepochcalli/tepochcalli.toml.example`); out-of-range values fall back to the default with a warning, and the effective limits are reported back in `index_refresh` (`files[]`).

| Limit | Default value | Notes |
| --- | --- | --- |
| Input file size | 100 MB (`max_file_bytes`) | Above this the file is skipped (`skipped`, with `size_bytes`/`limit_bytes` in `files[]`); the library input guard follows this cap |
| Extracted text (output) | 10 000 000 chars per PDF (`max_output_chars`) | Output cap; raising the glyph budget above 2× this cap does not help — this cap binds first |
| Total glyph budget | 20 000 000 (`max_total_chars`) | Counts glyphs including repeated extraction (the converter makes two passes, pdfplumber + pdfminer), so 20M glyphs ≈ 10M output chars in normal prose |
| Glyphs per page | 100 000 | `max_chars_per_page`; internal, not configurable; not binding on normal pages |

The page equivalent depends on density: ~6 600 pages at 1 500 chars/page · ~5 000 at 2 000 · ~4 000 at 2 500 · ~3 333 at 3 000 · ~2 500 at 4 000 (dense). Anchors measured above: 952 pages = 2 278 941 chars (~2 394/page) and 1 313 pages = 3 344 734 chars (~2 548/page), so a field book at ~2 500 chars/page fits up to ~4 000 pages — roughly 3× the 1 313-page book.

If a PDF exceeds a character cap it is not indexed, and `files[]` records which limit bound (`limit_kind`/`limit_chars`, plus the file size) — not corruption; the converter tools answer with that same limit instead of an unreachable-source error. Image-heavy PDFs may hit the file-size cap before the character cap.

### API providers (field measurements)

Same pipeline, other provider, other time: the wall times below are dominated by the provider round trips, with local extraction included in every row. Raw field data (beta.17, 2026-12-15): [docs/diagnosis/beta17-field-report.md](docs/diagnosis/beta17-field-report.md).

| Provider / model | Work | `elapsed_ms` (wall `index_refresh`) | Requests / tokens reported | Cost reported |
| --- | --- | --- | --- | --- |
| OpenCode Go `qwen3-embedding-8b` (4096 dims) | Refresh A: 16 + 335 = 351 pages | 24m32s (1472.24 s) | 97 requests; 31.0k input tokens; 0 output | < $0.01 |
| OpenCode Go `qwen3-embedding-8b` (4096 dims) | Refresh B: 444 pages alone (527068 chars extracted) | 10m18s (617.66 s) | — | — |
| OpenRouter `nvidia/nemotron-3.5-embed-8b:free` | 16 + 444 + 335 = 795 pages reindexed after a model change | 3m10s (190.29 s) | — | $0 (free tier) |
| OpenCode AI `text-embedding-3-small` (1536 dims), beta.19 | Refresh: 5 PDFs (16+335+444+952+1313 = 3060 pp), 4983 new rows (1315→6298) | 43m28s (2607.5 s) | 5327 requests; 2.0M input tokens; 0 output | $0.04 |

Field measurement on beta.22 (`text-embedding-3-small` via litellm/API, host `opencode.ai` according to field `rag_status`): 5 PDFs indexed in 2 `index_refresh` runs.

| PDF | Pages | Per-file time (ms) |
| --- | ---: | ---: |
| `16-pages.pdf` | 16 | 17,381 |
| `335-pages.pdf` | 335 | 164,926 |
| `444-pages.pdf` | 444 | 197,300 |
| `952-pages.pdf` | 952 | 436,373 |
| `1313-pages.pdf` | 1,313 | 464,662 |
| **Total** | **3,060** | **1,280,642** |

**Note:** sum of per-file times ≠ wall-clock elapsed per run (284,185 ms / 470,990 ms) due to internal parallelism — do not add runs or compare against the per-file sum. Local-model run failed; no timings recorded.

### Local provider (field measurement, beta.23)

First local-provider field benchmark (Obs.4): beta.23 vault, root `00-resources/` only (`INDEXER_DIR`), local provider with `sentence-transformers/paraphrase-multilingual-mpnet-base-v2` — a user-chosen model; the wizard preselects no default. The device was not recorded in the field report. Per-file times below are the integer millisecond values reported by `index_refresh()` in `files[]` (status `indexed` for all six); totals are integer ms as reported.

| PDF | Pages | Per-file time (ms) |
| --- | ---: | ---: |
| `00-resources/ejemplo.pdf` | — | 10056 |
| `00-resources/16-pages.pdf` | 16 | 32130 |
| `00-resources/software/335-pages.pdf` | 335 | 385134 |
| `00-resources/libros variados/444-pages.pdf` | 444 | 385376 |
| `00-resources/952-pages.pdf` | 952 | 495156 |
| `00-resources/1313-pages.pdf` | 1313 | 520519 |

**Totals (integer ms as reported):** internal `elapsed_ms` = 658227 ms; wall-clock measured around the call = 686845 ms. The per-file sum (1828371 ms) is not the wall-clock elapsed (see caveats).

- **Parallelism:** `index_refresh()` processes files with internal parallelism (up to 4 in flight), so per-file times overlap — do not sum them or compare their sum directly with wall-clock elapsed.
- **`files[]` scope:** by design, `files[]` lists only binary documents and files with problems. The tool reported 7 scanned/indexed files but listed 6: the seventh was a non-binary text file and therefore does not appear. 7 vs 6 is expected, not missing data.
- **Same corpus:** the same six documents as the beta.22 API-provider field table directly above (`ejemplo` + 16/335/444/952/1313 pages), so the local-vs-API comparison is apples-to-apples. No search latency or token figures are claimed from this report.

**API-provider notes (continued).**

- **Manual probe (not a table row):** 1 Go call = 8330 ms (8.33 s), reported as "Embedding OK: dims=4096, latency=8330ms" plus "Download: none (API model)".
- **Per-request latency:** ≈1.5 s/request observed on the Go provider dashboard during refresh A.
- **Derived rule of three (derived, not measured):** cost ≤$0.01/351 pages ⇒ ≤$0.028/1000 pages at this density (unrounded bound $0.02849/1000 pages); ≤$0.01 for 31.0k reported input tokens ⇒ ≤$0.32/1M reported tokens (unrounded $0.3226/1M). Time: Go ≈4.2 s/page wall (refresh A) and ≈1.39 s/page (refresh B), local extraction included; OpenRouter ≈239 ms/page wall, and subtracting the local extraction above (≈149 s for the three documents: 3.5 + 50.6 + 95.1 s) leaves ≈41 s of embedding + upsert ⇒ ≈52 ms/page (derived).
- **Honest flag:** the dashboard's 31.0k reported input tokens do not match chars/4 (≈250k for ~1.05M extracted chars). They are published exactly as the provider reported them: cost is extrapolated over **reported** tokens and time over **measured** pages/chars. No cause for the mismatch is claimed.
- **Beta.19 field note (not a benchmark):** persisted probe 461 ms; in-run latency-gate attempt 1 measured 1313 ms; per-file extraction on NTFS-3G took 19.7–520.9 s (concurrent across files — the table above is btrfs/NVMe and is not comparable). ≈1 request per chunk: embeddings were awaited one chunk at a time, so ~5k chunks became ~5k requests at ≈401 reported tokens/chunk; `0.1.0-beta.20` groups them in batches of 64 (150 chunks ⇒ 6 requests on the pinned batcher). See the [beta.19 diagnosis](docs/diagnosis/beta19-field-report.md).
- **Local vs API:** local on this host is ≈9.9 s/16 pages, ≈159 s/335 pages, $0 marginal, and `search` under the <500 ms criterion; Go `search` was observed at 2820 / 6865 / 4715 ms (2.8–6.9 s). Same pipeline with another provider gives another time: latency is tied to the provider, cost was ≈0 in both measured cases, and the variable is time (plus free-tier limits).
- **Beta.18 latency gate:** on API embedders, `index_refresh` makes 1 probe call first and aborts without indexing if it takes over 10 s ([spec-mcp-server](specs/spec-mcp-server.md) §Amendment beta.19, D-GATE). (`0.1.0-beta.20`: single-shot on 429 with a hard `wait_for` bound per attempt and up to 3 slow attempts; see the [beta.19 diagnosis](docs/diagnosis/beta19-field-report.md).)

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
| `E_MODEL_MISMATCH` after changing the model by editing the TOML by hand | The index was built with a different model. Ask the agent in OpenCode to reindex, or run `uvx tepochcalli config embedder` to change model through the wizard, which rebuilds the index; do not swap provider/model in the TOML without reindexing |
| Device error (CUDA requested with no CUDA available, or a torch mismatch) | Run `uvx tepochcalli config embedder` and choose CPU or another device compatible with your hardware; do not change provider/model by hand to work around it |
| Invalid API key or `429` from the embedding provider | Correct the key in `.tepochcalli/tepochcalli.toml` under `[embedding]` (`api_key` / `env_name_api_key`), or via `uvx tepochcalli config embedder`; on `429`, wait for the provider limit to reset and ask the agent to reindex. Never share the key or paste it into the chat |
| A large PDF is skipped during indexing | Check `files[]` in the refresh result: `limit_bytes` / `limit_chars` names the bound that was hit. Raise the `[extraction]` values in `.tepochcalli/tepochcalli.toml` within the documented ranges (see [Per-document extraction limits](#per-document-extraction-limits)) and ask the agent to reindex |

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
