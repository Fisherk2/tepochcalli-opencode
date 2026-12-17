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
| [ADR-026 — torch by device](adr-026-torch-por-device.md) | Only its `device`→extra mapping is superseded by compute capability; the rest of the body remains in force | [ADR-027](../adr-027-torch-por-compute-capability.md) and [ADR-028](../adr-028-rocm-amd.md) |

A decision change is always made with a new ADR replacing the previous one (D1-D8 rule in
[AGENTS.md](../../../AGENTS.md)); `Accepted` ADRs are not re-edited.
