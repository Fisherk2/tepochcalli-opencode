# Diagnosis: 0.1.0-beta.17 field — duplicated V-12, probe with no progress, per-provider API latency

**Issue:** owner field session (no GitHub issue)
**Date:** 2026-12-15
**Severity:** media — the V-12 UI misleads and the probe looks hung; API latency does not block, but a refresh may take tens of minutes with no prior warning
**Status:** implemented and verified locally (2026-12-15, §8); commits, bump and PyPI-only publication pending an order
**Version:** `0.1.0-beta.17` · branch `release/v0.1.0` · HEAD `a337c33` (brief's datum)
**Scope:** owner field report of 2026-12-15 + beta.18 decisions already taken by the owner (D-UI/D-PROBE/D-GATE). No code is touched in this phase.

---

## 0. Method, evidence and limits

Evidence for this diagnosis, with no new execution:

- Owner's beta.17 field report (2026-12-15): raw UI, probe,
  refreshes, provider-dashboard and search data, transcribed as-is in §1.
- The current local table in `README.md` §Performance (same machine): 16 pages
  ≈9,9 s first ingestion; 335 pages ≈159 s (50,6 s extraction + 108,5 s indexing);
  444 pages extraction only 95,1 s; indexing RSS ≈1,5–1,8 GiB.
- Specs in force when freezing: `spec-installer-wizard` §Amendment beta.17 (V-12
  and manual probe), `spec-mcp-server` §Amendment beta.17 (provider-error
  classification), `spec-embeddings` §Amendment beta.17 (`api_base`).
- The mock desired by the owner in `docs/backlog/wizard-cli-vistas.md` (V-12),
  with uncommitted OpenRouter examples of his, preserved in beta.18.

Declared limits:

- `elapsed_ms` on API refreshes is the `index_refresh` wall reported by
  the tool, not an extraction/embed/upsert breakdown: every per-stretch attribution in
  §5 is labelled DERIVADA.
- The provider-dashboard figures are published as reported
  (97 requests, 31,0k input tokens): they do not match chars/4 of the extracted
  chars (§4) and **no cause is claimed** for that discrepancy.
- beta.18 verification is the local run already executed that §8
  transcribes as-is (without rounding or inventing); this documentary phase does not
  re-run it.

Labels: **CONFIRMADO** (measured/observed in the field) · **DERIVADO**
(arithmetic on field figures, labelled as such) · **DECISIÓN** (owner order
already taken, not re-litigated).

---

## 1. R1–R7 table: observation → label → reading

### R1 — V-12 duplicates the prompts (UI)

| Observation | Label | Reading |
| --- | --- | --- |
| The screen paints labels and «▶️ Type the…» lines above; `dialoguer` repeats the real prompt below | CONFIRMADO | There are two prompt texts per field; the upper one is decorative and the real one is `dialoguer`'s. The owner believed he had to type up top |

beta.18 correction: D-UI1/D-UI2 (§5) — a single prompt per field, with
label+example+help inside the single prompt.

### R2 — «Probar modelo» with no progress during the call

| Observation | Label | Reading |
| --- | --- | --- |
| Pressing «Probar modelo» shows no bar, spinner or log for up to 8,3 s; on finishing «Embedding OK: dims=4096, latency=8330ms» + «Download: none (API model)» + Accept/Cancel appears | CONFIRMADO | The beta.17 probe's single call works, but the view stays mute while it lasts |

beta.18 correction: D-PROBE (§5) — V-13-style operation via `ui.run_stages`,
clean result panel on exit.

### R3 — OpenCode Go API latency on refresh and search

| Observation | Label | Reading |
| --- | --- | --- |
| Go probe `qwen3-embedding-8b` (4096 dims, base `https://opencode.ai/inference/go/openai/v1`): 1 call = 8330 ms | CONFIRMADO | A single short call already takes 8,3 s |
| Refresh A (16 pages + 335 pages = 351 pages): `elapsed_ms` 1472240 (24m32s) | CONFIRMADO | The full wall includes local extraction |
| Provider dashboard on refresh A: 97 requests, 31,0k input tokens, 0 output, < $0.01; per-request latency observed ≈1,5 s | CONFIRMADO | The provider served the calls; time is explained per request, not by cost |
| Refresh B (444 pages alone, 527068 extracted chars): `elapsed_ms` 617656 (10m18s) | CONFIRMADO | Same provider, second long pass |
| Go `search`: `took_ms` 2820 / 6865 / 4715 (three queries) | CONFIRMADO | API search sits at 2,8–6,9 s, far from the local criterion <500 ms |

### R4 — Go cost on refresh A

| Observation | Label | Reading |
| --- | --- | --- |
| Go dashboard: < $0.01 for refresh A (351 pages, 31,0k reported tokens) | CONFIRMADO | Cost is not the variable: it is ≈0 in what was measured |

The rule of three on this base is labelled DERIVADA in §5 and in the README.

### R5 — Swap to OpenRouter free: the same work, another time

| Observation | Label | Reading |
| --- | --- | --- |
| OpenRouter `nvidia/nemotron-3.5-embed-8b:free` ($0, free tier): the 16 pages + 444 pages + 335 pages set (795 pages) reindexed with `elapsed_ms` 190292 (3m10s) after changing model | CONFIRMADO | Same pipeline and same material aggregating the three pieces; the new provider takes a fraction of Go's time |

It is §3's central evidence: identical pipeline, another provider, another time.

### R6 — Conversion to Markdown OK

| Observation | Label | Reading |
| --- | --- | --- |
| Conversion of 444 pages → `arquitectura.md` (531077 bytes, 527068 chars) OK via `convert_document` | CONFIRMADO | The in-process converter (beta.17) converts the large document without beta.16's 120 s cut |

### R7 — `null` headings on PDF, unchanged

| Observation | Label | Reading |
| --- | --- | --- |
| PDF citations still carry `heading: null` | CONFIRMADO | Unchanged from beta.16: the markitdown PDF extract carries no ATX (S9 bounded D54 by format; on PDF honest `null` remains) |

---

## 2. API field versus local (same machine)

| Measure | Local (README table) | API observed in beta.17 |
| --- | --- | --- |
| 16 pages, first ingestion | ≈9,9 s | — (included in the Go/OpenRouter refreshes) |
| 335 pages | ≈159 s (50,6 s extraction + 108,5 s indexing) | Go refresh A (351 pages with the 16): 1472,24 s wall |
| 444 pages, extraction alone | 95,1 s | Go refresh B: 617,66 s wall (extraction + embed/upsert) |
| Indexing RSS | ≈1,5–1,8 GiB | — (the embedder is remote; the host does not load the model) |
| `search` | criterion <500 ms | Go: 2820 / 6865 / 4715 ms (`took_ms`) |
| Marginal cost | $0 | Go <$0.01 (351 pages); OpenRouter free $0 |

Reading: with the same pipeline, the variable changing between Go and OpenRouter
is the provider's per-call time (and, on free tiers, its limits),
not the cost —≈0 in both measured cases— nor the local design.

---

## 3. Owner's conclusion (DECISIÓN)

Latency is the provider's: same pipeline, another provider = another time.
The owner orders two things, already taken and not re-litigated here:

1. **Latency gate in `index_refresh`** — before indexing, ONE call; if it
   takes >10000 ms, cancel without indexing anything (D-GATE, §5).
2. **Publish beta.18 only on PyPI** — another session executes it after the
   implementation; this diagnosis only freezes the contract.

---

## 4. Honesty flag: reported tokens versus chars

The 31,0k input tokens Go's dashboard reports for refresh A
**do not match** chars/4 over the ≈1,05M chars extracted from those 351 pages
(≈250k by chars/4). They are published as the provider reported them:

- **cost** is extrapolated over the provider-**reported** tokens;
- **time** is extrapolated over **measured** pages/chars in the local wall.

No cause of the discrepancy is claimed (it may be provider counting,
deduplication, batching or dashboard sampling: without evidence,
none is chosen).

---

## 5. beta.18 plan (closed decisions)

| # | Change | Spec freezing it | Acceptance (summary) |
| --- | --- | --- | --- |
| D-UI1 | V-12 with no labels nor «▶️ Type…» lines: body = files to touch + key notice; three ordered inputs base→ID→key with `dialoguer`'s single prompt carrying label+example+help; retries with static ⚠️ and no echo and the same prompt; Esc via the current port | `spec-installer-wizard` §Amendment beta.18 | No «▶️» nor duplicated labels; exact prompts once each |
| D-UI2 | Input sanitisation: base = current `validated_api_base` rules; ID without whitespace/control/`://`/quotes/backslash/backtick, no leading `-`, ≤512; key `note_secrets` before the probe, never in errors; empty ID/key re-asks with ⚠️ instead of aborting silently (declared change); the hand-written TOML loader is not hardened further except on evidenced parity | `spec-installer-wizard` §Amendment beta.18 | Invalid/empty ⇒ ⚠️ with no echo + re-ask; no error contains the key |
| D-PROBE | Manual probe inside a V-13-style operation screen via `ui.run_stages`: clean view, spinner+bar, «Testing embedded model» stage (1 milestone), initial host-only log line `POST {host}/embeddings — 1 call`; on exit, clean result panel (Embedding OK dims/latency or ⚠️ by retained cause A11y-I1/I2) before Accept/Cancel; non-TTY inline with no ANSI as today | `spec-installer-wizard` §Amendment beta.18 | Visible progress during the single call; host-only log with no key/body |
| D-GATE | Latency gate in `index_refresh` (flow layer): only `litellm` provider; after the lock and before walk/extraction/indexing, exactly 1 `test` probe call with monotonic latency; >10000 ms ⇒ abort without touching the index with `E_PROVIDER_LATENCY` (`details: {cause: "latency_gate", latency_ms, threshold_ms: 10000}`, constant `LATENCY_GATE_THRESHOLD_MS = 10_000`); if the probe call fails, current classification governs (`E_API_AUTH`/`E_MODEL_INVALID`/`INTERNAL` with `details.cause`); a no-change refresh also pays the call; MCP log line on abort; `search`/`add_source`/conversion with no gate in beta.18 | `spec-mcp-server` §Amendment beta.18 + note in `spec-rag-engine`; cross line in `spec-embeddings` | Probe >10 s ⇒ `E_PROVIDER_LATENCY`, 0 files, `last_refresh` intact; local/`none` ⇒ 0 extra calls |
| README | API subsection in §Performance: 3-row table (Go A, Go B, OpenRouter), labelled DERIVADA rule of three with ≤ bounds (cost over reported tokens; time over measured pages/chars), §4 flag, local/API comparison and gate mention with spec link | `README.md` §Performance | Figures = this report's data; `just md-lint` at 0 |

DERIVADA rule of three (full arithmetic in the freezing session's report
and in the README): Go ≤$0,01/351 pages ⇒ ≤$0,028/1000 pages at
this density; ≤$0,01 per 31,0k reported tokens ⇒ ≤$0,32/1M
reported tokens; Go time ≈4,2 s/page wall (A) and ≈1,39 s/page (B) including
local extraction; OpenRouter ≈239 ms/page wall, and with the table's local extraction
(≈149 s for the three pieces) embed+upsert lands at ≈41 s ⇒
≈52 ms/page DERIVADO.

---

## 6. Declared risks and trade-offs

- **The gate is always paid on API:** a no-pending-changes refresh
  also makes its single probe call (trade-off declared in the spec: no
  pre-walk to avoid it). It is the cost of not indexing blind against a
  slow provider.
- **`search` stays gateless in beta.18:** observed Go searches
  (2,8–6,9 s) keep depending on the provider; beta.18 scope is only
  `index_refresh`, by express decision.
- **The gate's probe call is not free:** it counts as accepted, declared
  cost in the spec; with paid APIs it is 1 short call per refresh.
- **PDF headings:** stay `null` by design (R7); beta.18 does not reopen D54/S9.

---

## 7. Decisions taken by the owner in this field

1. V-12 asks for the three inputs ordered, without duplicating the prompt, with the
   examples pointed out in the single prompt (D-UI1/D-UI2).
2. The probe shows V-13-style progress and closes in a clean result-style panel
   before Accept/Cancel (D-PROBE).
3. Observed latency is the provider's; the D-GATE gate is installed in
   `index_refresh` (>10000 ms ⇒ cancel without indexing anything).
4. Beta.18 is published only on PyPI (subsequent execution, another session).

None of these decisions is re-litigated in implementation: if the code
contradicts them, this section and the §5 specs govern.

---

## 8. beta.18 close — real verification (2026-12-15)

**Hotfix status:** implemented and verified locally with the figures of
this section, as executed (no silent rounding); commits,
`0.1.0-beta.18` bump and PyPI-only publication pending an order — this
section publishes nothing.

### 8.1 Verification table per front

| Front / suite | Real result | What it asserts regarding D-UI / D-PROBE / D-GATE |
| --- | --- | --- |
| Documentary freeze | `just md-lint` **0 issues in 89 files** (stays 0 after this close) | D-UI1/D-UI2/D-PROBE/D-GATE contracts frozen in specs, V-12 guide and README benchmarks, readable and linked |
| Rust (wizard UI + corrector) | `just rust-ci` **EXIT 0**, 65 `test result: ok` suites (sole warnings: pre-existing manifest `homepage`) | D-UI1: V-12 with no labels nor «▶️ Type…», a single prompt per field in base→ID→key order, retry with ⚠️ and no echo and Esc via the port; D-UI2: base/ID/key sanitisation (empty re-asks, `note_secrets` before the probe, key in no error). D-PROBE covered with fakes and the no-TTY route (residual below) |
| Python D-GATE gate | `just python-test-file latency_gate` **12 passed** | D-GATE: only `litellm` pays 1 `test` probe call; >10000 ms ⇒ `E_PROVIDER_LATENCY` with `details.cause="latency_gate"`, 0 files and intact `last_refresh`; ≤10000 ⇒ continues; local/`none` ⇒ 0 extra; probe failure ⇒ current classification (`E_API_AUTH`/`E_MODEL_INVALID`/`INTERNAL`), never the gate code; `locked:true` precedes with no call |
| Python quality | `just quality`: clean ruff+fmt, strict mypy 44 files, **899 unit passed** | No contract or type regression in flow/MCP after wiring `latency_gate` (`True` in `index_refresh`, `False` in `add_source`'s internal refresh) |
| Engine | `just test-engine` **85 passed (954 s)** | Gate at flow layer after the lock and before walking any file; PDF headings stay `null` unchanged |
| MCP tools | `just test-mcp-tools` **82 passed (1059 s)** | MCP wiring of the gate and its error payload; `search`/conversion with no gate and no change |
| Security correctors (beta.18 diff) | **0 Critical, 0 High, 3 Low, 4 Info ⇒ GO**; the 3 Low closed by correctors BEFORE publishing | L1: ASCII + host labels in `validated_api_base` (declared deviation: `_` allowed in path); L2: the provider message no longer travels in domain exceptions (`server.py`, marker test); L3: Cf rejection + byte length in `validated_model_id`. Cheap Infos also closed: scheme normalised to lowercase on save and `escape_basic_string` covers DEL/C1 |
| Final sweep over the full tree | `just test-mcp-wire` **33 passed** (pytest 924,81 s; ≈926 s recipe —exceeds TD-38's 600 s development informative limit, with no failure and **no verified cause: no regression is claimed**) · `just test-acceptance` **10 passed (5,20 s)** · `just bench-smoke` **PASS, Δ 2377 ms < 10000 ms** (cold index 81770 ms, scanned=50 indexed=50) · `just md-lint` **0 issues / 89 files** | Wire shapes (including the `E_PROVIDER_LATENCY` row), golden acceptance and delta benchmark green on the already-corrected tree |

### 8.2 Declared residuals (undisguised)

- **Pre-existing twin pattern `api_cut`** (`embedder.py`): still
  carries scrubbed `str(exc)` on the read route. It is the same pattern the
  L2 corrector closed on the gate path; it remains a candidate for an analogous
  corrector, **outside beta.18**.
- **Probe spinner with no real TTY:** D-PROBE progress was exercised with
  fakes and via the no-TTY route, not on a real TTY.
- **Runtime parity of exotic scheme/host** asserted by reading, not measured
  against real `litellm`/`httpx`; the failure is closed anyway
  (capture validation rejects before building anything).
- **Gate probe's `asyncio.run` on the calling thread:** valid in the MCP
  (via `to_thread`) and in the synchronous CLI; a synchronous caller with a loop in
  progress on the same thread would receive `RuntimeError`.
- **Line bands:** `embedder_v12.rs` 553 (501–700 band: contract
  tables), `app.py` 690 and `config.py` 669 (501–700), `server.py` 719
  (701–1000, warning band) — each figure's justification goes in the
  commits, as CODE_STYLE demands.
- **Current-spec trade-off:** a no-change refresh with an API provider likewise pays
  its single probe call (no pre-walk to avoid it).
- **PDF headings:** stay `null`, unchanged in beta.18 (R7).
- **Wire time:** 924,81 s pytest (≈926 s recipe) versus TD-38's 600 s
  informative development limit, **with no verified cause**; it is not called a
  regression.

### 8.3 Conclusion

Ready for commits + beta.18 PyPI-only bump/publication.

---

## References

- Specs: [spec-installer-wizard](../../specs/spec-installer-wizard.md)
  §Amendment beta.18 · [spec-mcp-server](../../specs/spec-mcp-server.md)
  §Amendment beta.18 · [spec-rag-engine](../../specs/spec-rag-engine.md)
  §Incremental Δ semantics (beta.18 note) · [spec-embeddings](../../specs/spec-embeddings.md)
  §Amendment beta.17 (beta.18 cross line)
- Visual guide: [wizard-cli-vistas](../backlog/wizard-cli-vistas.md) V-12
- Previous diagnosis: [beta16-field-report](fix07-beta16-field-report.md)
- Public benchmarks: `README.md` §Performance
