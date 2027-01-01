# Reusable scale corpus with manifest (Phase 6 · T1)

> **Date:** 2026-11-12 · **Phase:** Phase 6 — E2E Acceptance · **Calpulli:** T1
> **Status:** delivered; **no commit** (the orchestrator integrates it).
> **Source of truth:** `docs/BACKLOG.md §1 / C6` (current criterion; formerly `tasks/plan.md` §5 T1 and `tasks/todo.md` T1) · `docs/acceptance/protocol.md` §1 (host).
> **Evidence hierarchy (D8):** all the figures in this document are **`measured`** on the reference
> host (btrfs/NVMe, `/tmp/opencode`) with the pinned venv interpreter; each carries its command.

## 1. What was materialized

| Fact | Value |
| --- | --- |
| Markdown notes | **10 000** in **10 subdirs** `00-resources/notas-00…09` (1 000 each) |
| PDFs | **1 000** of 1 page, valid PDF-1.4 (computed xref, extractable text), in `00-resources/pdfs/` |
| Seed | **20261103** (the same as the `bench_delta_scale.py` bench; now it is the generator's `DEFAULT_SEED`) |
| `generator_version` | **"1"** |
| Manifest | `corpus-manifest.json` at the corpus **root** (outside `00-resources/`, not indexable) |
| Materialized root | `/tmp/opencode/phase6-corpus` (btrfs: `df -T /tmp/opencode` → `/dev/nvme0n1p3 btrfs`) |
| Files on disk | **11 001** (`find -type f` + `wc -l`: 11 000 from the corpus + the manifest) |

The generator lives in **one single place**, `tests/support/corpus.py`, and is consumed by the three clients:
the scale bench (it **imports** it, it no longer duplicates the logic), the module's own CLI and the
manifest tests.

## 2. Materialization time, size and hash

| Measurement | Value | Method (command) |
| --- | --- | --- |
| Cold materialization #1 | **2 677 ms** | **monotonic** clock (`time.monotonic()`) inside the CLI |
| Cold materialization #2 (new dir) | **2 276 ms** (2,403 s wall) | `time.monotonic()` + shell `time` |
| Verification of an already-materialized corpus | **1 348–1 495 ms** | the same CLI in reuse mode (hashes 11 000 files) |
| Apparent corpus size | **10 586 197 B** (10,1 MiB) in 11 000 files | manifest's `totals.bytes` |
| Size on disk | **45 M** | `du -sh /tmp/opencode/phase6-corpus` |
| Manifest | **1 623 185 B** (1,5 MiB) | `stat -c %s corpus-manifest.json` |

The 45 M of `du` against the ~11,7 MiB apparent (`du -sb` → 12 209 382 B) are the block cost
on btrfs for ~0,5-1,2 KB files: **not** a corpus defect, it is how the FS rounds.
Initial materialization takes seconds, not the ~10 min that cold indexing cost:
what is expensive is the index, not the corpus.

## 3. Reproducibility — hashes

| Artifact | Value |
| --- | --- |
| `tree_sha256` (sha256 of the sorted `<sha256>  <path>` lines) | `27a20c0563902ca304128aff3d30c63ce6454e8802061f7e19226a0e4983ecd2` |
| `sha256` of the `corpus-manifest.json` file | `559a2362cfd4a54a7d666e547d2e9c85fb8cc6e92c0d3bde1cbbd4e53c85e5b8` |

Evidence that it is **the same corpus** and not a similar folder:

1. **Three materializations** (two complete + one measurement run) gave the **same**
   `tree_sha256` and the **same** manifest `sha256`; the second was materialized at
   `/tmp/opencode/phase6-corpus-b` and `cmp` of the two canonical JSONs came out identical
   (`manifiestos byte a byte idénticos`). The `-b` directory was deleted afterwards (that script created it).
2. **Contrast with the previous generator:** the `_seed_corpus` that lived inside
   `bench_delta_scale.py` at `HEAD` was run separately and the **11 000** `sha256sum`s of the two
   trees are byte-for-byte equal (`cmp` of the lists → OK). The refactor **did not change a single byte**
   of what the bench materialized; it only removed the duplicated logic from it.
3. The manifest **contains no** timestamps, absolute paths or write order: it is
   `json.dumps(sort_keys=True, separators=(",", ":"))` over `files` sorted by path. That is why
   two different folders produce the same text.

## 4. Reuse with no re-indexing

`materialize_or_verify(root, ...)` is the gate of the calpullis that need the corpus
(T4/T5): if it finds `corpus-manifest.json`, it **verifies** the hashes and skips
materialization (1,3-1,5 s, measured above); if it does not find it, it materializes.

Defensive contract (tested in the test and by hand on the real corpus):

* intact corpus ⇒ `reused: true`, **zero writes** (the sample's `mtime_ns` do not change);
* one altered file ⇒ `RuntimeError: corpus alterado en … (2 discrepancias): tamaño distinto …
  sha256 distinto …` and **it is not silently regenerated** (the tampered file stays as it was);
* manifest from another seed/count ⇒ `RuntimeError` (another's corpus is not overwritten nor is anything deleted).

## 5. Shape of the manifest

```json
{"files":[{"bytes":907,"kind":"md","path":"00-resources/notas-00/nota-00000.md","sha256":"…"}],
 "generator_version":"1","seed":20261103,
 "totals":{"bytes":10586197,"files":11000,"md":10000,"pdf":1000},
 "tree_sha256":"27a20c…3ecd2"}
```

`path` is **relative to the corpus root** (POSIX), `kind` ∈ `md|pdf`. Changing the generated content
forces raising `GENERATOR_VERSION`, which is what invalidates old manifests.

## 6. Non-interference guard

`obsidian-workspace/.tepochcalli/{db,models}` **do not exist** in this checkout, before or after:

```text
stat: cannot statx '…/obsidian-workspace/.tepochcalli/db': No such file or directory
stat: cannot statx '…/obsidian-workspace/.tepochcalli/models': No such file or directory
-- ficheros del payload modificados durante la corrida (find -newer):
(vacío = el corpus no tocó el payload)
```

The corpus writes **only** under `--root`; the manifest goes to the root of that same `--root`. There is
no write path towards the payload: the bench keeps its final check and this
measurement repeats it (`find obsidian-workspace -newer <marca>` empty).

## 7. TDD: red before the module

Test written first (`tests/support/test_corpus_manifest.py`, tiny corpus 5 md + 3 pdf):

```text
$ cd obsidian-workspace/.tepochcalli && uv run python -m pytest ../../tests/support/test_corpus_manifest.py -q
E   ModuleNotFoundError: No module named 'corpus'
ERROR ../../tests/support/test_corpus_manifest.py
!!!!!!!!!!!!!!!!!!!! Interrupted: 1 error during collection !!!!!!!!!!!!!!!!!!!!
```

Green after creating `tests/support/corpus.py`:

```text
5 passed in 0.23s
```

Covers: (a) one entry per file with `path`/`sha256`/`bytes`/`kind` + `seed`,
`generator_version` and `totals`; (b) same seed ⇒ identical canonical JSON and tree hash;
(c) valid manifest ⇒ reuse with `mtime_ns` intact; (d) missing manifest ⇒
materializes; (e) altered file ⇒ discrepancies and `RuntimeError` with no regeneration.

`tests/support/` was added to `testpaths` in `obsidian-workspace/.tepochcalli/pyproject.toml`
(**one line**): without it the gate would not collect the manifest test. No payload content
file was touched (`.opencode/`, `AGENTS.md`, `opencode.json`).

## 8. State of the gates

| Gate | Result |
| --- | --- |
| `just python-lint` (`ruff check .`) | **All checks passed** |
| `just python-fmt-check` | **171 files already formatted** |
| `just python-typecheck` (`mypy --strict`, 40 files) | **Success: no issues found** |
| `just md-lint` | **0 issues** |
| Full suite (recipe of the time: `python-test`; today `just ci`) | **747 passed, 3 deselected, 63 failed** |
| `just rust-ci` | **not executable in this checkout** (see below) |
| Scale bench | still **outside** `just ci` (it is not `test_*`; runtime dominated by cold indexing) |

**The 63 failures of that run (recipe of the time: `python-test`) are pre-existing and unrelated to T1** — all in
`test_payload_permissions.py` (62) and `test_opencode_payload_registration.py` (1), which read the
`permissions` blocks of `obsidian-workspace/.opencode/agents/*.md` and expect `deny` where today
there is `ask` (e.g. `.env` in `kukulkan.md`, which declares no `read` rules). Verified in a
**clean** worktree at `HEAD` (`c2d19c9`, `/tmp/opencode/t1-pristine`, deleted afterwards):
**63 failed, 26 passed in 3,51 s** — the same red, with not a single line of mine in the tree. It is not
fixed here: the payload is **frozen** (D-P6-1) and the fix belongs to its owner. It stays
declared as an open finding for the FTR.

**`rust-ci` does not run in this checkout:** `cargo clippy` fails compiling `libc 0.2.191` with
`could not execute process … /build-script-build (never executed): Permission denied (os error 13)`.
The repo lives on `fuseblk` (NTFS-3G) and the build-script binary is not executable there — it is the
already-known environment limit of the mount, not an effect of T1 (which does not touch `crates/`:
`git status` shows no Rust file). That is why **`just quality` as a complete recipe
cannot come out green in this checkout**; its executable halves were run one by one
(above) and the Rust side is declared **not executed**, not green.

## 9. Commands

```bash
# materialize (or reuse if the manifest verifies) the complete corpus.
# `UV_PROJECT_ENVIRONMENT=venv` is the Justfile's documented quirk: without it
# `uv` creates `.tepochcalli/.venv` (1,9 GB) instead of reusing the payload venv.
UV_PROJECT_ENVIRONMENT=venv uv run --project obsidian-workspace/.tepochcalli \
    python tests/support/corpus.py \
    --root /tmp/opencode/phase6-corpus --md 10000 --pdf 1000 --seed 20261103

# equivalent with no `uv` (the payload's pinned interpreter, the one of the measurements)
obsidian-workspace/.tepochcalli/venv/bin/python tests/support/corpus.py \
    --root /tmp/opencode/phase6-corpus --md 10000 --pdf 1000 --seed 20261103

# manifest test (tiny, <2 s, it is in `just ci`)
just python-test-file corpus_manifest

# the scale bench remains equally invocable (--dir/--keep intact) and now imports the generator
cd obsidian-workspace/.tepochcalli && uv run python ../../tests/benchmarks/bench_delta_scale.py --dir /tmp/opencode
```

## 10. What this calpulli does NOT do

* It does not index the corpus (that is T4/T5): here it is only materialized and verified.
* It does not publish Δ or `search` figures (criteria 2 and 3): those numbers belong to other calpullis.
* It does not touch `docs/TRD.md`, `docs/BACKLOG.md`, `README.md` or the content payload.
* It does not commit: it leaves 4 code/config files for the orchestrator
  (`tests/support/corpus.py`, `tests/support/test_corpus_manifest.py`,
  `tests/benchmarks/bench_delta_scale.py` and the `testpaths` line in
  `obsidian-workspace/.tepochcalli/pyproject.toml`) plus this report.
