# ADR-018: Refresh of the payload dependency constraints (pillow 13, litellm 1.110.4, filelock 4.2.1, soupsieve 4, opentelemetry-api 1.45.2)

* **Status:** Accepted 2026-11-24
* **Date:** 2026-11-24
* **Decision Makers:** Fisherk2 (repo owner; order to prepare `0.1.0-beta.2`); docs-writer (drafting)
* **Consulted:** [ADR-011](adr-011-politica-dependencias-dos-librerias.md) §4.6 (D56), `GHSA-92x9-889m-jgmw`, OSV.dev (verified 2026-11-24), `.tepochcalli/pyproject.toml` `[tool.uv] constraint-dependencies`
* **Informed:** maintainers of `.tepochcalli/pyproject.toml` and `uv.lock`, authors of the converter/engine suites, payload users
* **Traceability:** [CHANGELOG.md](../../CHANGELOG.md) (2026-11-24 row); [CHANGELOG.md](../../CHANGELOG.md) `[0.1.0-beta.2]`; `.tepochcalli/pyproject.toml` (`[tool.uv]`)

> **Scope note:** this ADR **REFINES** the pin policy of [ADR-011](adr-011-politica-dependencias-dos-librerias.md)
> —its §4.6/D56 and the `constraint-dependencies` mechanism—, **does not replace it**. The two-library diet
> (`cocoindex` + `markitdown`) and the rest of D1-D67 stay intact. ADR-011 remains
> **byte-identical**: *Accepted* ADRs are not re-edited.

## 1. Context and Problem Statement

The preparation of `0.1.0-beta.2` drags advisories in the payload's transitive tree. The security pin of
`litellm` fixed in Phase 3.5 (`>=1.106.2,<1.107.0`, D56) protected against the malware of the
`1.107.0` series (`GHSA-92x9-889m-jgmw`), but leaves the graph anchored to an old series and its
`filelock` ceiling blocks already published versions (`3.32.7` accumulates 13 advisories). In parallel, `pillow 12.3.0` (via
`markitdown[pdf,pptx]`) accumulates **5 CRITICAL CVEs** fixed in `13.0.0` —heap
overflows in FPX/JPEG/TIFF and argument injection toward Ghostscript—, and `soupsieve 3.0.3` and
`opentelemetry-api 1.45.1` add one advisory each.

Question: how to close those findings without adding direct dependencies or breaking ADR-011's pin
policy?

## 2. Decision Drivers

* **Close CRITICAL advisories:** 5 in `pillow` and 1 in each of `soupsieve` and `opentelemetry-api`.
* **Exit the compromised `litellm` range:** above `GHSA-92x9-889m-jgmw`.
* **Keep ADR-011 D56's mechanism:** a resolution constraint (`constraint-dependencies`),
  never a direct dependency; the `cocoindex[litellm]` extra keeps supplying the op.
* **Zero new libraries:** the five packages are already in the transitive tree.
* **Force `filelock>=4.2.1`:** `3.32.7` accumulates 13 advisories and the already published floor (`4.2.1+`) is clean.
* **Reproducible traceability:** `uv.lock` remains the exact record of the resolution.

## 3. Considered Options

* **Option A — Refresh the `constraint-dependencies` floors (chosen):** five resolution constraints
  (`litellm>=1.110.4,<1.111`, `filelock>=4.2.1`, `pillow>=13.0.0`, `soupsieve>=4.0.0`,
  `opentelemetry-api>=1.45.2`) without touching `dependencies`.
* **Option B — Declare the five as direct dependencies:** rejected — it contradicts the two-library diet
  (ADR-011 D52) and brings in packages our code does not import.
* **Option C — Keep the old pins and accept the advisories:** rejected — 5 CRITICAL unmitigated
  is not an acceptable risk in a release.
* **Option D — Pin exact versions (`==`):** rejected — unnecessary over-restriction; the exact
  pin already lives in `uv.lock` and the floors allow future patches without reopening the ADR.

## 4. Decision Outcome

**Chosen option: Option A**, because it closes the advisories while keeping ADR-011 D56's mechanism
(a resolution constraint over the whole graph) and adding no direct dependencies. The block ends up:

```toml
[tool.uv]
constraint-dependencies = ["litellm>=1.110.4,<1.111", "filelock>=4.2.1", "pillow>=13.0.0", "soupsieve>=4.0.0", "opentelemetry-api>=1.45.2"]
```

Target versions and reason:

| Package | Constraint | Resolved in `uv.lock` (2026-11-24) | Reason |
| --- | --- | --- | --- |
| `litellm` | `>=1.110.4,<1.111` | `1.110.4` | Above the range of `GHSA-92x9-889m-jgmw`; declares `filelock<5`, compatible with the floor `>=4.2.1` |
| `filelock` | `>=4.2.1` | `4.3.1` | `3.32.7` accumulates 13 advisories and `4.2.1+` is clean; now **forced** by explicit constraint, not merely unlocked |
| `pillow` | `>=13.0.0` | `13.0.0` | 5 CRITICAL CVEs fixed in `13.0.0` (FPX/JPEG/TIFF heap overflow, argument injection to Ghostscript) |
| `soupsieve` | `>=4.0.0` | `4.1.3` | 1 advisory fixed |
| `opentelemetry-api` | `>=1.45.2` | `1.45.2` | 1 advisory fixed |

The `<1.111` ceiling of `litellm` is kept on purpose: it bounds the verified series and avoids repeating the
`1.107.0` incident; raising it requires a new OSV verification and, if the range changes, a new ADR.

### 4.1 Confirmation

* **OSV.dev, verified 2026-11-24:** the five packages at the target versions do not appear in
  the affected range of their advisories (including `GHSA-92x9-889m-jgmw` for `litellm`).
* **`uv.lock`:** resolves the five versions of the table; `filelock` resolves `4.3.1` by the
  explicit constraint `>=4.2.1`.
* **Suites:** `test-converter` (markitdown + `pillow` 13) and `test-engine` must go green; the
  state is archived in the `0.1.0-beta.2` ship review.
* **No direct imports:** `grep` in `flow/`/`mcp/` references neither `pillow`, `soupsieve`,
  `opentelemetry-api` nor `litellm` (they remain transitive).

## 5. Pros and Cons of the Options

### Option A — Refresh the floors (chosen)

* ✅ **Pros:** closes the advisories of the five packages (5 CRITICAL CVEs in `pillow` and 13 in
  `filelock`); `filelock` rises from `3.32.7` to `4.3.1`; keeps the D56 mechanism and the two-library diet;
  zero new dependencies; the exact pin stays in `uv.lock`.
* ⚠️ **Cons:** it moves the `litellm` series (`1.107` → `1.110`) and forces a relock; `pillow` rises a
  major (`12` → `13`) and `filelock` from `3` to `4`, with PDF/PPTX extraction to revalidate.
* ⚖️ **Neutral:** —.

### Option B — Direct dependencies

* ✅ **Pros:** explicit visibility of the versions.
* ⚠️ **Cons:** breaks ADR-011 D52/D56; declares packages the code does not use.
* ⚖️ **Neutral:** —.

### Option C — Keep the pins

* ✅ **Pros:** zero changes and zero relock.
* ⚠️ **Cons:** leaves 5 CRITICAL open in a distributable artifact.
* ⚖️ **Neutral:** —.

### Option D — Exact versions

* ✅ **Pros:** fully deterministic resolution.
* ⚠️ **Cons:** blocks minor security patches; duplicates the pin `uv.lock` already makes.
* ⚖️ **Neutral:** —.

## 6. Consequences

* ✅ **Positives:** the `0.1.0-beta.2` payload ships without the known advisories; `filelock` rises to
  `4.3.1`; ADR-011's pin policy stays readable in a single block.
* ⚠️ **Negatives / Risks:** the `litellm` range moved and the transitive tree changes with the
  relock; `pillow 13` is a major jump and may alter markitdown's PDF/PPTX extraction
  (covered by `test-converter`).
* ⚖️ **Neutral:** no new dependencies, no MCP-contract change, no `uvx`-channel change
  (ADR-014) nor four-layer topology change.

## 7. Related Decisions

* [ADR-011](adr-011-politica-dependencias-dos-librerias.md) §4.6/D56 — **refined** (new floors,
  same mechanism), not replaced.
* [ADR-001](adr-001-motor-rag-cocoindex.md) — `cocoindex[litellm]` keeps supplying the op.
* [ADR-009](adr-009-conversor-resumen-sin-cuerpo.md) — `markitdown` remains the extractor; `pillow` and `soupsieve`
  arrive from it.
* [ADR-014](adr-014-distribucion-uvx-pypi.md) — release channel; the relock travels in the wheel.
* [ADR-016](adr-016-resiliencia-offline-y-rollback.md) — offline installation; the lock is materialized
  in the payload, with no extra runtime downloads.

## 8. Compliance and Review

* **Success metrics:** OSV with no findings for the five versions; `uv.lock` resolves
  `litellm 1.110.4`, `filelock 4.3.1`, `pillow 13.0.0`, `soupsieve 4.x`, `opentelemetry-api 1.45.2`;
  converter and engine suites green at the ship review.
* **Next review date:** 2027-05-24.
* **Revisit triggers:** new advisory within the range, stable publication of `litellm 1.111+`,
  `pillow 14` or `filelock 5`.

---
*Based on [MADR v4.0](https://adr.github.io/madr/), as in [adr-template.md](adr-template.md).*
