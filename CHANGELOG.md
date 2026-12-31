# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

> Earlier pre-release detail (the 0.1.0-beta.1 … 0.1.0-beta.26 series) is kept in git history (`git log -- CHANGELOG.md`) and in the corresponding wheels on PyPI; this file carries one curated section per stable version.

## [0.1.0] - 2026-12-29

First stable version, prepared 2026-12-29: one curated summary of everything the pre-release series delivered, plus the final field fixes. Upgrading from any earlier build gets the full set below; a model-index change still requires a re-index.

### Added

- **Local MCP server `tepochcalli-rag`** (stdio, no port) with seven tools — `search`, `index_refresh`, `add_source`, `rag_status`, `convert_document`, `convert_base64`, `list_formats` — returning cited hybrid ANN+FTS results under the token budget.
- **Incremental RAG engine**: a **cocoindex** flow over embedded LanceDB under `.tepochcalli/`, with in-process **markitdown** extraction for PDF/DOCX/PPTX/XLSX/XLS and multi-root indexing from the roots declared in `INDEXER_DIR` (`00-resources/` by default), with vault-relative citations.
- **Rust console wizard** (`dialoguer` + `indicatif`) distributed as a `uvx` PyPI wheel with the payload embedded: `install` / `update` / `remove` / `config embedder`, per-operation stages I/U/C/D/R, atomic staging rename, honest progress with a real total only, and a leveled log. The host needs neither Python nor Node: `uv` is bootstrapped SHA-256-verified from the state directory, and the install destination defaults to the current directory (`--vault` still wins).
- **No-default embedder choice**: there is no preselected model — type a HuggingFace ID (sanitized to embedding tags and verified by the `test-embed` gate, with a hardware badge from real metadata) or choose an API provider (`api_base`/`api_version`, single construction, manual probe with `last_probe`), or configure later and run `degraded` with `E_NO_EMBEDDER`. The device is explicit (`cpu`/`cuda`/`cuda:N`), the torch variant follows the device and the probed compute capability (`cpu`/`cu126`/`cu130`/`rocm714` extras), and a gate failure offers an explicit CPU retry — never a silent fallback.
- **Change-embedder snapshot reuse**: the model screen lists the already-installed snapshots (`<hf-id> @ <sha7> (Weights …) [(active)]`) and picking one reuses the materialized revision verbatim with no download and no network; a typed ID keeps the verified HEAD-pin path. No row is preselected.
- **Configuration in `.tepochcalli/tepochcalli.toml`** (gitignored, `api_key` at `600`): `[embedding]` (provider, model, device, `trust_remote_code`, `precision` `fp32`|`fp16`, `idle_unload_seconds`), `[chunking]` (1536/192 bytes by default, bounded and preserved verbatim by Change/Delete), `[extraction]` limits (weight/glyphs/output characters, sanitized with warning + default), and the canonical `MODEL_DIR` environment.
- **`rag_status` diagnostics** (additive only): configuration problems, effective `config.extraction`, `config.model_dir`, the configured/available/last-refresh root sets, the API base host, the in-progress conversion flag, `last_probe`, and `trust_remote_code` — plus, after a device refusal or an all-fail rebuild, a `degraded` signal carrying the last observed cause, while an empty but never-failed index still reports `ok`.
- **Model lifecycle**: a VRAM preflight before any local load or wipe that answers the additive `E_INSUFFICIENT_VRAM` (`cause`, `free_mib`, `required_mib`, remedy hint) without touching the existing index; child-owned local writes in a fresh `tepochcalli_flow refresh` process so the long-lived MCP parent never holds the write model; the read model unloaded after local writes and after the idle TTL with lazy reload; and a model-swap wipe-then-rebuild on mismatch (preflight first, then wipe only the dataset/engine-state dirs, rebuild, honest empty index on all-fail).
- **Payload vault**: numbered folders (`00-resources/` input, `01-…05-…` agent trays, templates), 5 agents and 9 commands (`/rubric` … `/update`), 40 skills including `latex-document-skill`, and a harness-agnostic vault `AGENTS.md`.
- **API latency honesty**: an `index_refresh` latency gate with the additive `E_PROVIDER_LATENCY` and `details.cause` (`latency_gate`/`rate_limited`), a single-shot direct read path so the first 429 surfaces in seconds instead of exhausting retries, and batched write embeddings (API window 64).
- **Headless install**: `install --non-interactive --model <id> --revision <sha40>` installs without a TTY; invalid uses exit before touching network or TTY.

### Changed

- **Console wizard replaces the full-screen TUI** (ADR-019): sequential screens with cleanup between them, a visible selector and the resolved vault path, the installed model/device in the header, `Esc` back from text prompts, confirmation before proceeding, and canonical `remove`.
- **Update propagates the payload policy**: Update replaces the vault's `permissions` array wholesale with the payload's (and warns, naming the U1 backup; the user's other top-level keys and `mcp.servers.*` stay conservative), migrates the real TOML keys in U2 (`api_key_env` → `env_name_api_key`, commented `[extraction]` block), and announces any device-extra flip at the gate before charging it; `config embedder` only updates configuration, never the venv.
- **Managed MCP timeouts are imposed**: the `tepochcalli-rag` entry now pins `timeout.startup` and `timeout.catalog` to 180000 ms (`execution` unchanged) and the wizard merge imposes both on existing vaults, so the first OpenCode open after an update is not killed by the host's 30 s defaults.
- **cocoindex 1.4 chunking** starts chunks at the ATX heading line: heading citations now include the opening heading of extracted documents, and a full re-index is required when updating across it.
- **Dependency refresh** (ADR-029): cocoindex, markitdown, litellm and divergent torch per extra (CPU/ROCm newer than the CUDA indexes at the time), plus the Rust toolchain pins; the dependency diet keeps only the two engine libraries (cocoindex + markitdown) as direct payload dependencies.
- **Index build deferred**: install no longer builds the index (it writes `index-meta.json`); the first `index_refresh` builds it, and changing the model warns that a re-index follows. Renaming or moving a file no longer re-extracts or re-embeds (content memo with path re-sealing), and `search` no longer projects the whole index per query.
- **Documentation and codebase in English** (ADR-032/033): wizard UI, docs, comments, MCP wire texts and logs; the README carries the field benchmarks and an end-user Troubleshooting section.
- **Wizard surfaces**: V-19 shows only the dependency delta, the V-20 gate is opt-in, download weight is the real preferred-format figure labelled “Weights”, a persisted `cuda*` device with no NVIDIA GPU detected is annotated as unavailable, and the GPU probe distinguishes “tool absent” from “probe failed”.

### Deprecated

- The `uvx` wheel is the installation channel; the GitHub Releases tar + sidecar and `--payload-url`/`--payload-sha256` survive only as compatibility paths for old releases, and the payload now travels embedded in the wheel.
- The wizard no longer honours `TEPOCHCALLI_RELEASE_BASE_URL` (the Releases sidecar/tag resolution cluster is retired).

### Removed

- The full-screen TUI (`ratatui`/`crossterm`), the embedded preset catalog and any default-model preselection, and the wizard commands `reindex`, `uninstall` and `desinstall` (the remedy for a stale index is `index_refresh()` through MCP; canonical `remove` replaces the aliases).
- The standalone `markitdown-mcp` payload server (conversion is an in-process library function shared by the engine and the converter tools) and the former Docling/`torchvision` stack.
- The old `api_key_env` TOML key with no alias: an unmigrated customised key warns and uses the default until renamed (Update migrates it).

### Fixed

- **Gate order and typed device refusal**: the index-mismatch check now runs before the device guard, so a real mismatch reaches the wipe-rebuild path even on an unusable `cuda*` device; a device failure without a mismatch answers `E_INSUFFICIENT_VRAM` with `cause=device_unavailable` and a CPU hint — `E_MODEL_INVALID` no longer covers device failures.
- **Local-CUDA embedding resilience**: on-device embedding now runs in a window of 8 (API stays 64) with one document in flight; a device OOM releases the cache and halves the window 8→4→2→1 before failing the file as `embed_failed` with `out_of_memory`, preserving chunk order. CUBLAS allocation failures classify as `out_of_memory` (the wire vocabulary does not grow), and the parent prefers a classified cause.
- **Large-PDF indexing**: very large valid PDFs (952/1313 pages in the field) that the extractor's own default limits rejected as “corrupt” now index under the configurable `[extraction]` limits, and `index_refresh`/`files[]` plus the converter report the limit that actually failed instead of a generic error.
- **Embed-failure honesty**: `files[]` distinguishes `embed_failed` from `extraction_failed` with a closed cause vocabulary (`auth`, `not_found`, `bad_request`, `rate_limited`, `timeout`, `network`, `out_of_memory`, `device_unavailable`), a W=3 circuit breaker stops hammering a failing provider, and child failures surface a cause line instead of a truncated stderr tail. Headings are derived only where the extract carries ATX (honest `null` otherwise).
- **MCP robustness**: synchronous conversion waits in a cancellable subprocess bounded by `timeout.execution` (no orphaned parsing, output written only on completion); pipe close exits cleanly with no traceback; a persistent rotated log under `.tepochcalli/logs/` (secrets redacted) keeps `stdout` JSON-RPC-only; the read embed is serialized in a dedicated loop; one startup line (pid, version, monotonic) is emitted and the Hub library is imported lazily, so the server boots without `torch`/`huggingface_hub`; Update pre-warms bytecode best-effort once the payload is in place; every Python launch uses `-P`, preventing module shadowing from the vault directory.
- **Wizard correctness**: progress now shows under `TERM=dumb`, Windows compilation is restored, the config temp file is born `0600`, an unreadable config is never deleted on abort, Change-embedder is cancellable and no longer re-downloads an installed snapshot, C3 preserves unknown `[embedding]` keys (`precision`, `trust_remote_code`), typed, causal gate timeouts; Ctrl+C/SIGINT compensates via atomic staging (preflight before the first write), and a `cuda*` device over a CPU torch build is rejected before persisting.
- **Cold-start honesty**: the first indexing and the first search pay the in-process load cost once; the documented steady-state figures exclude that warm-up, and the read model reloads lazily after writes/idle unload.

### Security

- **Vault boundary (B′)**: converter and `add_source` inputs and outputs must stay inside the vault (`file:` outside the vault is rejected before anything touches disk); `add_source` validates its path before creating directories; symlinks are rejected or bounded to the vault, including tar members and `.bak` files; the wipe confines its engine-state path to `.tepochcalli/`.
- **Secret handling**: the API key lives only in the gitignored `tepochcalli.toml` at `600` (never in `opencode.json` output); secrets are redacted from panels, logs, announced URLs and error text; the manual API probe makes exactly one call and saves nothing on failure.
- **No implicit code execution**: downloads never inherit `trust_remote_code` (explicit parameter only), shard names are validated before use, archive extraction is two-phase with member validation (the `zip` CVE fix), and the local MCP server stays on stdio — never exposed over the network.
- **Permissions hygiene**: the global `permissions` array was pruned from 324 to 298 rules after re-verifying 26 shadowed entries with the glob simulator (zero effective-policy change; the intentional shell/read secret mirrors are kept and the dead `export PATH=[^$]*` glob was corrected), and the shadow detector now covers the global array.

---

### Contributing to the CHANGELOG

Add new entries under a fresh `## [Unreleased]` section above `## [0.1.0]`, grouped by the Keep a Changelog categories above, in English with ISO dates; rename that section to the new version when it is cut.
