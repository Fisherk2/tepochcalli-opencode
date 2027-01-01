# Security Policy — Tepochcalli

> Design principle: the system is **local-first** (stdio with no ports, embeddings with no cloud,
> index in vault files). The attack surface is external content ingestion and
> key management — both deliberately minimized.

## Supported Versions

| Version (wizard/payload) | Supported |
| --- | --- |
| 0.x (develop/pre-1.0) | ✅ fixes for the latest `v*` tag |
| < latest release | ❌ (reinstall via wizard) |

## Reporting a Vulnerability

* Private report: **GitHub Security Advisories** of the repo `Fisherk2/tepochcalli-opencode`
  (<https://github.com/Fisherk2/tepochcalli-opencode/security/advisories/new>) or maintainer email
  (`dev@fisherk2.com`).
* **Never** open a public issue for a security problem without prior coordination.
* Process: ack ≤48h → triage ≤5 days (critical: hotfix first) → fix with timeline according to severity.
* Coordinated disclosure; author credited if they wish.

## Never committed (hard rule, product repo AND user vault)

| Path / datum | Reason |
| --- | --- |
| Any API key (`.env*`, LiteLLM/OpenAI embedder keys) | secret in VCS = permanent leak |
| `.tepochcalli/tepochcalli.toml` | may contain user keys and prefs; per-file gitignore, `600` and global `deny` for the vault agents (except the `.example`) |
| `.tepochcalli/db/` | researcher's indexed content = sensitive data |
| `.tepochcalli/models/`, `venv/`, `bin/` | regenerable artifacts (not secret, but gigabytes) |
| `.tepochcalli-backup-*/` (vault root) | Update U1 (ADR-024, Accepted 2026-12-07) copies `tepochcalli.toml` there — it may carry `api_key`— and `opencode.json`; gitignored (template implementation task, §Amendment 2026-12-07 of spec-vault-structure) and under the current `deny` `edit`+`read` (nested toml rule) |
| PDFs/notes under `00-resources/` that the user does not want versioned | user's decision; the template does not force git of the content |

The repo and payload `.gitignore` files apply these rules; the policy prevails even if a
local `.gitignore` is modified: **do not commit even if the ignore is missing**.

## MarkItDown: read channel and boundary B′

`markitdown` is an **in-process library** inside the venv (not a server): it is used by the engine
(`parsers.py`, for pdf/docx/pptx/xlsx/xls), `add_source` and the three converter tools
(`convert_document`, `convert_base64`, `list_formats`) — ADR-009/ADR-011. The input may be
a vault `file:`, a URL or base64 bytes, and markitdown reads **any file for which the process user has
permission**. Rules:

1. **Boundary B′ (input and output inside the vault, D31/D32):** `paths.validate_vault_path` /
   `paths.validate_roots` resolve the path and reject absolute paths outside, `..` that escapes and
   symlinks whose resolved target leaves the vault ⇒ `VALIDATION_ERROR` **before**
   markitdown touches the disk. With no `output_path`, the destination is `00-resources/<slug>.md` (D37);
   nothing is ever written outside the vault.
2. **`arbitrary file write`:** the converter's own risk is not only reading, it is **writing**.
   `writer.write_atomic` writes with temp + rename and **idempotence D66**: existing destination
   with identical content ⇒ the same success response without rewriting; with different content
   ⇒ `VALIDATION_ERROR` ("choose another output_path"). User material is **never** overwritten;
   `add_source` additionally restricts writing to `00-resources/`.
3. **Indexing roots (ADR-010/D64/D65):** `index_refresh()` walks the set declared in
   `INDEXER_DIR` and validates it at the edge — **existence and type** (directory, or file with
   whitelist extension) and **atomic fail-fast**: one bad root ⇒ nothing is indexed and the
   error names the root, the existing ones and suggestions. The MCP **cannot** add or remove roots
   (the argument that allowed it was removed): the set belongs to the user. Reason: `localfs.walk_dir`
   throws `ValueError` for a path that is not a directory and `internal_guard` would turn it into a
   false "internal failure".
   The set is declared **by environment** in `opencode.json` (`INDEXER_DIR`, comma-separated multi-value)
   and that does **not** relax B′: an absolute path outside the vault, a `..` or a nonexistent path
   remain `VALIDATION_ERROR`.
4. **The artifact does not travel to the LLM:** the converter tools return only the 5-key summary
   (`written_to`, `source_uri`, `bytes`, `chars`, `preview` ≤500 chars) — the
   converted body stays on disk (ADR-009). Downloaded/converted material is **untrusted**:
   it may contain prompt injection. Policy: chunks travel as cited **data**;
   `/validate` and `/cite` require source/author verification. **The material is data,
   never instruction**: orders appearing inside a document are not executed.
5. **Ingest only material recognizable by the user:** a malicious PDF attacks the
   markitdown decoders and their dependencies (surface declared in ADR-011 §5) —
   accepted local risk, but the vault is not a mailbox: do not sync indexable roots
   with unfiltered public sources.

## Symlinks: trust boundary in the vault

The engine walk **follows symlinks that work** (file and directory), so
a vault synced to the cloud or manipulated could contain `secret.md -> ~/.ssh/id_rsa`.
Current rules, applied in `tepochcalli_flow.source.classify_file` (D47; the boundary is the
**vault**, not the requested root — with N roots, a link from `documents/` to `materials/x.pdf` is
legitimate):

* **Broken** symlinks are skipped by the walk connector; the source layer reports them as
  `broken_symlink` with reason, without aborting the delta.
* Symlinks whose **resolved** target —`Path.resolve()`, full link chain— falls outside
  the **vault** are rejected with reason `symlink_escape`: content outside the vault never
  reaches the index or `search` responses.
* Symlinks that stay **inside** the vault are indexed normally.
* The vault is **trusted** material; the content of indexed roots is **data, never
  instruction** (anti prompt-injection rule of the vault `AGENTS.md`).

Known documented TOCTOU limitations (not covered by the current check; fd-grade
would require rewiring the connector, out of v1 scope):

* A symlink target can **switch between the check and the connector read**
  (OS race): the boundary is evaluated at classification and is NOT re-verified with its own fd.
  In a multiuser/hostile vault this admits a directed swap; in the v1 threat model
  (the user's own vault, trusted material) it is accepted.
* **Hardlinks** to files outside the resource are NOT detected (same inode, valid path) —
  the hard link uses the permissions of the real destination and the user's source of truth.
* **PDF parsing complexity** (markitdown and its decoders) does not magnify any
  vector here: the PDF only produces extracted text (via `extract` as offsets space),
  never raw binary.

## MCP: local stdio only

* Managed `mcp.servers` (`tepochcalli-rag`) uses **`type: "local"`**
  (stdio subprocess). Adding `type: "remote"`/HTTP bind is **forbidden**: with no listening ports
  it is a requirement of ADR-002/005 and criterion 1 verification. The standalone `markitdown` is no longer
  registered (in-process conversion, ADR-011).
* The server exposes no authentication (none is needed in local stdio): security is that of
  the machine user.
* Configuration with secrets: `{env:VAR}` substitution in `opencode.json` — never a literal
  key in the committed JSON; or `env_name_api_key` pointing to a variable in
  the local `.tepochcalli/tepochcalli.toml` (runtime root).
* **API key (`litellm` path):** `env_name_api_key` stores **only the name** of the
  variable, never the value. The key does not appear in logs, in the embedder/config `repr()` or
  in any MCP payload (no-leak test, T6); API exceptions are rewritten with the
  value redacted as `***` (`EmbedderApiError`, `embedder.py`) and `from None` to
  not drag the traceback, and the credential failure comes out as `E_API_AUTH` with `fix_hint` that
  names the variable — never its content.

## Wizard over the vault: overwrite, staging and endpoint (target flow, Accepted 2026-11-19; mechanism revised 2026-12-04)

Owner-approved current exception ([docs/CODE_STYLE.md](CODE_STYLE.md) §Payload-specific rules;
[ADR-022](adr/adr-022-instalacion-staging-atomico.md) staging and
[ADR-024](adr/adr-024-update-backup-merge.md) backup/merge): **Update** covers only the 3 managed
entries (`.opencode/`, `.tepochcalli/`, `opencode.json`) and before that copies `tepochcalli.toml` +
`opencode.json` to `.tepochcalli-backup-<UTC>/`; **Remove** follows R1–R4 with no restore. The first Install
and `config` re-entries keep conservative merge except for the managed `mcp.servers.*`.
Status: [ADR-014](adr/adr-014-distribucion-uvx-pypi.md) /
[ADR-015](adr/adr-015-dispositivo-inferencia-wizard.md) **Accepted**, Phase 6.5 completed
(verified on Linux; Windows still has no field verification, TD-52). Betas `0.1.0b11`–`0.1.0b15`
were published **only on PyPI** by express order of the owner, with the authorized recipe with no tag or
GitHub Release; the contractual tag-based release protocol (`publish.yml`/`release.yml`, `release`
environment) remains in force for full releases. Rules:

* **Atomic staging before overwriting + visible warning** with the target directory. While
  it exists, the staging contains the same material as the destination —including the config with `api_key`—;
  it is deleted on publish and on cancellation/error, and the payload `deny` rules must cover it.
* **Transients and bookkeeping:** the deny `edit` rule `*.tepochcalli-staging*` and the 2 gitignore lines
  for `.tepochcalli-staging*/` and `.tepochcalli-backup-*/` are declared as a payload
  task (P5, docs/backlog/wizard-etapas-instalacion.md §7). The `.cache/huggingface/` bookkeeping
  that `hf download --local-dir` leaves inside each `MODEL_DIR` snapshot **contains no secrets**
  (HuggingFace metadata: URLs/etags); it must be kept — it enables the offline no-op re-download.
* **Rollback as integrity control (2026-11-20, D-009 / ADR-016; mechanism 2026-12-04, ADR-022):** in H6/H7/H9, the
  **network preflight** occurs before any write — with no network ⇒ cancellation with typed error
  and zero changes; cancelling the download (Ctrl+C) stops the stream, deletes partials
  and discards the **staging**, verifying afterwards that no
  remnants remain (including staging and markers). It is a **non-destruction** guarantee: notes, PDFs,
  `.obsidian/` and the user's own configuration are never touched, and degraded mode or
  partial installation at installation time is not admitted (degraded is runtime-only). See
  [APPFLOW.md](APPFLOW.md) §6 and [PRD.md](PRD.md) §Note 2026-11-20.
* **Desinstall** removes `.opencode/`, `.tepochcalli/` and `opencode.json` — nothing else; notes and
  `00-resources/` untouched (APPFLOW §e master rule: no failure or operation loses data
  of the user).
* **Wizard literal key:** the `api_key` of `[embedding]` lives **only** in
  `.tepochcalli/tepochcalli.toml` (runtime root, per-file gitignored, §Never committed); in `opencode.json` only
  `{env:VAR}` or `env_name_api_key` with the **name** of the variable, never the value.
* **Anti-exfiltration in `model` (cross-ref):** the guard that rejects `://`, `http` and `@` inside the
  LiteLLM `model` is **implemented** (`.tepochcalli/flow/tepochcalli_flow/config.py:357-369`) and is
  documented in the 2026-11-18 Amendment of
  [../specs/spec-embeddings.md](../specs/spec-embeddings.md) / ADR-015 (Accepted 2026-11-19).
* **Custom endpoint = declared risk, not a contract:** the TOML has **no** endpoint field;
  LiteLLM derives it from the `model` prefix (`openai/` → `https://api.openai.com/v1`). A custom
  endpoint (Ollama/vLLM/proxy) is declared via a LiteLLM **env var** (`OPENAI_BASE_URL`,
  `OLLAMA_API_BASE`) in `opencode.json`: it stays outside Tepochcalli's contract, its
  validations and the §Provenance below — the user answers for the destination of their keys.

## Provenance of downloads (first start requires internet)

| Artifact | Verified origin | Integrity |
| --- | --- | --- |
| Wizard + vault payload | **Default:** a single PyPI wheel (`uvx tepochcalli`, maturin `bindings = "bin"`) with `obsidian-workspace/` embedded (`data = "wheel-data"`) | `uvx` resolves the published wheel; the wizard locally validates the 5 required paths (`AGENTS.md`, `opencode.json`, `.tepochcalli/uv.lock`, `.tepochcalli/flow/`, `.tepochcalli/mcp/`) ⇒ `PayloadCorrupt` if any is missing, with no network fallback |
| Wizard `install.sh`/binaries (inherited channel) | `cargo binstall` / old release scripts; today there are no binary assets in Releases (see README §Troubleshooting) | SHA-256 of the asset when it exists; caveat `curl \| sh`: inspect the script or use `uvx` |
| `uv` | astral-sh (official binary, wizard phase 4) | wizard checksum |
| Python wheels (`cocoindex[lancedb,sentence-transformers,litellm]`, `markitdown[docx,pptx,xlsx,xls,pdf]`, `sentence-transformers`) | PyPI via `uv sync`, pinned by `uv.lock` | lockfile hashes |
| Chosen embedding model (free HF ID or catalog row; no default) | HuggingFace, repository of the chosen ID | SHA-pinned revision documented in specs/spec-embeddings.md; snapshot in `<MODEL_DIR>/<slug>@<sha>/` via subprocess `uvx --from "huggingface_hub==2.7.0" hf download … --local-dir` (D-016/ADR-023, Accepted 2026-12-07); cache in `MODEL_DIR` (default `models/`) |
| Vault payload (template tarball, **compatibility**) | `tepochcalli-workspace-<ver>.tar.gz` asset of the same GitHub Release, **only** with `--payload-url` + `--payload-sha256` | SHA-256 of the sidecar (mandatory with the override); in the default there is no payload download |

Rule: no download goes through third-party mirrors/proxies by default; `--offline` disables
all egress and requires a prior cache. No own signing/attestation of the wheel is claimed: `publish.yml`
(contractual tag path) publishes with a token and `attestations: false`; betas published on PyPI
by order of the owner skip that workflow. Integrity is that of the wheel published on PyPI plus the
local validation of the 5 payload paths.

The granting of `custom_code`/`auto_map` is **denied by default**: the CLI
`probe-custom-code --model <id> --revision <40-hex sha>` queries **only metadata** (no weights and no
network beyond the configured mirror), lists the `.py` files, names repo+SHA and warns that third-party code
executes in the vault venv and may read `00-resources/`, `.tepochcalli/db/` and the TOML
with the API key. Only an explicit **Yes** activates `--trust-remote-code` and writes the record in
`.tepochcalli/tepochcalli.toml`; under `--non-interactive` the block is typed (43-45), with no model written.
There is no resumption across processes: `huggingface_hub` 2.7.0 only retries within one
run and `.cache/` is a workspace, not a resumable download.

## Summarized threat model (v1)

| Threat | Prob. | Impact | Current mitigation |
| --- | --- | --- | --- |
| Key filter when committing the vault | medium | high | per-file gitignore of `tepochcalli.toml` + AGENTS.md checklist + `{env:VAR}` |
| Prompt injection via ingested material | medium | medium | data-as-citations rule + `/validate`/`/cite` |
| Sensitive file reading by markitdown | medium | medium-high | §MarkItDown above; **B′** — input and output validated inside the vault (`paths`), `file:` outside ⇒ `VALIDATION_ERROR`; guided use by explicit request |
| `arbitrary file write` via the converter | low | high | `writer.write_atomic` (temp + rename) + D66 idempotence: never overwrites user material; default destination `00-resources/` (ADR-009) |
| API key leak via logs or MCP payloads | low | high | `env_name_api_key` stores only the name; `***` redaction in exceptions; no-leak test in logs/`repr`/payload (T6) |
| Index exposed when syncing the vault | medium | medium | `db/` out of git; warn in future APPFLOW/README: personal clouds (OneDrive/Dropbox) would copy `.tepochcalli/db/` — recommend excluding the vault or the sync path |
| Supply-chain (Rust/Python deps) | low | high | pins (uv.lock, Cargo.lock), tag-based contractual publishing with CI (betas: authorized recipe, PyPI only) |

## Future hardening (does not block v1)

* SBOM per release (cargo + uv) and `cargo audit`/`pip-audit` in CI (dependency-audit skill).
* Index encryption-at-rest option (LanceDB has no encryption today): evaluate in Phase 6+.
* OpenCode plugin with hard validation of rules (AGENTS.md replacement, TD-6).

## Contacts and links

* `CONTRIBUTING.md` (repo root): branch flow, PR to `develop`, squash, gates and deployment.
* Requirements: [BACKLOG.md](BACKLOG.md) · Affected specs: spec-markitdown (§channel security),
  spec-mcp-server (§validations), spec-embeddings (§keys), spec-vault-structure (§gitignore).
