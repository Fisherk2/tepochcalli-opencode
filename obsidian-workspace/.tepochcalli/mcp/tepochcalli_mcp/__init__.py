"""Tepochcalli MCP server: `tepochcalli-rag`, the communication layer (Phase 2).

Local stdio process exposing the 4 tools with a frozen contract
(specs/spec-mcp-server.md): `search`, `index_refresh`, `add_source` and
`rag_status` (ADR-005: the ports/adapters boundary between harness and engine).
"""

from tepochcalli_flow.version import payload_version

__version__ = payload_version()
