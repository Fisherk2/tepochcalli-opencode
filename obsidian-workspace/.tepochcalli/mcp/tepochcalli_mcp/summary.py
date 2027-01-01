"""The converter success summary (D36/M3): 5 keys read from the WRITTEN file.

Frozen wire contract (spec-mcp-server §Converter tools): `written_to`,
`source_uri`, `bytes`, `chars`, `preview` (≤500 characters) and `truncated` —
only when the preview was trimmed. There is no `ok` key: the summary IS the
confirmation and failure is an `{error: …}` payload.

It is built from DISK (`stat` for `bytes`; the decoded text in
blocks for `chars` and `preview`), never from the in-memory markdown: it is what
proves the written file is the source of truth (mitigation OM-1 of
ADR-009) and what keeps memory bounded with documents up to 100 MB.

`serialize_budget` applies the ceiling of 1,400 SERIALIZED characters (M3,
≈200 ES/EN tokens): when exceeded it trims `preview` and marks `truncated`; the rest
of the keys are never touched. It uses the same `json.dumps(ensure_ascii=False)` as
`tools.json_result`, so the budget measures exactly what travels in
`content[0].text`.
"""

from __future__ import annotations

import json
from pathlib import Path
from typing import Final

PREVIEW_CHARS: Final = 500
"""Preview cap: the agent needs to recognize the document, not read it (D36)."""

SUMMARY_CHAR_CEILING: Final = 1400
"""Serialized summary ceiling — M3 (≈200 ES/EN tokens with the `budget` estimator)."""

SCAN_CHARS: Final = 64 * 1024
"""Read block in characters: bounds RAM even if the document weighs 100 MB."""


def _scan_text(target: Path) -> tuple[int, str]:
    """Count characters and captures the preview in blocks, without loading the file.

    Text mode (not binary) to inherit the same strict UTF-8 and the same
    line-ending translation as `Path.read_text`: `chars` and `preview` stay
    identical to the contract, also with multibyte or CRLF.
    """
    parts: list[str] = []
    kept = 0
    chars = 0
    with target.open(encoding="utf-8") as handle:
        while chunk := handle.read(SCAN_CHARS):
            chars += len(chunk)
            if kept < PREVIEW_CHARS:
                take = chunk[: PREVIEW_CHARS - kept]
                parts.append(take)
                kept += len(take)
    return chars, "".join(parts)


def build_summary(
    target: Path, *, source_uri: str, vault_root: Path | None = None
) -> dict[str, object]:
    """5-key summary (fixed order) read from the already written file in `target`.

    `vault_root` turns `written_to` into the vault-relative path the wire
    publishes; without it `target` is reported as-is. `truncated` appears only if the
    text exceeds `PREVIEW_CHARS` — the full file stays on disk.
    """
    chars, preview = _scan_text(target)
    written_to = (
        target.as_posix()
        if vault_root is None
        else target.resolve().relative_to(vault_root.resolve()).as_posix()
    )
    summary: dict[str, object] = {
        "written_to": written_to,
        "source_uri": source_uri,
        "bytes": target.stat().st_size,
        "chars": chars,
        "preview": preview,
    }
    if chars > PREVIEW_CHARS:
        summary["truncated"] = True
    return summary


def serialize_budget(summary: dict[str, object]) -> str:
    """Canonical JSON of the summary, with `preview` trimmed to fit in 1,400 characters.

    Only `preview` is trimmed (and `truncated` marked): the remaining keys are the
    contract. An empty `preview` that still did not fit is delivered anyway — an
    incomplete summary never justifies breaking the payload shape.
    """
    text = json.dumps(summary, ensure_ascii=False)
    if len(text) <= SUMMARY_CHAR_CEILING:
        return text
    payload = {**summary, "truncated": True}
    preview = str(payload.get("preview", ""))
    # The JSON length grows with each preview character: binary search for the
    # longest fitting prefix, instead of re-serializing at each trim (O(n²)).
    low, high = 0, len(preview)
    while low < high:
        middle = (low + high + 1) // 2
        payload["preview"] = preview[:middle]
        if len(json.dumps(payload, ensure_ascii=False)) <= SUMMARY_CHAR_CEILING:
            low = middle
        else:
            high = middle - 1
    payload["preview"] = preview[:low]
    return json.dumps(payload, ensure_ascii=False)
