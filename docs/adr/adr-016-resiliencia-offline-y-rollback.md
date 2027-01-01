# ADR-016: Offline resilience and cancellable rollback in wizard installation

* **Status:** Accepted 2026-11-20
* **Date:** 2026-11-20
* **Age:** 2026-11-20 (decision in force since the owner's order)
* **Decision Makers:** Fisherk2 (repo owner; direct source: "Fisherk2's order, 2026-11-20"); Architect (drafting)
* **Consulted:** [ADR-007](adr-007-seleccion-embedder-instalacion.md) (D7.1 "Embedding provider" menu, D7.3 `--offline`, D7.4 re-entry), [ADR-008](adr-008-transparencia-hardware-cambio-modelo.md) (D8.4 atomic swap with rollback), [ADR-014](adr-014-distribucion-uvx-pypi.md) (`uvx` channel, version), [ADR-015](adr-015-dispositivo-inferencia-wizard.md) (elective `device`); [spec-installer-wizard](../../specs/spec-installer-wizard.md) §Phases / §Failure UX / §Target use cases H6-H8; [spec-embeddings](../../specs/spec-embeddings.md) §Model cache / §Edge-case matrix / §Amendment 2026-11-18
* **Informed:** author of the wizard (Rust, `crates/tepochcalli/`), maintainers of `specs/spec-installer-wizard.md` and `specs/spec-embeddings.md`, vault users
* **Traceability:** docs/BACKLOG.md §2 / US-H6 (🔵 Install), US-H7 (🟢 Update), US-H9 (🟣 Change Embedder) + decision §4 D-009 (recorded in the BACKLOG by Fisherk2's order, 2026-11-20); [spec-installer-wizard](../../specs/spec-installer-wizard.md) §Amendment 2026-11-20; [spec-embeddings](../../specs/spec-embeddings.md) §Amendment 2026-11-20
* **Pointer:** the `## Amendment 2026-12-04 (Accepted)` at the end delegates the **mechanism** of rollback of §2.2/§2.3/§5 to [ADR-022](adr-022-instalacion-staging-atomico.md) (atomic staging, no journal or backup). R-offline-1 (preflight), R-offline-2 (typed cancellation) and R-offline-4 (boundary with the `degraded` mode) remain in force.

> **Scope note:** this ADR **REFINES** (does not replace, delete or re-edit) ADR-007,
> ADR-008, ADR-014 and ADR-015, and the **H7/H8 backup** behavior described in
> `specs/spec-installer-wizard.md` §Target use cases. The four cited ADRs stay
> **byte-identical**; the wording precedent is ADR-008's own Traceability ("refines,
> does not replace"), followed by ADR-015. It adds a bounded integrity guarantee to
> **installation/embedder change**, without touching the runtime degraded mode or the channel.
> This ADR modifies no code: the evidence is `declarado` until its implementation.

## 1. Context

The target use cases H6 (🔵 Install), H7 (🟢 Update) and H9 (🟣 Change Embedder) require network:
download of `uv` wheels (`cocoindex`, `markitdown`), of the payload and, for local models,
of the HuggingFace snapshot in `.tepochcalli/models/` (`paraphrase-multilingual-MiniLM-L12-v2`
by default, ~470MB; `BAAI/bge-m3`, ~2300MB). The current contract in
`specs/spec-installer-wizard.md` §Phases (row 6) and §Provider rollback semantics (D7.1)
establishes that a download/validation failure **does not abort**: it compensates `models/` and falls to exit
5 ("Configure later"), leaving the complete vault in `degraded` state. That rule is correct
for an invalid model (test-embed gate → `E_MODEL_INVALID`), but proves insufficient for
two situations the owner orders covered on 2026-11-20:

1. **No network at installation or embedder change:** the user expects the operation to be cancelled
   and their workspace to stay **exactly as it was**, not a half-finished vault nor a silent
   degraded. The network preflight must occur **before writing any file** (before
   even payload-extraction phase 3 and the H7 backup).
2. **Download in progress:** the H6/H9 progress bar offers no exit today; interrupting the
   process leaves partials in `.tepochcalli/models/` and requires manual cleanup.

Moreover, H7/H8 already define **mandatory backup + journal** before overwriting/removing managed
files (`.opencode/`, `.tepochcalli/`, `.gitignore`, `opencode.json`, `AGENTS.md`). That
mechanism is the natural basis of rollback: no other restoration system needs inventing.

Finally there is a real risk of documentary contradiction: US-H9 says that "if the API does not
respond, `sin dato` is shown without failing the installation" (refs from
`specs/spec-embeddings.md` §Requirement extraction via the public HuggingFace API and
§Amendment 2026-11-18 / ADR-015 §4.2). That sentence regulates **only the prior estimation of
requirements** (RAM/disk/GPU), not the real download of the model. Section §2.4 fixes the boundary.

## 2. Decision

The four requirements of the canonical statement are adopted, exactly as ordered:

* **R-offline-1 (preflight):** before writing any file, the wizard checks the
  minimum connectivity the operation needs. With no network, it cancels the operation with
  rollback and leaves the user's workspace exactly as it was; it shows a typed error with
  reason and corrective action. There is no degraded mode nor partial installation at
  installation time.
* **R-offline-2 (in-progress cancellation):** during the model download (H6/H9; and H7 if the
  operation downloads anything), the user can cancel at any time from the TUI and with
  Ctrl+C. Cancellation stops the download, removes the partial artifacts and compensates every
  change already applied (rollback), cancelling the complete installation. No half-finished model is left in
  `.tepochcalli/models/`.
* **R-offline-3 (integrity):** rollback restores the prior state of the managed files
  using the already existing H7/H8 backup + journal. Notes, PDFs, `.obsidian/` and the user's own
  configuration are never touched. After rollback it is verified that no remnants remain.
* **R-offline-4 (critical distinction — avoid contradiction):** the existing degraded mode
  (ADR-007 / `rag_status`: embedder unavailable at **runtime**) is NOT confused with this: at
  installation/embedder-change time, **no network = cancellation, not degradation**. Moreover, the current
  US-H9 text "If the API does not respond, `sin dato` is shown without failing the installation"
  applies **only to the prior estimation of requirements**, not to the real download: the ADR and the specs
  must explicitly clarify that boundary so it does not look like a contradiction.

### 2.1 Preflight before touching disk (R-offline-1)

The network check runs as **phase 0**, prior to phase 1 of `spec-installer-wizard.md`,
and checks only the connectivity the operation needs: reachability of the package registry
and of HuggingFace (or of the LiteLLM provider if the chosen exit is an external API). `--offline` (D7.3)
keeps its semantics: with a valid cache there is no network preflight; without it, it fails with
`E_OFFLINE_NO_CACHE` as today. No network and insufficient cache: cancellation with a typed error from the
20-29 band (network) of §Failure UX, with visible reason and corrective action (reconnect or use
`--offline` with cache). **`.tepochcalli/` is not created, no backup is made and no config is written.**

### 2.2 In-progress cancellation (R-offline-2)

The full-screen TUI (`ratatui` + `crossterm`, ADR-014/015) offers an active **Cancel** button
during the download and binds `Ctrl+C` to the same cooperative-cancellation handler: the stream is stopped,
the file being written is discarded and the compensations of the already executed phases are replayed in
reverse order (journal). The result is cancellation of the **complete installation**, with the same typed exit code as a cancellation at H2 (`E_CANCELLED`,
network/cancellation band), not a half-installed vault.

### 2.3 Integrity and post-verification (R-offline-3)

Rollback reuses the **H7/H8 backup + journal** without widening its scope: only the
managed files are restored (`.opencode/`, `.tepochcalli/`, `.gitignore`, `opencode.json`,
`AGENTS.md`) and the artifacts created in the run are deleted. Notes, PDFs,
`.obsidian/` and any user-owned configuration stay intact. Before reporting rollback success
it is verified that no remnants remain: no partial `.tepochcalli/models/<slug>@*`, no
`.install-intent`/`.install-state` marker, no new `tepochcalli-rag` entry in `opencode.json`. If the
verification fails, it is reported with the exact pending path instead of passing the rollback as good.

### 2.4 Boundary with the degraded mode and with `sin dato` (R-offline-4)

* The `rag_status()` `degraded` state (ADR-007, §Edge-case matrix of
  `spec-embeddings.md`) describes an **embedder unavailable at runtime** (exit 5,
  `--skip-model`, `provider = "none"` → `E_NO_EMBEDDER`). **It does not change**: it remains an
  honest engine response to a config with no embedder. Cancellation for absence of network
  **at installation time** is a different thing and does not produce it.
* The rule "HF API does not answer → `sin dato` without failing" is **only for the prior estimation** of
  disk/RAM/GPU shown in the menu (D8.1). It does not authorize continuing when the
  **real download** of the snapshot fails: there R-offline-1/R-offline-2 apply. A `sin dato` on the row is
  not a degraded installation nor a permission to install partially.
* Exit 5 chosen **explicitly** by the user and `--skip-model` remain in force: they are a
  deliberate decision, not a fallback before a network failure. What is refined is the
  automatic fallback on download failure described in §Phases row 6 and §Provider rollback
  semantics: **when the cause is absence of network at H6/H7/H9, it is replaced by cancellation with
  rollback**. The invalid-model fallback (`E_MODEL_INVALID`, test-embed gate) is kept.

## 3. Alternatives

* **Option A — preflight + cooperative cancellation + journal rollback (chosen).** It meets the
  four requirements and reuses the H7/H8 backup. Refines ADR-007/008/014/015 without re-editing them.
* **Option B — keep the fallback to exit 5 ("degraded") upon absence of network.** Rejected:
  it contradicts R-offline-1 and leaves a vault installed with no embedder when the user requested one;
  moreover in-progress cancellation would remain unsolved.
* **Option C — automatic retry until the network returns.** Rejected: it blocks the TUI with no
  visible exit, offers no cancellation to the user and lengthens an operation already known to be unviable.
* **Option D — do nothing (status quo).** Rejected: it leaves partials in `.tepochcalli/models/`
  and depends on manual cleanup, with a risk of overwriting user files.

## 4. Trade-offs

* ✅ **Pros:** the user's workspace stays byte-for-byte the same upon no-network or cancellation;
  typed error with corrective action instead of a silent degraded; the existing backup is reused
  (zero new persistence mechanism); the `sin dato` vs real-download boundary
  removes the documentary contradiction.
* ⚠️ **Cons / Risks:** a host with intermittent network no longer "gets saved" by installing degraded — the
  user must retry or explicitly choose exit 5; cooperative cancellation requires the
  test-embed/download gate (`python -m tepochcalli_flow embed-check`, spec-installer-wizard
  §Materialization of the model) to accept a cancellation signal and clean its destination directory; the
  "no remnants" verification adds a checking pass after compensation.
* ⚖️ **Neutral:** it changes neither channel (`uvx`, ADR-014), nor elective `device` (ADR-015), nor the
  index determinism (ADR-008), nor the `E_*` codes of MCP `tepochcalli-rag`.

## 5. Consequences

* ✅ **Positives:** H6/H7/H9 gain a verifiable integrity guarantee; H7/H8 keep their
  backup and share it with rollback without widening its scope; the *Accepted* ADRs remain
  intact and traceability points to US-H6/H7/H9 + D-009.
* ⚠️ **Negatives / Risks:** until implementation, real behavior remains that of the
  Accepted sections (fallback to exit 5) — the evidence of this ADR is `declarado`, not
  `medido`; the regression risk lies in confusing runtime degraded with installation
  cancellation, bounded by §2.4 and by the two spec amendments.
* ⚖️ **Paradigm shifts / Dependencies:** no paradigm change; documentary dependency on
  `specs/spec-installer-wizard.md` and `specs/spec-embeddings.md` (2026-11-20 amendments, sisters
  of this ADR) and on the D-009 record in `docs/BACKLOG.md` §4 (2026-11-20).

## 6. Implementation/Verification

**Evidence: `declarado`** (owner's order 2026-11-20); it becomes `medido` when the authorized
implementation runs the following tests (detail in each spec, §Amendment 2026-11-20):

* **No network → rollback:** fixture with no connectivity before phase 3; assertion of a byte-for-byte identical workspace,
  zero new `.tepochcalli/`, typed network error with reason and action.
* **Cancellation mid-download:** interrupt via the Cancel button and via `Ctrl+C`; assertion of
  stopped streaming, zero partials in `.tepochcalli/models/`, compensations applied in reverse
  order and installation marker absent.
* **User-file integrity:** snapshot of notes, PDFs, `.obsidian/` and own config
  before/after rollback; assertion of byte-identical files and of the "no remnants" verification run.
* **No degraded regression:** `rag_status()` with `provider = "none"` keeps reporting
  `degraded` + `fix_hint`; `search` → `E_NO_EMBEDDER`; `sin dato` remains estimation only.

The wizard spec fixes phases/compensation, failure UX and testing; the embeddings spec fixes
the local-model download flow. Neither rewrites its 2026-11-18 amendment.

## 7. References

* docs/BACKLOG.md §2 / US-H6, US-H7, US-H9 + §4 / D-009 (decision recorded on 2026-11-20)
* [ADR-007](adr-007-seleccion-embedder-instalacion.md) D7.1/D7.3/D7.4 · [ADR-008](adr-008-transparencia-hardware-cambio-modelo.md) D8.4 · [ADR-014](adr-014-distribucion-uvx-pypi.md) · [ADR-015](adr-015-dispositivo-inferencia-wizard.md) §4.2 — **refined, not replaced**
* [spec-installer-wizard](../../specs/spec-installer-wizard.md) §Amendment 2026-11-20 — offline resilience and cancellable rollback (H6/H7/H9)
* [spec-embeddings](../../specs/spec-embeddings.md) §Amendment 2026-11-20 — cancellable embedder download and no network (ADR-016, H9)
* Cited code (unchanged in this ADR): `crates/tepochcalli/src/` (phases, backup/journal, `ratatui`+`crossterm` TUI) and `obsidian-workspace/.tepochcalli/flow/` (`embed-check`, MCP `tepochcalli-rag`'s `rag_status`)

## Amendment 2026-12-02 (Accepted, C5.5) — historical "by default"

The "by default" with which §1 describes the `paraphrase-multilingual-MiniLM-L12-v2` snapshot records the 2026-11-20 contract and is kept as Accepted text. Since ADR-020 (Accepted 2026-12-01) and the owner's order of 2026-12-02, **there is no default downloaded model nor fallback**: only the ID the user chooses is downloaded; with no network and no cache of that ID, the preflight cancels before the first write. The `degraded` mode remains runtime-only (`provider none`, `E_NO_EMBEDDER`), never a partial installation.

## Amendment 2026-12-04 (Accepted)

**Status: Accepted 2026-12-04** — owner's order after testing the `0.1.0b8` wheel, recorded in
[CHANGELOG.md](../../CHANGELOG.md). **Prevails over §2.2, §2.3 and §5** as regards the rollback **mechanism**:
those passages describe journal + named backup and are kept as history of the *Accepted
2026-11-20* text. Substantive decision: [ADR-022](adr-022-instalacion-staging-atomico.md).

* **R-offline-3 (integrity) — new mechanism:** rollback no longer restores from a journal or a
  named backup; it **discards the staging** (`.tepochcalli-staging/` at the destination) and leaves the destination
  intact. No journal, no `.bak` and no `.tepochcalli-backup-<ts>/`. The "no remnants" verification
  is kept (no staging, no markers, no new `tepochcalli-rag` entry).
* **R-offline-1, R-offline-2 and R-offline-4 remain in force unchanged:** preflight before the
  first write, typed cancellation with exit 41 (SIGINT/Ctrl+C) and the boundary with the `degraded` mode.
* The **embedder swap** keeps its atomic `rename` of the `<slug>@<revision>/` directory; installation
  staging does not alter that contract.

## Replacement amendment (2026-12-07, Accepted)

**Status: Accepted 2026-12-07** — owner FTR granted on 2026-12-07 (record D-014 in
`docs/backlog/wizard-etapas-instalacion.md` §7, point P2). **R-offline-3** ("no remnants / byte-identical
workspace") gains a **written exception**, limited to Install: cancellation or error from
V-19 or at I4/I5 **keeps the complete `<slug>@<sha>/` snapshot** of the model downloaded in the run
(only partials are purged); the "documents" of the V-15 notice are the notes/PDFs/config, not the
models. The rollback **mechanism** remains that of
[ADR-022](adr-022-instalacion-staging-atomico.md) (owner since its 2026-12-04 amendment, with its own
2026-12-07 pointer); substantive decision: [ADR-023](adr-023-instalacion-por-etapas.md) §4.6. This Accepted
text is not re-edited.

## Amendment 2026-12-21 (beta.24 cycle) — partial supersession

Owner authorization 2026-12-21: partially outdated Accepted ADRs may be edited; original text above remains intact.

* **Superseded:** §2.2's TUI Cancel + journal, §2.3's backup + journal restore and §5's journal-based verification → [ADR-022](adr-022-instalacion-staging-atomico.md) (atomic staging, no journal) and the [ADR-023](adr-023-instalacion-por-etapas.md) §4.6 P2 exception (V-18 keeps the model's full snapshot; only partials are purged).
* **Remains in force:** R-offline-1/2/4 (preflight before the first write, typed cancellation, notes/PDFs/`.obsidian/` untouched) and the offline-integrity intent.

---
*Based on [MADR v4.0](https://adr.github.io/madr/), as in [adr-template.md](adr-template.md).*
