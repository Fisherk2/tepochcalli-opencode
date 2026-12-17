# ADR-003: Distribute the installation wizard with cargo-dist + GitHub Releases

* **Status:** Accepted
* **Date:** 2026-10-21
* **Decision Makers:** Architect (/spec interview), Product Owner (user)
* **Consulted:** Installation-architecture reference of the sibling project Fisherk2/codice-opencode
* **Informed:** End users (researchers with no guaranteed toolchain), CI
* **Traceability:** docs/BACKLOG.md ("Installation wizard" section), specs/spec-installer-wizard.md, ADR-004

## 1. Context and Problem Statement

Tepochcalli's installer is a native Rust TUI that must run on Linux/macOS/Windows machines where the user **does not necessarily have Python, Node or bun**. We need a distribution channel that delivers a single, versioned, updatable binary installable with one command, replicating the "template/ → user's vault" payload philosophy already validated in codice-opencode (which today is distributed via bunx).

## 2. Decision Drivers

* A single installation command with no prior runtime on the host (`curl … | sh` or `cargo binstall`).
* Multi-platform binaries generated in CI upon a `v*` tag (x86_64/aarch64, Linux/macOS/Windows).
* Explicit semver versioning of the installer and of the vault payload.
* Zero dependency on registering in a package registry to publish (low operational cost).
* coherence with codice-opencode: the content of `obsidian-workspace/` acts as the installable payload.

## 3. Considered Options

* **cargo-dist + GitHub Releases** — release tool for Rust crates: given a `v*` tag, CI compiles multi-platform, assembles `.tar.gz`/`.zip` artifacts + `install.sh`/`install.ps1` and publishes a GitHub Release with checksums.
* **bunx / npx (npm registry)** — codice-opencode's current model; requires bun/Node on the host and publishing to a registry (npmjs).
* **crates.io + `cargo install`** — official Rust distribution, but it forces the user to have a Rust toolchain and to compile (minutes, no pre-link).
* **Manual CI artifact downloads** — no packaged semver or unified installer; easy to break.

## 4. Decision Outcome

**Chosen option: cargo-dist + GitHub Releases**, because it meets the main driver — installation with `curl -L <install.sh> | sh` or `cargo binstall tepochcalli` **with no prior toolchain or runtime** — using only the existing GitHub repository as the registry. Publishing to crates.io stays as an optional later step, non-blocking. bunx is explicitly discarded: introducing Node/bun on researcher hosts contradicts the "the user installs no native dependencies" goal (BACKLOG.md, cognitive debt 3-4).

### 4.1 Confirmation

* A `v*` tag triggers the CI matrix and produces releases with `install.sh` + binaries per platform + SHA-256.
* Acceptance test on a clean VM (no Python/Node/Rust): `curl | sh` installs the wizard and it completes the Phase 3 flow of docs/WORKFLOW.md.

## 5. Pros and Cons of the Options

### cargo-dist + GitHub Releases (chosen)

* ✅ **Pros:** Precompiled multi-OS/arch binaries; generated `install.sh`/`ps1` and `cargo binstall` support; automatic semver and release changelog; no mandatory external registry; checksums included.
* ⚠️ **Cons:** The release CI is more complex than `npm publish`; artifacts scattered across Releases (mitigated by install.sh); requires maintenance of the target matrix.
* ⚖️ **Neutral:** The project gains a Rust workspace (crates `tepochcalli` wizard + `template/` payload).

### bunx / npx

* ✅ **Pros:** Proven in codice-opencode; zero cross-compilation.
* ⚠️ **Cons:** Mandatory Node/bun runtime on the host; npmjs registry; mixes (TS) languages with a wizard requested in Rust.
* ⚖️ **Neutral:** —

### crates.io + cargo install

* ✅ **Pros:** Rust canonical; `cargo binstall` can resolve it afterwards.
* ⚠️ **Cons:** The user needs Rust and waits for compilation; it does not serve the "researcher" profile.
* ⚖️ **Neutral:** Optional for a later Phase (non-blocking).

### Raw CI artifacts

* ✅ **Pros:** Total control.
* ⚠️ **Cons:** No unified installer or payload versioning; manual-update UX.
* ⚖️ **Neutral:** —

## 6. Consequences

* ✅ **Positives:** Reproducible "one-liner" experience; the wizard and the payload version together (the wizard installs the release that contains it, codice-opencode mirror model).
* ⚠️ **Negatives / Risks:** Following the `v*` tag scheme is contractual: breaking it = no release. Payload/model downloads on first start require internet (documented as a restriction; `--offline`/`--skip-model` flags mitigate reinstallations).
* ⚖️ **Neutral:** Publication to crates.io stays as an optional future improvement.

## 7. Related Decisions

* ADR-004 — the wizard bootstraps `uv` in `.tepochcalli/bin/`; neither thing requires Python on the host.
* specs/spec-installer-wizard.md — phases, atomicity and rollback of the binary distributed here.

## 8. Compliance and Review

* **Success metrics:** ≥95% of from-scratch installations successful on the 3 supported platforms; CI release time <30 min.
* **Next review date:** 2027-04-21
* **Revisit triggers:** Corporate air-gapped installation requirement → evaluate an offline bundle; massive adoption justifying crates.io/homebrew.

---
