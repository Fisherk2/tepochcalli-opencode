# ADRs deprecados — `docs/adr/deprecated/`

> Índice de decisiones **históricas**, conservadas como registro inmutable. Los cuerpos están
> **congelados byte a byte**: nunca se re-editan, ni siquiera para corregir enlaces relativos
> escritos cuando el fichero vivía en `docs/adr/`. Para la decisión vigente, sigue el
> reemplazo; el índice vivo está en [docs/ARCHITECTURE.md](../../ARCHITECTURE.md) y en
> [SPEC.md](../../../SPEC.md).

| ADR | Razón de la deprecación | Reemplazo vigente |
| --- | --- | --- |
| [ADR-003 — cargo-dist + GitHub Releases](adr-003-distribucion-cargo-dist.md) | Backend de release nunca materializado: `dist.toml` borrado, TD-51 cerrada | [ADR-014](../adr-014-distribucion-uvx-pypi.md) (canal `uvx` + PyPI) |
| [ADR-006 — MiniLM como embedding default](adr-006-minilm-multilingue-default.md) | Se retira el modelo default y la preselección: no hay modelo por omisión | [ADR-020](../adr-020-catalogo-embedders-sin-default.md) |
| [ADR-013 — canal `cargo binstall`](adr-013-distribucion-cargo-binstall.md) | Canal sustituido; `cargo binstall` queda como heredado | [ADR-014](../adr-014-distribucion-uvx-pypi.md) |
| [ADR-026 — torch por device](adr-026-torch-por-device.md) | Solo su mapeo `device`→extra queda superseded por el compute capability; el resto del cuerpo sigue vigente | [ADR-027](../adr-027-torch-por-compute-capability.md) y [ADR-028](../adr-028-rocm-amd.md) |

El cambio de decisión se hace siempre con ADR nuevo que reemplaza al anterior (regla D1-D8 de
[AGENTS.md](../../../AGENTS.md)); los ADR `Accepted` no se re-editan.
