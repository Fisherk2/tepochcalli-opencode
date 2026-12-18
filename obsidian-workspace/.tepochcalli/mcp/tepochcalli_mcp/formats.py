"""Converter format catalog (D55/D39) — pure DATA, no `markitdown`.

Verified against `markitdown==0.1.9` with the extras `[pdf,docx,pptx,xlsx,xls]`
(not estimated: specs/spec-markitdown.md §Catalog binds each extension to a
real conversion in the T11 contract tests). The module does NOT import the
converter — the catalog is data, not a call to the extractor, and the
architecture test forbids the domain from reaching `markitdown`.

Outside the v1 catalog, with a reason: `.doc`/`.ppt` (markitdown 0.1.9 has no
legacy converter), `.zip`/`.epub`/`.ipynb`/`.xml`/`.jpg` (multiply the
untrusted-input decoding surface with no OCR) and `.msg`
(depends on `olefile`, which leaves with the extras diet).
"""

from __future__ import annotations

from typing import Final

SUPPORTED_FORMATS: Final[tuple[str, ...]] = (
    ".pdf",
    ".docx",
    ".pptx",
    ".xlsx",
    ".xls",
    ".html",
    ".htm",
    ".csv",
    ".txt",
    ".md",
    ".markdown",
    ".json",
    ".jsonl",
)
"""The 13 extensions of contract §5.5, in the order `list_formats` publishes them."""

NOTES: Final = (
    "Sin OCR: un PDF escaneado no tiene capa de texto y no se convierte. "
    "Fuera del catálogo: `.doc`/`.ppt`, porque markitdown 0.1.9 no trae "
    "convertidor legacy para esos binarios."
)
"""The wire note (H1): the catalog is honest about what the installation does NOT do."""


class UnsupportedFormatError(ValueError):
    """Extension with no converter in `markitdown`: the edge answers `VALIDATION_ERROR`.

    Infrastructure (`convert.py`) translates markitdown's `UnsupportedFormatException`
    here: `tools/` cannot import the library (architecture test),
    so the seam returns a domain type — same pattern as the `E_*` dialect
    of `embedder`.
    """


def normalize_suffix(suffix: str) -> str:
    """`pdf`/`PDF` ⇒ `.pdf`: lowercase and the dot prepended (shared rule D39).

    It is the normalization the catalog and the converter handlers compare
    — the catalog is the only site of the “lowercase + dot” rule.
    """
    normalized = suffix.strip().lower()
    return normalized if not normalized or normalized.startswith(".") else f".{normalized}"


def is_supported(suffix: str) -> bool:
    """Is the extension (`.pdf`, `pdf` or `PDF`) in the catalog? Normalizes before looking."""
    return normalize_suffix(suffix) in SUPPORTED_FORMATS
