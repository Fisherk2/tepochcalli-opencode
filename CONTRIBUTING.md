# Contributing to Tepochcalli

> Contributor guide to the CI/CD flow of version `0.1.0-beta.24`.
> Documentation in English; technical terms/identifiers unchanged ([ADR-032](docs/adr/adr-032-documentation-in-english.md)).
> Repo rules: [AGENTS.md](AGENTS.md) · style: [docs/CODE_STYLE.md](docs/CODE_STYLE.md) ·
> security: [docs/SECURITY.md](docs/SECURITY.md) · plan: [docs/WORKFLOW.md](docs/WORKFLOW.md).

## 1. Environment setup

1. **Commands via `just` only** (Justfile-first): never invoke raw `uv`, `pytest`, `cargo`
   or `npx` — the `Justfile` exports `UV_PROJECT_ENVIRONMENT=venv` and pins
   `CARGO_TARGET_DIR`; a hand-run `uv` creates a parallel `.venv` with unpredictable drift.
   If a recipe is missing, add it to the `Justfile` in the same change that uses it.
2. Install the fast commit hook (ruff only, ~1.2 s):

   ```bash
   just hooks-install   # enables .githooks/pre-commit via core.hooksPath
   just hooks-uninstall # disables it
   ```

   On this fuseblk/NTFS-3G mount the executable bit cannot be set with `chmod` (it is a
   no-op): when versioning it, use `git add --chmod=+x .githooks/pre-commit`.
3. Sync the repo labels (idempotent, mutates the remote on demand, **does not** run in
   any gate): `just labels-sync` → creates `hotfix`, `release`, `ci`, `dependencies`
   via `scripts/create-labels.sh`.
4. **Rust:** on this machine `cargo` dies with `Permission denied (os error 13)` if
   `CARGO_TARGET_DIR` lands on the NTFS. `just rust-ci` already pins the default under
   `/tmp/opencode/` (the only approved external path, owner rule 2026-11-16); do not change it.

## 2. Branch flow

**Short** branches (`feature/…`, `fix/…`, `chore/…`, `hotfix/…`; convention of
[docs/CODE_STYLE.md](docs/CODE_STYLE.md) §Naming — the `feat/…` variant used by the
current branch is accepted). **All work goes through a PR to `develop`**, with the CI gate
green and **squash merge** (linear history — explicit owner requirement; a single
contributor ⇒ no merge conflicts).

```mermaid
graph TD
    W["short branch (feature/, fix/, chore/, hotfix/)"] -->|"PR → develop + green CI + squash"| D["develop"]
    D -->|"promotion PR develop → main + green CI + squash"| M["main"]
    M -.->|"post-deploy back-merge"| D
    M -->|"tag tepochcalli-vX.Y.Z (tag/version/CHANGELOG guard)"| P["publish.yml → PyPI wheel via uvx (wizard + payload)"]
    M -.->|"compatibility with old releases"| R["release.yml → prerelease GitHub Release (payload tar + sha256)"]
```

* A PR directly to `main` is **never** made: `main` only receives the promotion from `develop`.
* `ci.yml` triggers on `pull_request` (all branches) and on `push` only to `develop`/`main`.
  It is the repo's **only** gate: the two provisional workflows created during
  development were removed on 2026-11-24 (they never ran in GitHub Actions); their
  `network`/`smoke` jobs remain available only as local recipes (`just rust-test-nonet`,
  `just rust-smoke`).

## 3. Step-by-step flows

### 3.1 Normal branch (other branches: feature, fix, chore, docs, test)

1. Create the branch from `develop`: `git switch -c feature/<description> develop`.
2. Conventional Commits commit(s) (§4) + `just quality` green.
3. Open a PR to **`develop`** with [`.github/PULL_REQUEST_TEMPLATE.md`](.github/PULL_REQUEST_TEMPLATE.md).
4. Wait for the green CI gate (`ci.yml`, <10 min, §5).
5. **Squash merge** into `develop`; delete the branch.
6. Repeat until a release preparation is accumulated (§3.3) if applicable.

### 3.2 Hotfix (shortest path)

1. Create `hotfix/<description>` from `develop`.
2. Fix + `just quality` green.
3. PR → **`develop`**, green CI, **squash merge**.
4. Promotion PR `develop` → **`main`** (squash), green CI.
5. If the hotfix fixes something already published: publish per §6 (tag on `main`) or, for an
   immediate fix with no release, stop here — `main` is already updated.

### 3.3 Release

1. Preparation in `develop` via normal PRs (§3.1); every PR green.
2. **Owner requirement (#3): BEFORE releasing, run the FULL local suite
   `just ci`** (20:58–45m49s measured) — CI **never** runs it; the CI gate is a
   <10 min slice. If `just ci` fails, do not release.
3. PR → `develop`, green CI, squash merge.
4. Promotion PR `develop` → **`main`** (squash), green CI — zero friction.
5. Tag on `main`: `tepochcalli-v<version>`, which triggers the **existing `release.yml`**.
   Integrity guard: `tag == crates/tepochcalli/Cargo.toml version ==
   CHANGELOG.md section ## [<version>]` — all three must match, otherwise the job fails.
6. `release.yml` creates the `--prerelease` GitHub Release with the payload tar +
   sha256 sidecar **only as a compatibility artifact** with old releases;
   the default channel is the PyPI wheel published by `publish.yml` (wizard + payload).
   In both cases, `release` environment (self-approval allowed today).
7. Sync `develop` with `main` (§6 step 6) — mandatory after publishing.

## 4. Commit convention

Source: [docs/CODE_STYLE.md](docs/CODE_STYLE.md) §Commits + [AGENTS.md](AGENTS.md) checklist.

* Format: `type: summary` — **≤72 columns**, commit subjects may be in Spanish.
* Types: `docs` `feat` `fix` `refactor` `test` `chore`.
* One commit = one logical decision (atomic); no "megapatch".
* **Mandatory** trailer: `Co-Authored-By: …`.
* Optional: a body explaining the **why**, not the what.

## 5. Gates: local vs CI

| Gate | Where | Composition | Measured time |
| --- | --- | --- | --- |
| `just quality` | local (tactical) | `lint → fmt-check → typecheck → python-test-unit` | 806 Python tests (beta.15; 59 s of pytest, 130 s of recipe) |
| **CI gate** (hard <10 min) | `.github/workflows/ci.yml` on PR + push to develop/main | `gitleaks` job + `python` job (`just python-lint python-fmt-check python-typecheck python-test-unit test-acceptance md-lint`) + `rust` job (`just rust-ci`); **`timeout-minutes: 10` on every job** | components: unit 806 tests (beta.15), `test-acceptance` 10 tests 4 s, `rust-ci` 2m45s warm, `md-lint` 0 issues/63 files (docs/WORKFLOW.md) |
| `just ci` | **Local ONLY** (phase close / release preparation) | `python-sync → quality → test-mcp-tools → test-mcp-wire → test-engine → test-converter → test-acceptance → bench-smoke → rust-ci` | **20:58–45m49s** measured (AGENTS.md / CHANGELOG.md) — **FORBIDDEN in CI** by owner rule |
| `just coverage` | **Local ONLY**, once at phase close | instrumented full suite | 50m46s / 97 % (2026-11-16) — never per task or commit |

Honest notes on the CI gate (`ci.yml` header): the first run with no caches (models ~1.6 GB + torch) falls outside the measured envelope and the 10 min timeout cuts it — the budget is hard, not dressed up.

## 6. Deployment (deploy)

There is no runtime service to deploy: "deployment" = **merge to `main` + tag**, which triggers
the publication of the PyPI wheel (`publish.yml`, wizard + payload) and, since 2026-12-01, the tar +
sidecar of GitHub Releases (`release.yml`) only as a **compatibility** artifact with old
releases. By default the wizard takes the payload embedded in the `uvx` wheel, without downloading it from
Releases (§Amendment 2026-12-01 of `specs/spec-installer-historial.md`).

> **Two paths:** the **contractual** release protocol is the one below (tag `tepochcalli-v*` → `publish.yml`/`release.yml`).
> Betas `b11`–`b15` went out **to PyPI only** by owner order, with no tag or GitHub Release, via `just pypi-publish-beta`.
> Publishing alpha is a future proposal recorded as TD, **not implemented** (that recipe does not exist).

1. Complete §3.3 steps 1–4 (local `just ci` preparation included).
2. Squash merge of the `develop` → `main` promotion with green CI.
3. On `main`: create and push the tag

   ```bash
   git tag tepochcalli-v<version>
   git push origin tepochcalli-v<version>
   ```

4. `release.yml` (trigger `tepochcalli-v[0-9]*`) validates the guard → uploads
   `tepochcalli-workspace-<version>.tar.gz` + sha256 as `--prerelease` (`release` environment;
   that environment has a required reviewer —Fisherk2, with self-review
   allowed—, so the run waits in `waiting` until an explicit approval (UI
   "Review deployments" or API
   `POST /repos/{owner}/{repo}/actions/runs/{run_id}/pending_deployments`, with
   mandatory `state=approved` and `comment`); without approval the request expires after
   30 days). The
   Release notes are now the `## [<version>]` section of `CHANGELOG.md`, which
   `release.yml` extracts with `--notes-file`.
5. Verify the Release and the asset on GitHub.
6. **Sync `develop` with `main` — mandatory at the end of every deployment**
   (owner rule 2026-11-24): the promotion squash leaves `main` with a commit
   that `develop` does not have — same tree, divergent history (measured after the
   beta.1 squash: `develop` 35 commits vs `main` 1, identical trees, 2026-11-24). Without this
   back-merge the divergence accumulates with every release and hotfixes made on `main`
   never return to `develop`.

   Restriction: a direct push to `develop` is forbidden by the
   `protect-develop` ruleset ("Changes must be made through a pull request" + required checks
   `gitleaks`/`python`/`rust`, `bypass_actors: []` — no bypass, not even for
   admins; attempting it fails with `GH013`), so the sync enters via PR like
   everything else (§2).

   ```bash
   git fetch origin
   git switch develop
   git merge origin/main   # identical trees after the squash ⇒ clean auto-merge
   # if there were conflicts: resolve toward the content of `develop` (it is the
   # superset — `main` brings no new content) and verify that the resulting tree
   # does not change (`git diff HEAD` empty after `git add`) before committing
   git switch -c sync/post-deploy
   git push -u origin sync/post-deploy
   gh pr create --base develop --head sync/post-deploy
   gh pr checks <n> --watch --fail-fast   # gitleaks/python/rust green
   gh pr merge <n> --merge                 # merge method, NEVER squash
   git branch -d sync/post-deploy
   ```

   The merge (not squash) keeps both parents: with squash the resulting commit
   flattens the history and `main` would stop being contained in `develop`.
   Result: `main` is contained in `develop`, the tagged commit lives in the
   `develop` history and the next `develop` → `main` promotion comes out clean.

Clarifications: `uvx tepochcalli` has been part of the flow since `0.1.0-beta.1`; the wizard takes the payload embedded in the wheel.
The migration of `publish.yml` from the static token to Trusted Publishing/OIDC remains as debt (`CHANGELOG.md`).

## 7. Rollback

There is no runtime service to revert: rollback of the published artifact.

1. **Revert of the promotion PR** (if the problem is in the content of `main`):
   revert of the squash on `main`, and if needed revert it on `develop` too.
2. **Tag/Release:** if the tag was already published, delete or move the tag
   (`git push origin :refs/tags/tepochcalli-v<version>`) and delete/rectify the GitHub
   Release; users always download by fixed tag (`releases/latest` does not point to
   prereleases).
3. Re-run §6 with the corrected version (new section in `CHANGELOG.md`).

## 8. Secret security

Hard rule ([docs/SECURITY.md](docs/SECURITY.md), §Security Rules of [AGENTS.md](AGENTS.md)):

* **Never commit:** API keys, `.env*`, or the contents of
  `.tepochcalli/{config,db,models,venv,bin}`.
* External service keys only via the `{env:VAR}` env var in `opencode.json` or in
  local `tepochcalli.toml` (gitignored).
* The CI **`gitleaks`** job scans **the whole history** (`fetch-depth: 0`) on every PR:
  a committed secret breaks the gate, and cleaning the history is expensive — review the diff
  before committing (`git diff --staged`).

## 9. PRs and issues

* **PR:** use [`.github/PULL_REQUEST_TEMPLATE.md`](.github/PULL_REQUEST_TEMPLATE.md) —
  *Type of change*, *Branch target* (`develop` mandatory; `main` only via promotion) and
  *Checklist*: Conventional Commit ≤72 cols, local `just quality` green, **full `just ci`
  mandatory when preparing a release/hotfix**, no secrets, updated specs/docs if a
  contract changed, entry in `CHANGELOG.md` (+ ADR/amendment if it is a decision).
* **Issues:** two forms in `.github/ISSUE_TEMPLATE/` — `bug_report.yml` and
  `feature_request.yml`.
* Labels available via `just labels-sync`: `hotfix`, `release`, `ci`, `dependencies`.

## 10. Supporting `just` commands

| Recipe | What for |
| --- | --- |
| `just quality` | Local tactical gate (lint + fmt + types + unit) |
| `just ci` | Full local suite — phase close or release prep only |
| `just md-lint` | Markdownlint over `docs specs AGENTS.md SPEC.md README.md CHANGELOG.md` |
| `just coverage` | Python coverage (95 %), once at phase close |
| `just hooks-install` / `just hooks-uninstall` | Enables/disables the `.githooks/pre-commit` hook |
| `just labels-sync` | Syncs repo labels (`scripts/create-labels.sh`) |
| `just rust-ci` | Rust fmt + clippy + tests (pins `CARGO_TARGET_DIR` under `/tmp/opencode/`) |
| `just logs-prune` | Prunes the wizard state-dir `.log` files, keeping the 100 most recent by mtime (automatic on recipe test entry/exit and in `clean`) |
| `just test-file <pattern>` | A single test when the whole suite is too much |

> **Coverage note:** `just md-lint` (Justfile:681-682) runs over
> `docs specs AGENTS.md SPEC.md README.md CHANGELOG.md` — **`CONTRIBUTING.md` is NOT in its
> path**, so this file is not verified by that gate (the Justfile is outside the
> scope of this change; adding it remains a future improvement).
