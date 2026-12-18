"""Parsing and chunking with full citation: direct plain text and documents with markitdown.

Serves specs/spec-rag-engine.md §Chunking, §Sources and §Document route (T3):

* `extract_text` — dispatch by extension: `.md`/`.markdown`/`.txt` are read
  directly in strict UTF-8 (BOM included, the SAME decoder as the
  write path of `app.index_file`); `pdf/docx/pptx/xlsx/xls` are extracted
  with **markitdown in-process** (D48/D53). In all cases the returned string
  is the reference text over which the F1 offsets are measured:
  **for a binary, `char_start`/`char_end` refer to the extracted text,
  never to the binary** (`offsets_ref="extract"`, D50).
* `chunk_document` — `RecursiveSplitter` with the canonical budget
  **`chunk_size=1536`, `chunk_overlap=192` in BYTES** (F4/D11: the splitter
  measures bytes, not chars) and returns chunk records carrying the DERIVED
  citation with `citation.py` — `normalize_source_path`, `doc_kind_for`,
  `validate_offsets`, `verify_slice_identity`, `heading_before` and `model_id`
  are REUSED, not reimplemented. **Bounded D54 (F3.1 beta.17):** the
  heading is derived with the real `HeadingScanner` over the extract in ALL
  kinds — there is a heading only where the extract carries ATX (Office emits `#`;
  the extracted PDF carries none ⇒ honest `None`). Inventing headings by line
  heuristics is forbidden: an invented heading would be a false citation.

**Anchoring to the installed source (R3):** `markitdown==0.1.10`.
`markitdown/_markitdown.py:322` declares
`MarkItDown.convert(source: str | requests.Response | Path | BinaryIO, *,
stream_info=None, **kwargs) -> DocumentConverterResult`; the text lives in
`DocumentConverterResult.markdown` (`markitdown/_base_converter.py`). Extractor
failures are subclasses of `MarkItDownException`
(`markitdown/_exceptions.py`: `FileConversionException`,
`UnsupportedFormatException`, `MissingDependencyException`).

**Change detection (D58, T5):** `extract_text`, `chunk_document` and
`_to_document_chunk` (the helper that derives the chunk citation, in this
infrastructure layer) are decorated with **`@coco.fn` without `memo=True`**. In the pin
`cocoindex==1.0.25`, `_compute_logic_fingerprint`
(`cocoindex/_internal/function.py:660-710`) hashes the canonical AST of the
function and each call adds that fingerprint to the caller's context
(`function.py:845`), which the `index_file` memo aggregates (`function.py:950`).
Without the decorator, editing the parser does **not invalidate** the memo and the index stays
silently stale. `citation.py` stays as pure domain (no
`cocoindex`, architecture test): that is why the tracked helper is
`_to_document_chunk`, not the `citation` functions.

Like `citation`/`config`, this module only brings citation-domain primitives
plus the cocoindex splitter: the walk infrastructure lives in `source.py`.
"""

from __future__ import annotations

from dataclasses import dataclass
from pathlib import Path
from typing import Final

import cocoindex as coco
from cocoindex.ops.text import RecursiveSplitter
from cocoindex.resources.chunk import Chunk
from markitdown import MarkItDown, MarkItDownException, PdfLimits, ResourceLimitExceeded

from .citation import (
    SOURCE_OFFSETS_DOC_KINDS,
    CitationError,
    DocKind,
    HeadingScanner,
    doc_kind_for,
    model_id,
    normalize_source_path,
    validate_offsets,
    verify_slice_identity,
)
from .config import ChunkingConfig, Config, ExtractionConfig

SPLITTER: Final = RecursiveSplitter()
"""Single splitter instance: stateless, safe between documents (§Chunking)."""

PDF_MAX_CHARS_PER_PAGE: Final = 100_000
"""Internal per-page quota of markitdown 0.1.10 — NOT configurable (`[extraction]`)."""


def _pdf_limits(extraction: ExtractionConfig) -> PdfLimits:
    """Effective `PdfLimits`: `max_input_bytes` FOLLOWS the configured `max_file_bytes`.

    So the pin's input guard (128 MiB factory) never binds below
    a cap raised by the user in `[extraction]`. The remaining quotas come
    from the same section; `max_chars_per_page` stays at its internal constant.
    """
    return PdfLimits(
        max_input_bytes=extraction.max_file_bytes,
        max_chars_per_page=PDF_MAX_CHARS_PER_PAGE,
        max_total_chars=extraction.max_total_chars,
        max_output_chars=extraction.max_output_chars,
    )


_PDF_LIMITS: Final = _pdf_limits(ExtractionConfig())
"""Default engine quotas (no `[extraction]` in the TOML)."""

_SPLITTER_LANGUAGE: Final[dict[DocKind, str]] = {
    "md": "markdown",
    "markdown": "markdown",
    "txt": "plain",
    "pdf": "markdown",
    "docx": "markdown",
    "pptx": "markdown",
    "xlsx": "markdown",
    "xls": "markdown",
}
"""Separators by `doc_kind` — ATX heading/paragraph/sentence/word (§Chunking, F4).

For binaries, those of markdown: markitdown returns text/markdown (an
`.xlsx` comes out as a markdown table), so its structure splits the same way.
"""


class ExtractionError(Exception):
    """markitdown could not extract text from a document (T3, D48/OM-11).

    `detail` is the human explanation `source.classify_file` copies to the
    `SkippedSource` and the refresh log shows; the typed reason is
    `source.SkipReason.EXTRACTION_FAILED`. A document with no text is NEVER
    indexed as an empty row: it raises before chunking.
    """

    def __init__(
        self,
        detail: str,
        *,
        limit_kind: str | None = None,
        limit_chars: int | None = None,
    ) -> None:
        """`detail` distinguishes “corrupt/encrypted” from “no text layer”.

        `limit_kind`/`limit_chars` only when a `PdfLimits` quota bound: closed
        quota token and its effective value (feedback of `files[]`/convert).
        """
        super().__init__(f"extraction_failed: {detail}")
        self.detail = detail
        self.limit_kind = limit_kind
        self.limit_chars = limit_chars


@dataclass(frozen=True)
class DocumentChunk:
    """In-memory chunk with its full citation — the T6 row schema without `vector`/`id`."""

    source_path: str
    """Vault-relative POSIX path (non-null, nesting intact; D41)."""

    doc_kind: DocKind
    """`md|markdown|txt|pdf|docx|pptx|xlsx|xls` (non-null; D43)."""

    heading: str | None
    """Last previous ATX heading in plain text; `None` with no parent or in binaries (D13/D54)."""

    char_start: int
    """Start character offset within the extracted text (non-null; F1 identity)."""

    char_end: int
    """End character offset, exclusive (non-null): the document slice reproduces `text` (F1)."""

    text: str
    """Exact chunk content — identical to the slice the offsets declare (F1)."""

    model: str
    """Embedder that will vectorize the chunk — mixed-index detection (ADR-006)."""


def _limit_for_message(message: str, extraction: ExtractionConfig) -> tuple[str | None, int | None]:
    """Map the REAL literal of the pin (`_pdf_limits.py` 0.1.10) to `(kind, effective value)`.

    Closed literals from the installed package, with no invented substring: each
    `ResourceLimitExceeded` message names exactly one quota.
    """
    if "PDF total character limit exceeded" in message:
        return "pdf_total_chars", extraction.max_total_chars
    if "PDF output character limit exceeded" in message:
        return "pdf_output_chars", extraction.max_output_chars
    if "PDF per-page character limit exceeded" in message:
        return "pdf_per_page_chars", PDF_MAX_CHARS_PER_PAGE
    if "PDF input byte limit exceeded" in message:
        return "pdf_input_bytes", extraction.max_file_bytes
    return None, None


@coco.fn
def extract_text(file_path: Path, *, extraction: ExtractionConfig | None = None) -> str:
    """Extract the text of a file according to its extension (§Sources, §Document route).

    **Tracked (`@coco.fn`, D58):** its logic enters the fingerprint of the
    memoized `index_file`; editing the parser invalidates the index. Calling it
    async from a component with `extract_text.as_async(...)` runs it in a
    thread (`SyncFunction.as_async`, `cocoindex/_internal/function.py:952-954`),
    without blocking the engine event loop.

    `.md`, `.markdown` and `.txt` are read as UTF-8 without transformation
    (strict decoder, BOM included: the SAME one as the write path of
    `app.index_file`). The rest (`pdf/docx/pptx/xlsx/xls`) goes through markitdown
    in-process. In ALL cases the returned string is the reference text
    over which `chunk_document` measures the F1 offsets — for a binary those
    offsets refer to the **extracted text**, never to the binary (D50).

    An extractor failure (corrupt, encrypted, unsupported) or a document
    **with no text layer** (empty extraction or whitespace only) raises
    `ExtractionError`; the raw binary is never returned and an empty document is never
    indexed (OM-11). Extensions outside the whitelist are rejected by
    `citation.doc_kind_for`.
    """
    kind = doc_kind_for(file_path)
    if kind in SOURCE_OFFSETS_DOC_KINDS:
        return file_path.read_text(encoding="utf-8")
    return _extract_markdown(file_path, ExtractionConfig() if extraction is None else extraction)


def _extract_markdown(file_path: Path, extraction: ExtractionConfig) -> str:
    """Extract a binary document with markitdown and validates it has text.

    Installed source `markitdown==0.1.10`: `MarkItDown(pdf_limits=...).convert(path).markdown`
    (see module docstring). Extractor failures translate to
    `ExtractionError`; an empty or whitespace-only extract does too — it is the
    typical case of a scanned PDF without OCR (out of v1 scope) and must never
    produce an empty row.
    """
    try:
        markdown = MarkItDown(pdf_limits=_pdf_limits(extraction)).convert(file_path).markdown
    except ResourceLimitExceeded as exc:
        limit_kind, limit_chars = _limit_for_message(str(exc), extraction)
        raise ExtractionError(
            f"límite de extracción PDF superado: {exc}",
            limit_kind=limit_kind,
            limit_chars=limit_chars,
        ) from exc
    except MarkItDownException as exc:
        raise ExtractionError(f"documento corrupto, cifrado o no soportado: {exc}") from exc
    except OSError as exc:
        raise ExtractionError(f"no se pudo leer el documento: {exc}") from exc
    if not markdown.strip():
        raise ExtractionError(
            "sin capa de texto (posible documento escaneado; OCR no soportado) — "
            "no se indexa un documento vacío"
        )
    return markdown


@coco.fn
def chunk_document(
    text: str,
    source_path: str,
    *,
    config: Config | None = None,
) -> list[DocumentChunk]:
    r"""Partitions `text` and returns chunks with the derived citation (§Chunking).

    **Tracked (`@coco.fn`, D58):** changing the chunking or citation logic
    invalidates the `index_file` memo; without the decorator the index would stay
    silently stale.

    The budget comes from `config.ChunkingConfig` —default 1536/192 in
    **BYTES** (D11)—, `source_path` is normalized with the citation domain and each
    chunk validates its offsets (`validate_offsets`) and its F1 identity
    (`verify_slice_identity`), raising `CitationError` if the splitter
    returned a range that does not reproduce its own text. Empty text → `[]`.

    For a binary document, `text` is the markitdown extract and
    `char_start`/`char_end` are measured over THIS string (never over the
    binary); its `heading` is derived by the scanner over the extract (F3.1): there is
    a heading only where the extract carries real ATX — in an extracted PDF there is
    none (measured 0) and it stays `None`.

    Example:
        >>> text = "# Title\n\nprose."
        >>> chunks = chunk_document(text, "sub/note.md")
        >>> chunks[0].source_path, chunks[0].doc_kind
        ('sub/note.md', 'md')

    """
    if not text:
        return []
    kind = doc_kind_for(source_path)
    chunking = ChunkingConfig() if config is None else config.chunking
    canonical_path = normalize_source_path(source_path)
    chunks = SPLITTER.split(
        text,
        chunk_size=chunking.max_chunk_size,
        chunk_overlap=chunking.overlap,
        language=_SPLITTER_LANGUAGE[kind],
    )
    scanner = HeadingScanner(text)  # shared cursor: chunks arrive in order
    model = "" if config is None else model_id(config)  # no config: no id to invent
    return [
        _to_document_chunk(text, chunk, canonical_path, kind, model, scanner) for chunk in chunks
    ]


@coco.fn
def _to_document_chunk(
    text: str,
    chunk: Chunk,
    canonical_path: str,
    kind: DocKind,
    model: str,
    scanner: HeadingScanner,
) -> DocumentChunk:
    """Derive the citation of a splitter `Chunk` reusing the citation domain (F1).

    It is the citation helper of the infrastructure layer: decorating it with `@coco.fn`
    (without `memo`) puts the derivation of `heading`, offsets and
    F1 validation into the fingerprint. The pure `citation` functions are not decorated because the
    architecture test forbids `cocoindex` in the domain (ADR-005).
    """
    char_start, char_end = validate_offsets(text, chunk.start.char_offset, chunk.end.char_offset)
    if not verify_slice_identity(text, char_start, char_end, chunk.text):
        raise CitationError(
            f"Offsets [{char_start}, {char_end}) no reproducen el chunk de {canonical_path} "
            "— identidad F1 rota (ver spec-rag-engine §Chunking)"
        )
    # F3.1 (bounded D54): the scanner rules in all kinds — last previous ATX,
    # or the ATX that opens the chunk if `char_start` falls on its line
    # (cocoindex 1.4.0); with no ATX in the extract there is no heading.
    derived_heading = scanner.heading_for_chunk(char_start)
    return DocumentChunk(
        source_path=canonical_path,
        doc_kind=kind,
        heading=derived_heading,
        char_start=char_start,
        char_end=char_end,
        text=chunk.text,
        model=model,
    )
