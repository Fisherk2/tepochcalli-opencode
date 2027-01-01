# ADR-013: Recommend `cargo binstall` as the wizard's installation channel

* **Status:** Accepted
* **Date:** 2026-11-13
* **Decision Makers:** Repo owner (direct decision, 2026-11-13); Architect (drafting)
* **Consulted:** Official documentation of `cargo-binstall` (README/SUPPORT) and of cargo-dist (config reference, installers)
* **Informed:** End users (researchers), release CI, docs/APPFLOW.md §journey (d)
* **Traceability:** [ADR-003](adr-003-distribucion-cargo-dist.md) (replaced in its **channel**, not in its foundations), [spec-installer-wizard](../../specs/spec-installer-wizard.md), [docs/PRD.md](../../docs/PRD.md) F6, [docs/APPFLOW.md](../../docs/APPFLOW.md) §5, `crates/tepochcalli/dist.toml`

> **Scope note:** this decision was taken by the repo owner. **It replaces ADR-003's channel,
> not its foundations**: cargo-dist remains the release backend (target matrix,
> artifacts, checksums, `install.sh`/`install.ps1`) and ADR-004 (uv/venv) does not change.
> ADR-003 is not re-edited (it is Accepted).

## 1. Context and Problem Statement

The channel ADR-003 left as the main one is a script (`curl -L …/install.sh | sh`) served
from GitHub Releases. The repo owner considers that path a real adoption obstacle:
the target user (a researcher with no DevOps profile) **must not have to decide what
to execute nor see a `.sh`** before having installed anything. At the same time, the owner explicitly accepts
the cost of an additional dependency on the host —a Rust toolchain— if
with it the installation path becomes auditable and repeatable.

What is the recommended installation channel for the `tepochcalli` wizard in v1?

## 2. Decision Drivers

* **User trust**: no "piping a script into a shell" as a first step.
* **Discoverability and verifiability**: a registry with the name `tepochcalli`, the crate's checksum
  and an audited index (crates.io) instead of a release URL remembered from memory.
* **No compilation in the common case**: `cargo binstall` downloads the precompiled binary of the
  release instead of compiling — the Rust cost is paid once (toolchain) and not per
  installation.
* **Accepted dependency cost**: the owner assumes the user has `cargo` (and
  `cargo-binstall`) as a prerequisite.
* **Compatibility with what is already built**: `dist.toml` (targets, checksums,
  `installers = ["shell", "powershell"]`) and the payload↔binary one-version rule are kept.

## 3. Considered Options

* **`cargo binstall tepochcalli` (crates.io + GitHub Releases)** — binstall reads the crate's manifest
  on crates.io, resolves the release asset and installs it without compiling (with
  `cargo install` as a last resort).
* **cargo-dist's `shell`/`powershell` (`curl | sh`, `irm | iex`)** — ADR-003's path;
  zero toolchain, but it executes a downloaded script.
* **npm (cargo-dist installer)** — npm package with precompiled binaries; requires Node/npm
  on the host and an npm publication token.
* **Homebrew (cargo-dist installer)** — formula in its own tap; requires macOS/Linux with
  Homebrew and a tap repository with a token.
* **msi (cargo-dist installer)** — signable Windows installer; requires Windows, a signature and the
  WiX template.
* **uv/PyPI (`uv tool install tepochcalli`)** — reuse the manager the wizard already uses;
  discarded: the wizard is Rust, there is no Python package to publish, and it adds another toolchain.

## 4. Decision Outcome

**Chosen option: `cargo binstall tepochcalli` as the recommended channel**, with `shell` and
`powershell` kept as a **fallback with no toolchain**. The owner's reasoning: if the
only extra requirement is installing `cargo`, the exchange (toolchain for trust and
verifiability) is acceptable; binstall executes no arbitrary installer code and
verifies checksums — an advantage the tool's own README contrasts with a
`curl … | sh`.

Correction of a frequent premise: **`bunx` does accept flags and `cargo binstall` does not**. Binstall
does not forward arguments to the binary (it installs and ends); the wizard runs as a separate command.

### 4.1 Confirmation

* `cargo publish --dry-run` of the crate passes with `description`/`license`/`repository`/`readme`
  present (added by another calpulli in `crates/tepochcalli/Cargo.toml`).
* After a real release, `cargo binstall tepochcalli` installs the binary on a machine with no
  build toolchain and `tepochcalli install --vault <path>` completes the 8 phases.
* **Evidence state: `declarado`.** `cargo binstall` **has never been run against a
  release of this repo** and `release.yml` has never run (**M6** remains open in
  [docs/TECH_DEBT.md](../../docs/TECH_DEBT.md)). None of the above is a measurement.

## 5. Pros and Cons of the Options

### `cargo binstall tepochcalli` (chosen)

* ✅ **Pros:** no scripts on the main path; checksum of the crate and of the asset; reserved,
  discoverable name on crates.io; no compiling in the common case; the same binary that
  `install.sh`/`install.ps1` deliver.
* ⚠️ **Cons:** requires `cargo` on the host; two steps (install + `tepochcalli install`); with no
  asset for the target (musl, ARMv7) it falls back to `cargo install` and compiles, which requires a linker;
  the tag namespace forces `pkg-url` metadata; crates.io does not allow deleting versions.
* ⚖️ **Neutral:** the release order becomes contractual (tag → assets → publish).

### `shell`/`powershell` (kept fallback)

* ✅ **Pros:** zero toolchain; a single step; it is the path `dist.toml` already declares; it serves on
  corporate hosts with no Rust.
* ⚠️ **Cons:** it executes a remote script; the user must inspect it; it is exactly what
  the owner wants to stop recommending.
* ⚖️ **Neutral:** it stays in the release and in `dist.toml`; it is not retired.

### npm

* ✅ **Pros:** `npx tepochcalli` familiar to the JS profile; cargo-dist already supports it
  (`npm-scope`).
* ⚠️ **Cons:** it adds Node/npm to the researcher's host (what ADR-003 already rejected) plus an
  npm token; outside v1.

### Homebrew

* ✅ **Pros:** excellent macOS UX; cargo-dist supports it (`tap`, `formula`).
* ⚠️ **Cons:** requires its own tap and its token; it does not cover Linux without Homebrew; outside v1.

### msi

* ✅ **Pros:** native Windows installer, installable via GPO.
* ⚠️ **Cons:** requires a signature and the WiX template, and Windows is today `declarado` with verification
  pending (M6); outside v1.

### uv/PyPI

* ✅ **Pros:** the host that already completes the wizard has `uv` in `.tepochcalli/bin/`.
* ⚠️ **Cons:** no Python package to publish exists (the wizard is Rust); it produces one more channel
  to maintain for zero gain. Discarded.

## 6. Consequences

What changes, undressed:

* **(a) They are two steps, not one.** `cargo binstall tepochcalli` **installs** and ends;
  `tepochcalli install --vault <path>` **configures** the vault. Binstall does not forward flags to the
  binary, so `--vault`, `--offline` and `--skip-model` go in the second command. Whoever
  comes from `bunx` (which does accept flags) errs if they assume a one-liner with arguments.
* **(b) New host requirement:** `cargo` + `cargo-binstall`. Binstall installs with no
  `curl` via `cargo install cargo-binstall --locked` (documented in its README). If binstall
  falls to the `cargo install` fallback, a linker/C compiler on the host is also needed.
* **(c) Coverage by targets:** the 5 of `crates/tepochcalli/dist.toml`
  (`x86_64`/`aarch64` Linux GNU, `x86_64`/`aarch64` macOS, `x86_64` Windows MSVC). A target
  outside that list (musl, ARMv7 Linux, Windows ARM64) **has no asset** and binstall compiles.
* **(d) Tag namespace:** releases are tagged `tepochcalli-v<version>`; binstall
  looks by default for `{ version }` or `v{ version }`, so the crate needs
  `[package.metadata.binstall]` with explicit `pkg-url`. With no such block, binstall finds no
  asset at all and always compiles (silent degradation, not an error).
* **(e) Mandatory release order:** tag → release with assets → `cargo publish`. If it is published
  first, binstall resolves the crate and finds no asset of that version: it compiles
  (or fails) exactly in the window when the user notices it most.
* **(f) `tepochcalli uninstall --vault <path>` does not delete the binary.** It only removes
  `.tepochcalli/` from the vault; the executable stays in `~/.cargo/bin/` and is retired with
  `cargo uninstall tepochcalli`. It must be said in the command output and in the docs.
* **(g) crates.io is permanent:** a published version is neither deleted nor overwritten; it can only
  be `cargo yank`ed. A packaging error is fixed with a new version.
* **(h) Second path with no binstall:** with the crate published,
  `cargo install --locked tepochcalli` works on any host with a toolchain, even if
  `cargo-binstall` does not exist.

## 7. Related Decisions

* [ADR-003](adr-003-distribucion-cargo-dist.md) — kept: cargo-dist keeps generating the
  artifacts and the `shell`/`powershell` installers. This ADR changes **which channel is recommended**.
* [ADR-004](adr-004-uv-venv-aislado.md) — the wizard keeps bootstrapping `uv`; installing the wizard
  with cargo changes nothing about the vault runtime.
* [spec-installer-wizard](../../specs/spec-installer-wizard.md) §Amendment 2026-11-13 — phases, flags and
  order of the two steps.

## 8. Compliance and Review

* **Success metrics:** `cargo binstall tepochcalli` installs and the wizard completes the 8 phases on
  the platforms with an asset, measured on a real release (today `declarado`).
* **Next review date:** 2027-05-13
* **Revisit triggers:** the crate stays unpublished or is unpublished (yank) → review the recommended
  channel; appearance of users with no toolchain abandoning the installation → reevaluate
  `shell` as the main one; activation of npm/homebrew/msi (only requires a token, no new ADR).

## References

* cargo-dist — config reference: <https://axodotdev.github.io/cargo-dist/book/reference/config.html>
* cargo-dist — installers (shell/powershell/npm/homebrew/msi):
  <https://axodotdev.github.io/cargo-dist/book/installers/index.html> ·
  <https://axodotdev.github.io/cargo-dist/book/installers/npm.html> ·
  <https://axodotdev.github.io/cargo-dist/book/installers/homebrew.html>
* cargo-binstall — README: <https://github.com/cargo-bins/cargo-binstall>
* cargo-binstall — SUPPORT (`pkg-url`/`bin-dir` metadata): <https://github.com/cargo-bins/cargo-binstall/blob/main/SUPPORT.md>
* Cargo Book — Publishing on crates.io: <https://doc.rust-lang.org/cargo/reference/publishing.html>
* M6 (release never executed): [docs/TECH_DEBT.md](../../docs/TECH_DEBT.md)

---
*Based on [MADR v4.0](https://adr.github.io/madr/), as in [adr-template.md](adr-template.md).*
