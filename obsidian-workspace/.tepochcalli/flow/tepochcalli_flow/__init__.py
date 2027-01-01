"""Tepochcalli RAG flow: incremental CocoIndex pipeline (Phase 1 scaffold)."""

import os

from tepochcalli_flow.version import payload_version

# cocoindex 1.0.25 emits its Rust core `tracing` to STDOUT, and its telemetry
# writes `usage tracking event ... failed` when the ping to
# `cocoindex.gateway.scarf.sh` does not arrive (5 s timeout, fire-and-forget). Here
# stdout is the JSON-RPC wire (ADR-005) and the one-line JSON the
# wizard parses: a single log line breaks the protocol. Reproduced and hunted down in
# `tests/integration/test_mcp_refresh_progress.py`.
#
# Upstream moved it to stderr in PR #2717 (2026-11-07), a month AFTER the pin
# `cocoindex==1.0.25` ⇒ this release does not carry it. It is set in the package `__init__`
# because it is the first thing that runs on every import path
# (`tepochcalli_flow.app`, `python -m tepochcalli_mcp`, `python -m tepochcalli_flow`)
# and the subscriber is installed exactly at `import cocoindex`.
#
# Unconditional assignment: if the operator exports `RUST_LOG=info` it breaks
# the protocol again. Remove these two lines when bumping the cocoindex pin to a
# release after 2026-11-07 (includes #2717) — a pinned-dependency change
# that requires the owner's approval.
os.environ["RUST_LOG"] = "off"
os.environ["COCOINDEX_DISABLE_USAGE_TRACKING"] = "1"

__version__ = payload_version()
