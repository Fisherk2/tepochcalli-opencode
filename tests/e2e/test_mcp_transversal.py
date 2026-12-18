"""T12 (c) — transversal test: NONE of the 7 tools returns the converted body.

The defect Phase 3.5 closes (`fix01`, ADR-009) was returning the complete
markdown over the wire; it saturated the agent's window. This test is the only one that
walks all SEVEN tools in a single session with a body carrying a unique
marker and asserts the marker appears in NO answer.

Design:

* Document of ≥100 000 characters with `MARKER` in the middle (outside the
500-char `preview`: if it appeared, it would be because the body crossed the wire, not
because the preview legitimately showed it).
* Converted with `convert_document` and with `convert_base64` to `salida/`, a
folder that is NOT an index root (`index_refresh` only indexes
`00-resources/`). So the marker lives on disk and is never indexable material:
`search` cannot return it by design.
* Then the 7 tools are invoked (the two conversions, `index_refresh`,
`search`, `add_source`, `rag_status`, `list_formats`) and it is asserted that the marker
is not in any `content[0].text`.

Must FAIL if anyone returns the markdown: checked by deliberately breaking the handler
and reverting (see the T12 report).
"""

from __future__ import annotations

import asyncio
import base64
from pathlib import Path

from support.mcp_server import running_server, server_env, warm_model, wire_payload

MARKER = "TEPOCHCALLI_TRANSVERSAL_BODY_SENTINEL"
"""Unique body marker: its presence on the wire reproduces the `fix01` defect."""

NOTA = "# Nota\n\nLa geografía del altiplano condiciona el calendario agrícola.\n"
PEQUENO = "# Pequeño\n\nMaterial mínimo para add_source.\n"


def _big_body() -> str:
    """Body ≥100 000 chars with the marker in the middle (never inside the preview)."""
    return "# Grande\n\n" + ("a" * 50_000) + MARKER + ("b" * 50_000) + "\n"


def test_no_tool_returns_the_converted_body_across_the_seven_tools(tmp_path: Path) -> None:
    """Walks the 7 tools: the marker is on disk and in NO wire answer."""
    vault = tmp_path / "vault"
    (vault / "00-resources").mkdir(parents=True)
    (vault / "staging").mkdir()
    (vault / "salida").mkdir()
    (vault / "00-resources" / "nota.md").write_text(NOTA, encoding="utf-8")
    (vault / "staging" / "pequeno.md").write_text(PEQUENO, encoding="utf-8")
    body = _big_body()
    assert len(body) >= 100_000
    (vault / "staging" / "grande.md").write_text(body, encoding="utf-8")

    models_link = warm_model(vault)
    env = server_env(vault, models_link)
    data = base64.b64encode(body.encode("utf-8")).decode("ascii")

    async def journey() -> dict[str, object]:
        payloads: dict[str, object] = {}
        async with running_server(env) as session:
            results = {
                "convert_document": await session.call_tool(
                    "convert_document",
                    {"path": "staging/grande.md", "output_path": "salida/doc.md"},
                ),
                "convert_base64": await session.call_tool(
                    "convert_base64",
                    {"data": data, "format": "md", "output_path": "salida/b64.md"},
                ),
                "index_refresh": await session.call_tool("index_refresh", {}),
                "search": await session.call_tool("search", {"query": "geografía del altiplano"}),
                "add_source": await session.call_tool(
                    "add_source", {"uri": (vault / "staging" / "pequeno.md").as_uri()}
                ),
                "rag_status": await session.call_tool("rag_status", {}),
                "list_formats": await session.call_tool("list_formats", {}),
            }
            for name, result in results.items():
                assert not result.is_error, f"{name}: {result.content[0].text}"
                # wire_payload requires canonical JSON and structured_content None.
                payloads[name] = wire_payload(result)
        return payloads

    payloads = asyncio.run(journey())

    # The conversion really happened: the marker is in both written files.
    assert MARKER in (vault / "salida" / "doc.md").read_text(encoding="utf-8")
    assert MARKER in (vault / "salida" / "b64.md").read_text(encoding="utf-8")

    # The indexed corpus answers (the test is not vacuous) and does NOT contain the marker.
    results = payloads["search"]["results"]
    assert isinstance(results, list) and results, "search must return the indexed corpus"
    assert all(MARKER not in str(item["text"]) for item in results)

    # Transversal: none of the 7 serialized answers contains the marker.
    for name, payload in payloads.items():
        assert MARKER not in str(payload), f"{name} returned the body over the wire"
