"""`convert_base64` handler: in-context bytes → `.md` on disk → summary (T10).

Same contract as `convert_document` (ADR-009), but the input is **base64
bytes** the agent already has in context: there is no path to validate as
input, only the type hint and the destination. The body NEVER crosses the wire: it is
written to disk and the response is the 5-key summary of `summary.py`.
Converting ≠ indexing (D49).

Contract and precedence, in order:

1. **Mandatory type hint** (D38) — `format` or the `filename` extension;
   with no hint (or one outside the catalog) ⇒ `VALIDATION_ERROR`. Guessing the
   extractor would turn opaque bytes into plausible but false markdown; the
   error names `list_formats` so the agent corrects the call.
2. **Decoding** — `base64.b64decode(..., validate=True)`; corrupt ⇒
   `VALIDATION_ERROR` (never `INTERNAL`: it is a malformed argument, D39).
3. **Identity** (D38) — `source_uri` = `filename` if given; without it,
   `base64:<sha256-8>` of the decoded bytes. The input as it arrived,
   never invented.
4. **B′ boundary** (D31) — `output_path` with `validate_destination`; omitted ⇒
   `00-resources/<slug>.md`.
5. **Conversion** — seam injected by the composition root (`tools/` does not
   import markitdown). Empty markdown ⇒ `SOURCE_UNREACHABLE` with `GUIDE_OCR` and
   **without** writing partials.
6. **Write + summary** — `writer.write_atomic` (D66 idempotence) and
   `summary.build_summary` read from the written file.

**OM-7:** the bytes are **untrusted** material: here they are only decoded and
passed to the converter; they are not interpreted, executed nor injected into any prompt.
"""

from __future__ import annotations

import base64
import binascii
import hashlib
import logging
from collections.abc import Callable
from pathlib import Path
from typing import Final

from tepochcalli_mcp import errors, formats, paths
from tepochcalli_mcp.tools._convert_tail import BytesConvert, destination_path, write_converted

logger = logging.getLogger(__name__)

MAX_BASE64_CHARS: Final = 140_000_000
"""Cap of base64 `data` (W-08): ~100 MB decoded (4 chars → 3 bytes).

The bytes travel IN THE AGENT'S CONTEXT: with no cap, decoding would be a
memory DoS in the vault process. Larger documents go via `file:`
(`convert_document`) — disk never crosses the wire.
"""


@errors.internal_guard
async def convert_base64(
    data: str,
    output_path: str | None = None,
    format: str | None = None,
    filename: str | None = None,
    *,
    vault_root: Callable[[], Path],
    convert: BytesConvert,
) -> dict[str, object]:
    """5-key summary of the written `.md` — the body does not travel (D36).

    `convert` is the `convert_bytes(data, filename=…, extension=…,
    source_uri=…)` seam of the composition root; positional arguments of the
    MCP contract: `data`, `output_path?`, `format?`, `filename?`. The tail (typed
    failures, empty, write, summary) lives in `tools/_convert_tail.py`.
    """
    root = vault_root().resolve()
    try:
        extension = _effective_extension(format, filename)
        raw = _decode(data)
        digest = hashlib.sha256(raw).hexdigest()[:8]
        source_uri = filename or f"base64:{digest}"
        # Without `filename`, the slug comes from the SAME identity as `source_uri`
        # (`base64-<sha256-8>`): retrying writes to the same destination and
        # D66 idempotence applies.
        slug = paths.slugify_uri(filename) if filename else f"base64-{digest}"
        target = paths.validate_destination(
            destination_path(output_path, slug, extension if format else ".md"),
            root,
        )
    except paths.VaultPathError as exc:
        return errors.validation_error(str(exc), exc.details)
    return await write_converted(
        run_convert=lambda: convert(
            raw, filename=filename, extension=extension, source_uri=source_uri
        ),
        target=target,
        source_uri=source_uri,
        vault_root=root,
        tool="convert_base64",
        logger=logger,
    )


def _effective_extension(format: str | None, filename: str | None) -> str:
    """Extension the extractor chooses: `format`, or that of `filename` (D38).

    With neither ⇒ `VaultPathError` naming `list_formats`: with no
    hint markitdown cannot choose a converter (D38). A hint outside the
    catalog falls the same way, with the catalog list in `details` (D39).
    """
    hint = formats.normalize_suffix(format or (Path(filename).suffix if filename else ""))
    if not hint:
        raise paths.VaultPathError(
            "sin pista de tipo: pasa `format` o un `filename` con extensión "
            "(consulta `list_formats` para el catálogo)",
            {"formats": list(formats.SUPPORTED_FORMATS)},
        )
    if not formats.is_supported(hint):
        raise paths.VaultPathError(
            f"formato no soportado: {hint!r}", {"formats": list(formats.SUPPORTED_FORMATS)}
        )
    return hint


def _decode(data: str) -> bytes:
    """Document bytes; invalid or oversized base64 ⇒ `VaultPathError`.

    W-08: the size cut is `VALIDATION_ERROR` naming the cap — an input of
    hundreds of MB in context is a malformed call, not a server failure (D39),
    and decoding it would be a self-DoS.
    """
    if len(data) > MAX_BASE64_CHARS:
        raise paths.VaultPathError(
            f"base64 demasiado grande en `data`: {len(data)} chars superan el tope "
            f"{MAX_BASE64_CHARS} (~100 MB decodificados); guarda el documento en el "
            "vault (una raíz de `INDEXER_DIR`) y usa `convert_document`.",
            {"field": "data", "chars": len(data), "limit_chars": MAX_BASE64_CHARS},
        )
    try:
        return base64.b64decode(data, validate=True)
    except (binascii.Error, ValueError) as exc:
        raise paths.VaultPathError(f"base64 inválido en `data`: {exc}", {"field": "data"}) from None
