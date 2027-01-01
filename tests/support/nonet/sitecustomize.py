"""ZERO-NETWORK canary guard: blocks all AF_INET/AF_INET6 egress at Python startup.

Phase 1's M3(b) pattern (`test_pipeline_integration._outbound_blocked`), taken
to the CHILD: a `sitecustomize` on `PYTHONPATH` is imported in every Python
process started with that env — here, the `tepochcalli_mcp` MCP server that
runs `index_refresh`. Any IPv4/IPv6 `connect` attempt RAISES
`OSError`, so:

* a model download or any HTTP dial would break the refresh ⇒ the tool
would answer canonical `INTERNAL` and the success test would fail (self-demanding);
* an LLM API call is, itself, an outbound connection — the same
guard covers “zero network” and “zero LLM” (M3: the socket patch is what
really forbids any egress, including the LLM provider's).

`HF_HUB_OFFLINE=1` (set by the test) avoids even the HF client's attempt;
this guard is the safety net that PROVES it instead of believing it.
Deliberately equal to M3's: only `connect` — the system's DNS resolution
stays outside, as in Phase 1.
"""

from __future__ import annotations

import socket

_real_connect = socket.socket.connect


def _guard(self: socket.socket, address: object, *args: object, **kwargs: object) -> None:
    """Raise `OSError` on any IPv4/IPv6 outbound connection (M3 canary)."""
    if self.family in (socket.AF_INET, socket.AF_INET6):
        raise OSError(f"canario nonet: salida de red prohibida hacia {address!r}")
    return _real_connect(self, address, *args, **kwargs)  # type: ignore[attr-defined]


socket.socket.connect = _guard  # type: ignore[method-assign]
