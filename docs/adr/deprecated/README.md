# Deprecated ADRs — `docs/adr/deprecated/`

> Index of **historical** decisions, kept as an immutable record. Their bodies are
> **frozen byte by byte**: they are never re-edited, not even to fix relative links
> written when the file lived in `docs/adr/`. For the current decision, follow the
> replacement; the live index is in [docs/ARCHITECTURE.md](../../ARCHITECTURE.md) and in
> [SPEC.md](../../../SPEC.md).

| ADR | Reason for deprecation | Current replacement |
| --- | --- | --- |
| [ADR-003 — cargo-dist + GitHub Releases](adr-003-distribucion-cargo-dist.md) | Release backend never materialized: `dist.toml` deleted, TD-51 closed | [ADR-014](../adr-014-distribucion-uvx-pypi.md) (`uvx` + PyPI channel) |
| [ADR-006 — MiniLM as default embedding](adr-006-minilm-multilingue-default.md) | The default model and preselection are retired: there is no default model | [ADR-020](../adr-020-catalogo-embedders-sin-default.md) |
| [ADR-013 — `cargo binstall` channel](adr-013-distribucion-cargo-binstall.md) | Channel replaced; `cargo binstall` remains as legacy | [ADR-014](../adr-014-distribucion-uvx-pypi.md) |
| [ADR-018 — payload pin refresh](adr-018-refresco-pines-dependencias-payload.md) | Pin values superseded by the full beta.20 refresh; the pin policy itself is refined, not replaced | [ADR-029](../adr-029-refresco-pins-beta20.md) |
| [ADR-025 — `rag_status` ceiling 220](adr-025-techo-rag-status-220.md) | Ceiling superseded: `config.extraction` raises it to <250 with no information cut | [ADR-030](../adr-030-techo-rag-status-extraction.md) |

> ADR-026 (torch by device) is **not** deprecated: it was restored to
> [docs/adr/](../adr-026-torch-por-device.md) on 2026-12-21 as *Accepted (partially
> superseded by ADR-027/028)* — only its `device`→extra mapping is superseded.

A decision change is always made with a new ADR replacing the previous one (D1-D8 rule in
[AGENTS.md](../../../AGENTS.md)); `Accepted` ADRs are not re-edited.
