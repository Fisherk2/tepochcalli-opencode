# ADR-014: Publish the wizard binary as a PyPI wheel and make `uvx` the only recommended channel

* **Status:** Accepted 2026-11-19
* **Date:** 2026-11-18
* **Decision Makers:** Fisherk2 (repo owner; FTR approval 2026-11-19, docs/BACKLOG.md §2 «Wizard de instalación: flujo destino (2026-11-18)»); Architect (drafting)
* **Consulted:** [ADR-013](deprecated/adr-013-distribucion-cargo-binstall.md) (current channel), [ADR-003](deprecated/adr-003-distribucion-cargo-dist.md) (backend), [ADR-004](adr-004-uv-venv-aislado.md), [ADR-011](adr-011-politica-dependencias-dos-librerias.md); maturin documentation (`bindings = "bin"`) and `uv tool run` (`uvx`) documentation
* **Informed:** End users (researchers), release CI, docs/ARCHITECTURE.md §Key decisions (4)
* **Traceability:** docs/BACKLOG.md §2 «Wizard de instalación: flujo destino (2026-11-18)» (target flow; "not implemented nor approved here"), docs/BACKLOG.md §4 / D-005 ("this flow requires an ADR-014 that supersedes ADR-013's channel (which rejected uv/PyPI) and ADR-003's backend"), [spec-installer-wizard](../../specs/spec-installer-wizard.md):181 (one-version rule), [docs/ARCHITECTURE.md](../../docs/ARCHITECTURE.md):294

> **Scope note:** this ADR **was born Proposed** on 2026-11-18 and becomes **Accepted** with the owner's FTR
> of **2026-11-19** (docs/BACKLOG.md §2 «Wizard de instalación: flujo destino
> (2026-11-18)»), after going through what AGENTS.md §Delegation Patterns `:204-205` requires — "Decisions
> D1-D6: NOT re-litigated in code — they require a new user-approved ADR", applicable to
> D1-D8. The cited ADRs are *Accepted* and **are not re-edited nor deleted**: this document
> records the replacement of the channel and the intention to retire the backend; the materialization
> (touching `dist.toml`, `release.yml`, `crates/`) is a **future task** (TD-51), outside the scope of
> this ADR. **Accepting this ADR publishes nothing**: PyPI publication is a future act that
> Phase 6.5 does not execute.

## 1. Context and Problem Statement

The target flow of the wizard ordered by the owner (docs/BACKLOG.md §2 «Wizard de instalación: flujo destino (2026-11-18)», 2026-11-18) requires a
**single command** that opens the Rust wizard with no binary installed in PATH and no runtime
downloads: `uvx tepochcalli`. The current channel (ADR-013, *Accepted*) is **two steps** —
`cargo binstall tepochcalli` installs and ends; `tepochcalli install --vault <path>` configures
(ADR-013 §6(a), `:125-128`)— and requires a Rust toolchain on the researcher's host. Moreover,
ADR-013 evaluated and explicitly **discarded** uv/PyPI, a premise the owner reverses today.

What is the single recommended installation channel for the `tepochcalli` wizard?

## 2. Decision Drivers

* **Real one-liner:** a single command opens the wizard; no "installing the installer" as a
  previous step (the fiasco of the two steps of ADR-013 §6(a)).
* **No binary in PATH and no runtime downloads** (docs/BACKLOG.md §4 / D-005): the wheel stays in the
  `uv` cache until its cleanup.
* **Reuse the toolchain the product already brings:** the wizard bootstraps `uv` in
  `.tepochcalli/bin/` (ADR-004 §4, `:32`); `uvx` is the same `uv` — zero new manager for the
  user.
* **Zero broken user inheritance:** today there is nothing to migrate (see §6).
* **Deterministic refresh:** the TUI must be able to show an exact refresh command
  (`uvx --refresh tepochcalli`, docs/BACKLOG.md §4 / D-005 and docs/BACKLOG.md §2 / US-H5).

## 3. Considered Options

* **Option A:** `uvx tepochcalli` — PyPI wheel packaging the Rust binary via maturin
  `bindings = "bin"` (embedded script, no Python module). Chosen.
* **Option B:** `cargo binstall tepochcalli` — the current ADR-013 channel; two steps, requires
  `cargo` + `cargo-binstall` on the host (ADR-013 §6(b), `:129-131`).
* **Option C:** cargo-dist `shell`/`powershell` (`curl | sh` / `irm | iex`) — one step but a
  remote-script pipe, exactly what the owner wants to banish (ADR-013 §1, `:17-22`).
* **Option D:** `bunx` (codice-opencode model) — requires bun on the host; ADR-003 §4 `:31` already
  discarded introducing Node/bun on researcher hosts.

## 4. Decision Outcome

**Chosen option: Option A — `uvx tepochcalli` as the ONLY recommended channel.** The crate is
published to PyPI as a wheel generated with **maturin `bindings = "bin"`**: it packages the
Rust binary as an executable script without writing Python code. The user runs `uvx tepochcalli`
and the wizard opens directly (docs/BACKLOG.md §4 / D-005). Refresh: `uvx --refresh tepochcalli`
(alternative `uvx tepochcalli@latest`); that is the command the TUI shows when the
installed version exceeds the wizard's (docs/BACKLOG.md §2 / US-H5).

### 4.1 Relationship with existing ADRs (without editing them)

* **Replaces ADR-013's CHANNEL — reverses its uv/PyPI discard.** ADR-013 §3 `:52-53`
  rejected the option: "uv/PyPI (`uv tool install tepochcalli`) — reuse the manager the
  wizard already uses; **discarded: the wizard is Rust, there is no Python package to publish**, and
  it adds another toolchain", and §5 `:115-119` finished: "there is no Python package to publish (the
  wizard is Rust); it produces one more channel to maintain for zero gain. **Discarded.**".
  This decision **REVERSES that discard** explicitly: the premise "there is no Python
  package to publish" stops being true because maturin `bindings = "bin"` fabricates the wheel
  with no Python code, and the "other manager" is not new — it is the `uv` that ADR-004 already installs.
  With the reversal recorded, no traceability drift remains: ADR-013 is displaced in its
  channel upon approval of this ADR; it is not re-edited (it is *Accepted*).
* **Declares the RETIREMENT of ADR-003's backend (cargo-dist).** By EXPLICIT decision of the owner
  (2026-11-18, docs/BACKLOG.md §4 / D-005 "cargo binstall / cargo-dist is retired as the recommended channel"), ADR-014 decrees retiring `crates/tepochcalli/dist.toml` and
  `.github/workflows/release.yml` (both exist today). **The MATERIALIZATION of the retirement (deleting
  those files, rewriting CI) is a FUTURE TASK** outside the scope of `/evolve`; this ADR
  only documents the intention. ADR-003 is **not re-edited** (it is *Accepted*); its driver "Zero
  dependency on registering in a package registry to publish" (`:19`) becomes reversed
  — see §6.
* **ADR-004 (uv + project venv) stays INTACT.** `uvx` is the same `uv` binary the
  wizard bootstraps; the vault runtime (venv, pinned deps) does not change. Precedent of this
  wording: ADR-013 §7 `:155` — "ADR-004 — the wizard keeps bootstrapping `uv`; installing the wizard
  with cargo changes nothing about the vault runtime"—, equally applicable with `uvx`.
* **ADR-011 (two-Python-library ledger) stays INTACT.** `maturin` and the PyPI account
  are **build/distribution toolchain** of the Rust crate, not runtime Python-ledger dependencies
  (`cocoindex` + `markitdown`); the vault's pinned `pyproject.toml` gains not even one
  dependency from this ADR.

### 4.2 Canonical version (one-version rule)

The canonical version is fixed by `.tepochcalli/pyproject.toml` (`:3` — today `0.1.0`);
`crates/tepochcalli/Cargo.toml` (`:3`) **aligns behind** it — done on 2026-11-19
(`0.1.0-beta.1` → `0.1.0`, TD-45 closed).
This resolves the contradiction: [spec-installer-wizard](../../specs/spec-installer-wizard.md):181
requires the one-version rule ("wizard and vault version together"), and the two versions measured
on 2026-11-18 diverged (docs/BACKLOG.md §4 / D-007 ascertained it: "they must align before
implementing"). With `uvx`
the wizard's version is managed by the **package published on PyPI** and the installed one is detected
by reading `.tepochcalli/pyproject.toml` (docs/BACKLOG.md §4 / D-007); wizard and payload travel in the same
wheel, which is the mechanical satisfaction of the rule.

### 4.3 Release dependencies — approved, publication not executed

`maturin` + account/publication on **PyPI** constitute a **NEW release toolchain**, and
`ratatui` + `crossterm` the **TUI library** of the full-screen menu (ADR-015 §6). The three are
**APPROVED as dependencies by the owner on 2026-11-19** (target-flow FTR), which is what
adding distribution capability outside the transitive requires (R1 in AGENTS.md §Research &
Reuse; "Ask first" in [SPEC.md](../../SPEC.md):97). **Publication remains NOT executed**: Phase
6.5 prepares and verifies the channel with a **local wheel** (`maturin build` + `uvx --from`), without
uploading anything to PyPI. Accepting this ADR decides the channel; publishing is a future act.

### 4.4 Confirmation

* With `uvx tepochcalli` on a host **without** `cargo` or a PATH binary the wizard opens in a
  single step; `uvx --refresh tepochcalli` fetches the latest release.
* The wheel for the targets of the current matrix (x86_64/aarch64 Linux, x86_64/aarch64 macOS,
  x86_64 Windows) resolves and installs without compiling on the host.
* **Evidence state: `declarado`.** Approved 2026-11-19; implementation runs in
  Phase 6.5 (channel prepared and verified with a local wheel, unpublished) and M6 remains open (0
  releases), so nothing is measured against a real release (§4.5).

### 4.5 Zero broken inheritance

**It breaks no users: none exist.** `cargo binstall tepochcalli` **never ran in production**:
0 published tags and `release.yml` never ran — **M6 remains open**
([docs/TECH_DEBT.md](../../docs/TECH_DEBT.md)), declared evidence in ADR-013 §4.1 `:73-75`
("`cargo binstall` has never been run against a release of this repo and `release.yml` has never
run"). Migrating the channel today costs zero orphan installations.

## 5. Pros and Cons of the Options

### Option A — `uvx` + PyPI wheel (chosen)

* ✅ **Pros:** a single command, with no Rust or Node toolchain on the host; reuses the `uv` that
  ADR-004 already bootstraps; registry with the name `tepochcalli` and wheel checksums; the wheel persists
  in cache (no runtime downloads); refresh is a copyable command from the TUI.
* ⚠️ **Cons:** requires an account and publication on PyPI (reversal of ADR-003's driver `:19`); a
  published wheel is **immutable** — it is neither deleted nor overwritten, only a new version (same
  cost ADR-013 §6(g) `:145-146` attributed to crates.io); a new release pipeline to
  maintain (maturin, wheel target matrix); requires `uv` on the host for the first
  start (mitigable with uv's documented installers, or accepted: it is the vault's own
  manager).
* ⚖️ **Neutral:** the `--vault` flag travels again in the one-liner (`uvx tepochcalli install
  --vault <path>` forwards args, unlike binstall — it corrects ADR-013's two-step of
  §6(a)).

### Option B — `cargo binstall` (current channel, ADR-013)

* ✅ **Pros:** crates.io verifiability + checksums; already specified and *Accepted*.
* ⚠️ **Cons:** two mandatory steps; Rust toolchain on the researcher's host; with no assets
  for targets outside the list it falls back to `cargo install` and compiles (ADR-013 §5 `:84-86`).
  Discarded by this ADR by owner's order (docs/BACKLOG.md §4 / D-005).

### Option C — `shell`/`powershell` (`curl | sh`)

* ✅ **Pros:** zero toolchain; already generated by cargo-dist.
* ⚠️ **Cons:** a remote-script pipe as first step — the adoption obstacle the owner
  declared since ADR-013 §1. Discarded as recommended.

### Option D — `bunx` (Codice model)

* ✅ **Pros:** proven one-liner in codice-opencode; accepts flags.
* ⚠️ **Cons:** introduces bun on researcher hosts — discarded in ADR-003 §4 `:31` and not
  reopened here.

## 6. Consequences

* ✅ **Positives:** the target flow of docs/BACKLOG.md §4 / D-005 ends up with a documented channel and with the
  prior ADR-013 discard explicitly reversed (closed traceability); the one-version
  rule acquires a single version owner (PyPI + canonical `pyproject.toml`); zero users
  to migrate (§4.5).
* ⚠️ **Negatives / Risks:** **PyPI becomes a required registry** of the project — it reverses
  ADR-003's "zero package registry" driver `:19`; operational publication risk:
  wheel immutability (a packaging mistake is only fixed with a new version,
  never overwritten) and exposure of the package name; new maintenance cost of the
  uvx pipeline (maturin + wheel matrix + tag→wheel→announcement order).
* ⚖️ **Paradigm shifts:** Rust binary distribution moves from the Rust ecosystem
  (crates.io/cargo-dist) to the Python ecosystem (PyPI/uv) without the wizard ceasing to be Rust;
  `docs/ARCHITECTURE.md` §Key decisions 4 (`:294`) and `spec-installer-wizard.md` §Versioning and
  release describe the old channel — dated update on 2026-11-19 (Accepted sister amendment +
  §Key decisions 6), and not before.

## 7. Related Decisions

* [ADR-013](deprecated/adr-013-distribucion-cargo-binstall.md) — **replaced in its channel** (cargo
  binstall stops being recommended); it is not re-edited (Accepted). This ADR reverses its §3 `:52-53`
  and §5 `:115-119`.
* [ADR-003](deprecated/adr-003-distribucion-cargo-dist.md) — cargo-dist backend **decreed retired**
  by the owner (2026-11-18): `crates/tepochcalli/dist.toml` +
  `.github/workflows/release.yml`; materialization = future task; it is not re-edited (Accepted).
* [ADR-004](adr-004-uv-venv-aislado.md) — **INTACT**: `uvx` is `uv`; precedent of the
  declaration in ADR-013 §7 `:155`.
* [ADR-011](adr-011-politica-dependencias-dos-librerias.md) — **INTACT**: maturin/PyPI are not
  deps of the runtime Python ledger.
* [spec-installer-wizard](../../specs/spec-installer-wizard.md) §Versioning and release (`:179-186`) —
  requires amendment upon approval (one-liner flags, release order, refresh).

## 8. Compliance and Review

* **Success metrics:** approved 2026-11-19, Phase 6.5 implements the channel and verifies it with
  a **local wheel** (`maturin build` + `uvx --from`, unpublished); the full metric —`uvx
  tepochcalli` opens the wizard on a clean VM with no `cargo` or prior binary, completes the 8 phases and
  `uvx --refresh tepochcalli` updates— remains `declarado` until a real release exists (M6
  open, ADR-013 §4.1 `:73-75`).
* **Next review date:** 2027-05-18
* **Revisit triggers:** PyPI unavailable or the package name disputed → reevaluate a mirror
  channel (TestPyPI first); insufficient wheel targets forcing host compilation →
  reopen `shell` as fallback; users demanding zero `uv` on the host → reevaluate.

## References

* docs/BACKLOG.md §2 «Wizard de instalación: flujo destino (2026-11-18)» (owner's requirement; "not implemented nor approved here")
* maturin — `bindings = "bin"` (mixed Rust-binary packaging): <https://www.maturin.rs/project_layout.html>
* uv — `uv tool run` (`uvx`) and `--refresh`: <https://docs.astral.sh/uv/concepts/tools/>
* [ADR-013](deprecated/adr-013-distribucion-cargo-binstall.md) · [ADR-003](deprecated/adr-003-distribucion-cargo-dist.md) · [ADR-004](adr-004-uv-venv-aislado.md) · [ADR-011](adr-011-politica-dependencias-dos-librerias.md)
* [docs/ARCHITECTURE.md](../../docs/ARCHITECTURE.md) §Key decisions (4), `:294`
* M6 (release never executed): [docs/TECH_DEBT.md](../../docs/TECH_DEBT.md)

## Amendment 2026-12-03 (Accepted) — materialization of ADR-003's code retirement

Owner's order (2026-12-03, recorded in [CHANGELOG.md](../../CHANGELOG.md)): the **automatic** resolution
of the payload from GitHub Releases stops existing in **code**, not only as a channel. The
Accepted text of this ADR and that of ADR-003 are not re-edited; this amendment records the materialization
that ADR-003 left pending (TD-51 closed `dist.toml`, not its consumers).

**Retired** — 19 symbols of `adapters/payload.rs`: `fetch_release_payload`,
`fetch_release_payload_cancellable`, `release_payload_from_sidecar`, `sidecar_url_for`,
`ReleasePayload::{for_version, for_current_version, url}`, the construction family of
URL/tag/asset name (`payload_asset_url*`, `payload_checksum_url`, `payload_checksum_name`,
`payload_release_tag`, `release_base_url*`, `payload_asset_name`) and their constants
(`PAYLOAD_RELEASE_REPO`, `PAYLOAD_ASSET_STEM`, `ENV_RELEASE_BASE_URL`). In `adapters/fetch.rs`:
`make_executable`, `run_version` and `FetchError::{VersionCheck, BadVersionOutput}`, which only
served that path.

**Kept** (production callers): `ReleasePayload::new(url, sha)` + `with_cancel`, the
`--payload-url`/`--payload-sha256` path, the payload embedded in the wheel (default) and the
loopback/mirror classification (`is_loopback_base`, `mirror_http_non_loopback`).

**Declared consequences**:

1. The wizard stops honoring `TEPOCHCALLI_RELEASE_BASE_URL`; the variable remains in force in
   `crates/tepochcalli/installers/install.sh` and `install.ps1`, which document it for mirrors and
   are its only test seam (`docs/CODE_STYLE.md` §Tests).
2. `release.yml` keeps publishing the tar + sha256 as a **compatibility** artifact with
   old releases (CONTRIBUTING §6); that artifact has no consumer in the wizard and is not
   deleted.
3. Reintroducing resolution via Releases would require reimplementing it from scratch: the context lives
   in this ADR and in ADR-003, not in dead code.

## Amendment 2026-12-21 (beta.24 cycle) — partial supersession

Owner authorization 2026-12-21: partially outdated Accepted ADRs may be edited; original text above remains intact.

* **Superseded:** the §4.3 `ratatui`/`crossterm` approval (the full-screen TUI is retired, absent from `crates/tepochcalli/Cargo.toml`) and the "publication NOT executed" caveat → [ADR-019](adr-019-asistente-cli-consola.md) (console CLI: `dialoguer` + `indicatif`) and publication exercised since beta.1; §8's "8 phases" → per-operation stages I/U/C/D/R ([ADR-023](adr-023-instalacion-por-etapas.md)).
* **Remains in force:** the `uvx` + PyPI channel, maturin `bindings = "bin"`, and the wheel embedding wizard + payload.

---
*Based on [MADR v4.0](https://adr.github.io/madr/), as in [adr-template.md](adr-template.md).*
