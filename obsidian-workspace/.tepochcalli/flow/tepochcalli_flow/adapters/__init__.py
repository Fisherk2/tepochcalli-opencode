"""Infrastructure adapters of the flow — THIS is infrastructure code (T9).

`tepochcalli_flow.adapters` implements the ports of `tepochcalli_flow.ports`
concretely the real store (LanceDB, ADR-002/005). Unlike the port, THIS
package DOES import `lancedb`: the hexagonal boundary runs between `ports.py` (no
engine) and here (with engine) — the CP-B architecture test verifies it in
both directions.

Importing this package does NOT start anything: `__init__.py` is intentionally empty
adapters are imported by their submodule (e.g.
`tepochcalli_flow.adapters.lancedb_reader`).
"""
