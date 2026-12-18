"""`convert_document` handler: vault document → `.md` on disk → summary (T9).

The defect this tool closes (ADR-009, diagnosis `fix01`): the standalone MCP
returned the **full** markdown in `content[0].text` and a 100-page conversion
saturated the context window. Here the body NEVER crosses the wire: it is
written to disk and the response is the 5-key summary of `summary.py`, read
from the WRITTEN file (OM-1). Converting ≠ indexing (D49): the engine indexes the
originals; to index use `index_refresh` or `add_source`.

Contract and precedence, in order:

1. **B′ boundary** (D31) — `path` with `validate_input_path(..., expect="file")`:
   nonexistent or directory ⇒ `VALIDATION_ERROR` BEFORE touching markitdown
   (D64; without this the engine would turn it into `INTERNAL` for a mistyped path).
   `output_path` with `validate_destination`: its parent is validated.
2. **Catalog** (D39) — effective extension (`format` or the file's) outside
   `formats.SUPPORTED_FORMATS` ⇒ `VALIDATION_ERROR` with the list in `details`.
3. **Conversion** — seam injected by the composition root (`tools/` does not
   import markitdown). `formats.UnsupportedFormatError` ⇒ `VALIDATION_ERROR`;
   any other failure ⇒ `SOURCE_UNREACHABLE`. Empty or whitespace-only markdown
   ⇒ `SOURCE_UNREACHABLE` with `GUIDE_OCR` (“this converter does no OCR”) and
   **without** writing partials.
4. **Write** — `writer.write_atomic` (the SAME function as `add_source`):
   identical ⇒ does not rewrite; different ⇒ `VALIDATION_ERROR` with a proposed
   alternative. User material is never overwritten (D66).
5. **Summary** — exactly `summary.build_summary(written, …)`: `written_to`,
   `source_uri`, `bytes`, `chars`, `preview` (+ `truncated`). No `ok` key.

`@errors.internal_guard` (G1) wraps the complete handler: any unmapped failure
⇒ canonical `INTERNAL`, with the traceback only in the stderr log.
"""

from __future__ import annotations

import logging
from collections.abc import Callable
from pathlib import Path

from tepochcalli_mcp import errors, formats, paths
from tepochcalli_mcp.tools._convert_tail import LocalConvert, destination_path, write_converted

logger = logging.getLogger(__name__)


@errors.internal_guard
async def convert_document(
    path: str,
    output_path: str | None = None,
    format: str | None = None,
    *,
    vault_root: Callable[[], Path],
    convert: LocalConvert,
) -> dict[str, object]:
    """5-key summary of the written `.md` — the body does not travel (D36).

    `convert` is the `convert_local(path, source_uri=…, extension_hint=…)` seam
    of the composition root, typed with the `LocalConvert` Protocol (`_convert_tail`);
    positional arguments of the MCP contract: `path`,
    `output_path?`, `format?`. W-06 (owner order, 2026-11-03): `format`
    forces the destination suffix and ALSO acts as a conversion hint
    (`StreamInfo.extension`) — a file with no extension + `format=".txt"`
    converts. The tail (typed failures, empty, write, summary) lives in
    `tools/_convert_tail.py`.
    """
    root = vault_root().resolve()
    try:
        source = paths.validate_input_path(path, root, expect="file")
        hint = formats.normalize_suffix(format) if format else None
        suffix = _destination_suffix(hint, source)
        target = paths.validate_destination(
            destination_path(output_path, paths.slugify_uri(path), suffix),
            root,
        )
    except paths.VaultPathError as exc:
        return errors.validation_error(str(exc), exc.details)
    return await write_converted(
        run_convert=lambda: convert(source, source_uri=path, extension_hint=hint),
        target=target,
        source_uri=path,
        vault_root=root,
        tool="convert_document",
        logger=logger,
    )


def _destination_suffix(hint: str | None, source: Path) -> str:
    """Extension of the DESTINATION: `format` forces it; without it, `.md` (D37).

    `hint` is the `format` already normalized by the handler (the SAME value that
    serves as conversion hint) — it is not recomputed here. Catalog validation
    uses the EFFECTIVE extension (`hint` or the document's): outside the
    catalog ⇒ `VaultPathError` (the edge maps it to `VALIDATION_ERROR` with
    the list).
    """
    effective = hint or formats.normalize_suffix(source.suffix)
    if not formats.is_supported(effective):
        raise paths.VaultPathError(
            f"formato no soportado: {effective or '(sin extensión)'!r}",
            {"formats": list(formats.SUPPORTED_FORMATS)},
        )
    return hint or ".md"
