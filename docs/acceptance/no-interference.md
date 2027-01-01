# Criterion 1: non-interference with Obsidian (Phase 6 · T9)

> **Date:** 2026-11-13 · **Phase:** Phase 6 — E2E Acceptance · **Calpulli:** T9
> **Status:** delivered; **no commit** (the orchestrator integrates it).
> **Source of truth:** `docs/BACKLOG.md §1 / C1` — "The Obsidian vault works
> normally without interference" (formerly `tasks/plan.md` §Task T9) · `specs/spec-vault-structure.md`
> §Non-interference rules (rules 1-6) and §Testing (checklist **executed**, not rewritten) ·
> ADR-002/ADR-005 (no daemon, no port).
> **Evidence hierarchy (D8):** everything in §3-§6 is **`measured`** (vault installed by the
> wizard + real server over stdio); equivalence with Obsidian's workspace API is
> **`declared`** (§8).
> **Archived evidence:** [no-interference.json](no-interference.json) (commands, hashes,
> the two complete `ss -ltnp` lists, `index_refresh`/`search` payload and verdict).

## 1. Result in one line

**PASS on all four faces, with real engine work**: `.obsidian/` byte-identical
(`sha256 751186fc…`, 2 files), **0 new ports** (12 listeners before and after, the list
is published in §5), **0 hidden litter** outside the expected folders and the vault remains
valid; and the guard **knows how to fail** (§6): two runs with injected faults exit 1.

## 2. Method

| Step | What it does | What it proves |
| --- | --- | --- |
| Install | `tepochcalli install --non-interactive --skip-model --vault <tmp> --payload <payload>`, with the payload = the **complete** template of `obsidian-workspace/` (same runtime exclusions as `.github/workflows/release.yml`) | the vault is a product installed by the wizard, not a hand-made directory |
| Embedder | `tepochcalli config embedder --non-interactive --confirm` (the re-entry the wizard itself prints for route 5), with the model snapshot linked from the host's HF cache | the engine has an index and responds: `provider=local`, `dims 384`, `RSS pico 1240MB` |
| Obsidian | `.obsidian/app.json` + `.obsidian/workspace.json` are created (the wizard does not touch `.obsidian/`) | there is something Obsidian would have written and that the product cannot modify |
| Engine | `index_refresh()` + `search("marcador de la medición de no-interferencia")` over **stdio**, with the server spawned **exactly as the harness does**: `command`/`args`/`cwd`/`environment` read from `opencode.json` | the real write/read path runs between the two captures |
| Captures | tree hash of `.obsidian/` (paths + bytes, never `mtime`) and `ss -ltnp` before/after; hidden-entries tree; vault validity | (a)-(d) |

Exact command:

```bash
CARGO_TARGET_DIR=/tmp/opencode/cargo-target just rust-build   # once
just python-no-interference --evidence docs/acceptance/no-interference.json   # ~2 min
```

Flag note: the wizard installs with `--vault <path>` (`spec-installer-wizard` §flags); `--dir`
does not exist in this binary. `--skip-model` leaves a degraded exit-5 (ADR-007 D7.1-5), and the
documented re-entry is the one executed in the "Embedder" step.

## 3. Result by face

| Face | Measurement | Result |
| --- | --- | --- |
| (a) `.obsidian/` byte-identical | tree `sha256` before `751186fc6685e6f3…` = after `751186fc6685e6f3…`; files `app.json`, `workspace.json` | **PASS** |
| (b) 0 new ports | `ss -ltnp` before 12 listeners, after 12 listeners; endpoint difference = `[]` | **PASS** |
| (c) 0 hidden litter | root with only `.gitignore`, `.opencode/`, `.tepochcalli/`, `.obsidian/` (+ absent `.git/`, `.trash/`); payload `.gitkeep` in the trays; violations `[]` | **PASS** |
| (d) valid vault | parseable `opencode.json` with `mcp.servers.tepochcalli-rag`; `AGENTS.md` present; trays `00-resources`, `01-tasks`, `02-drafts`, `03-citations`, `04-review`, `05-outputs` present | **PASS** |
| — real engine work | `index_refresh` → `scanned=1, indexed=1, skipped=0, elapsed_ms=13281, roots=["00-resources"]`; `search` → 1 result, `source_path = 00-resources/nota-t9-no-interferencia.md` | **PASS** |

The engine did real work inside the measured window (one new file indexed and
retrieved by `search`): it is not a PASS for having invoked nothing.

### Interpretation of (c) — declared

`spec-vault-structure` §Testing asks for "0 `.`-prefixed files listed in Obsidian's workspace
API". In an installed vault there are **expected** hidden folders and they do not count as
interference: `.tepochcalli/` (runtime, D2), `.opencode/` (harness), `.obsidian/` (the user),
`.git/`, `.trash/` and the payload's `.gitignore`; and the `.gitkeep` files with which the payload versions
empty trays. What is pursued is that the product **does not scatter** hidden litter, so
**any other** dot-prefixed entry —at the root or at any depth outside those
subtrees— is a violation. The check walks the real tree (there is no Obsidian API in a
no-GUI test): it is the `declared` equivalence of §8.

## 4. The rules of `spec-vault-structure` §Non-interference rules, executed

| Rule | How this run covers it |
| --- | --- |
| 1. All runtime under a dot-prefix | (c): the only runtime folder is `.tepochcalli/`; 0 hidden entries outside the expected ones |
| 2. No plugins or JS in `.obsidian/` | (a): identical tree hash ⇒ zero writes |
| 3. No resident processes | the server is started over stdio **from the test** and dies when the session closes; no process remains (the script leaves no children) |
| 4. No listening ports | (b) with `ss -ltnp` before/after (§5) |
| 5. Atomic writes inside `.tepochcalli/` | the visible tree only changes where the test asked (`00-resources/nota-…md`); (c) sees no residue |
| 6. Sync compatibility | gitignored runtime artifacts: `.tepochcalli/{db,models,venv,bin,config}` stay inside the hidden folder, not in the visible tree |

The §Testing checklist is **executed** as-is (assert `.obsidian/` byte-identical, 0
new ports, 0 dot-prefixed files); the spec was not rewritten.

## 5. The two `ss -ltnp` lists (published)

Identical before and after (12 listeners, all from the host: opencode, plasmashell, megasync,
vesktop, kdeconnect, electron, sshd, cups). No vault or engine port.

```text
State  Recv-Q Send-Q Local Address:Port  Peer Address:PortProcess
LISTEN 0      4096       127.0.0.1:35001      0.0.0.0:*
LISTEN 0      512        127.0.0.1:49374      0.0.0.0:*    users:(("opencode",pid=5106,fd=10))
LISTEN 0      50         127.0.0.1:33053      0.0.0.0:*    users:(("plasmashell",pid=1185,fd=23))
LISTEN 0      4096       127.0.0.1:631        0.0.0.0:*
LISTEN 0      50         127.0.0.1:6341       0.0.0.0:*    users:(("megasync",pid=1499,fd=68))
LISTEN 0      511        127.0.0.1:6463       0.0.0.0:*    users:(("vesktop",pid=1510,fd=115))
LISTEN 0      128          0.0.0.0:22         0.0.0.0:*
LISTEN 0      4096               *:6566             *:*
LISTEN 0      4096           [::1]:631           [::]:*
LISTEN 0      128             [::]:22            [::]:*
LISTEN 0      50                 *:1716             *:*    users:(("kdeconnectd",pid=1505,fd=17))
LISTEN 0      511                *:34571            *:*    users:(("electron",pid=34811,fd=99))
```

`before` and `after` are the same list; the comparison is made on the **endpoint set**
(`Local Address:Port`), not on the text, so that a reordering does not give a false PASS or a
false FAIL. If a new endpoint appears, `ss` is re-read once after 1 s: a real port
persists, host noise does not (§6, RED 2).

## 6. Archived RED — the guard knows how to fail

Two runs with `--fault` (deliberate injection **between** the captures; never to accept):

**(1) `.obsidian/app.json` deliberately modified** ⇒ fails (a) and exits 1:

```text
just python-no-interference --fault obsidian --evidence /tmp/opencode/t9-red-obsidian.json
resultados: {"obsidian_identical": false, "no_new_ports": true, "no_hidden_litter": true,
             "vault_valid": true, "engine_did_work": true}
VERDICT: FAIL                                  # exit 1
```

**(2) listening `socket` deliberately opened** ⇒ fails (b) and exits 1:

```text
just python-no-interference --fault port --evidence /tmp/opencode/t9-red-port.json
(b) puertos nuevos: ['127.0.0.1:47923']
resultados: {"obsidian_identical": true, "no_new_ports": false, "no_hidden_litter": true,
             "vault_valid": true, "engine_did_work": true}
VERDICT: FAIL                                  # exit 1
```

Both runs install the vault and run the engine just like the green one: the only thing that changes is
the injected interruption. The rest of the faces stay PASS, so the failure is **of the provoked
case**, not an assembly error.

## 7. Collateral finding (not criterion 1): `00-Resources` / `00-resources` alias

Measured in the same installed vault: the wizard creates `00-Resources/` with its 2 placeholders
(D22) and the payload brings `00-resources/` (with `.gitkeep`), and `index_refresh` reports
`roots=["00-resources"]`. On a case-sensitive filesystem that leaves **two** folders and the
material the user writes in `00-Resources/` (the folder announced by the vault's `AGENTS.md`
and D9.1) **is not indexed**. It is the *Open Question* of `spec-vault-structure` §Open Questions,
not a T9 decision: it is published as an observation in the JSON (`observations`) and stays for the
orchestrator as candidate debt. Criterion 1 is unaffected (the measured note was deposited
in the effective root so that the engine really worked).

**Resolved 2026-11-13:** the canonical one became `00-resources/` in all three layers (flow, payload and
wizard) — see [spec-vault-structure](../../specs/spec-vault-structure.md) §Amendment 2026-11-13.
This section is kept as a record of the measurement (JSON and figures untouched).

## 8. Limits of this measurement (declared)

* **`n = 1`** run per face: it is a checklist, not a statistic. No latency as a criterion
  (that is T4/T5); `elapsed_ms=13281` only documents that the refresh did work.
* **There is no Obsidian in the loop.** Equality with "Obsidian's workspace API" is
  `declared`: it is approximated with the real tree and the bytes hash, and with `.obsidian/` seeded by
  hand. A run with real Obsidian is manual (§Phase 6, human QA) and is not simulated here.
* **Ports:** `ss` sees host sockets; the window is ~2 min, so a foreign process that
  opened a port just then would give a FAIL with its endpoint published (and the 1 s re-read
  discards the noise of a close). It is not filtered by owning process so as not to hide an
  engine listener.
* **Local payload** (same tree that `release.yml` packages, with no runtime) instead of the asset of
  a published release: the install is the same (`--payload` is the documented dev/tests seam);
  M6 remains in force, this run does **not** validate a GitHub asset.
* The vault is installed on `btrfs/NVMe` (`/tmp/opencode`), not on the repo's NTFS-3G mount: the
  venv's execution bit does not survive on fuseblk, and what is measured here is not the FS.

## 9. Command and artifacts

```bash
CARGO_TARGET_DIR=/tmp/opencode/cargo-target just rust-build
just python-no-interference --evidence docs/acceptance/no-interference.json
```

* Script: `tests/e2e/verify_no_interference.py` (recipes `rust-build` and `python-no-interference`).
* Evidence JSON: [no-interference.json](no-interference.json) — includes `install`,
  `embedder`, hashes before/after, the two raw `ss` lists, the payload of the two tools,
  `results` and `verdict`.
* It enters no module suite (`just test-mcp-tools`/`test-mcp-wire` / `test-engine` / `test-converter`) as a
  test: it is an acceptance script that **installs a vault** (~2 min) and must not run on every
  push.
