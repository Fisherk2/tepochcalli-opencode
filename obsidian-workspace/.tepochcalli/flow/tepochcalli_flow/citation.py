"""Citation domain: pure derivation of per-chunk metadata (Phase 1, T4).

Implements user criterion 5 (“precise citations”) and the row Phase 2
freezes in the `search` contract:

* specs/spec-rag-engine.md §Chunking — per chunk `source_path`,
  `heading`, `char_start`/`char_end`, `doc_kind` and `model` are derived; F1: the citation is taken
  from the character offsets and holds exactly
  `text[char_start:char_end] == chunk.text` (verified 51/51 in the T1 spike).
* specs/spec-mcp-server.md §search — frozen shape of the result
  `{text, source_path, heading, char_start, char_end, score}`.

Domain code (hexagonal: the dependency points inward): no I/O, no
network, no models and no indexing-engine or vector-indexer infrastructure
— only primitives (`str`, `int`, `Path`) and `config` (architecture
test, T9). The T5/T6 adapters pass the offsets as plain integers
(`chunk.start.char_offset`, `chunk.end.char_offset`).
"""

from __future__ import annotations

import os
import re
from pathlib import Path
from typing import Final, Literal

from .config import Config

type DocKind = Literal["md", "markdown", "txt", "pdf", "docx", "pptx", "xlsx", "xls"]
"""Closed set of `doc_kind` (spec-rag-engine.md §Sources; D43/D50)."""

SOURCE_OFFSETS_DOC_KINDS: Final[frozenset[DocKind]] = frozenset({"md", "markdown", "txt"})
"""Formats read verbatim: their offsets cite the ORIGINAL (`offsets_ref="source"`)."""

RESOURCES_DIR: Final = "00-resources"
"""Default root of the index and default destination of `add_source` (ADR-010)."""

MAX_HEADING_LENGTH: Final = 200
"""Cap of the `CitedChunk` `heading` (W-09): it crosses the wire in every `search`
result and the adapter trims it when building it — a kilometre-long heading
(an arbitrarily long `#` line) does not fit in the payload budget."""


_FRONTMATTER_DELIMITER: Final = "---"
_ATX_HEADING: Final = re.compile(r"^ {0,3}#{1,6}[ \t]+(\S.*?)[ \t]*$")
_ATX_CLOSING: Final = re.compile(r"[ \t]+#+[ \t]*$")
_FENCE_OPEN: Final = re.compile(r"^ {0,3}(`{3,}|~{3,})")
_FENCE_CLOSE: Final = re.compile(r"^ {0,3}(`{3,}|~{3,})[ \t]*$")
_BACKTICK_RUN: Final = re.compile("`+")

_BOM: Final = "\ufeff"
"""UTF-8 BOM as a character (strict reading preserves it): ignored on line 0."""

_LINE_SEPARATORS: Final = "\n\r\v\f\x1c\x1d\x1e\x85\u2028\u2029"
"""Separators of `str.splitlines()` (CPython): the same set, without deriving semantics."""

_DOC_KIND_BY_SUFFIX: Final[dict[str, DocKind]] = {
    "md": "md",
    "markdown": "markdown",
    "txt": "txt",
    "pdf": "pdf",
    "docx": "docx",
    "pptx": "pptx",
    "xlsx": "xlsx",
    "xls": "xls",
}

OFFSETS_REF_SOURCE: Final = "source"
"""`offsets_ref` of a text-to-text ingested doc: the F1 offsets cite the
ORIGINAL file (md/markdown/txt) — direct slice identity (D50)."""

OFFSETS_REF_EXTRACT: Final = "extract"
"""`offsets_ref` of a binary document extracted by markitdown
(pdf/docx/pptx/xlsx/xls): the offsets cite the extracted text, not the binary
(which is not a citation space) — D50/D54."""


def offsets_ref_for(doc_kind: DocKind) -> str:
    """Coordinate space of the F1 offsets according to `doc_kind` (D50, frozen).

    `"source"` for {md, markdown, txt} —the slice of the original file reproduces
    `text`— and `"extract"` for the rest (pdf/docx/pptx/xlsx/xls), whose offsets
    space is the text markitdown extracted. The decision is frozen here
    and in `ports.CitedChunk.offsets_ref`.
    """
    return OFFSETS_REF_SOURCE if doc_kind in SOURCE_OFFSETS_DOC_KINDS else OFFSETS_REF_EXTRACT


class CitationError(ValueError):
    """Citation domain error: invalid offsets or path (criterion 5, T4)."""


class UnsupportedDocKindError(CitationError):
    """Extension outside the closed `DocKind` set (D43, 8 formats)."""


def normalize_source_path(path: str | Path) -> str:
    """Normalize `path` to **vault-relative** POSIX (ADR-010 §4.2, D41).

    Returns the path as passed —without prefixing `00-resources/` or
    removing it— because with N roots the root-relative would collide between
    homonymous roots. Callers deliver `file_path.relative_to(vault_root)`.
    Guarantees the canonical shape: no `./`, no internal `..` segments (they
    resolve inside the vault), forward slashes and no
    duplicated separators. A `..` with no previous segment to resolve (vault escape) or an
    empty path RAISE `CitationError`: they are not a citation.
    """
    raw = os.fspath(path).replace("\\", "/")
    resolved: list[str] = []
    for segment in raw.split("/"):
        if segment in ("", "."):
            continue
        if segment == "..":
            if not resolved:
                raise CitationError(
                    f"source_path escapa del vault: {raw!r} — se exige una ruta "
                    "relativa al vault sin `..` que salga de su raíz"
                )
            resolved.pop()
            continue
        resolved.append(segment)
    if not resolved:
        raise CitationError(
            f"source_path apunta a la raíz del vault: {raw!r} — se exige un archivo "
            "dentro del vault"
        )
    return "/".join(resolved)


class _HeadingState:
    """Heading-scan state: frontmatter, fence, span and last title."""

    __slots__ = ("heading", "fence", "in_frontmatter", "open_backticks")

    def __init__(self) -> None:
        self.heading: str | None = None
        self.fence: str | None = None
        self.in_frontmatter = False
        self.open_backticks = 0

    def copy(self) -> _HeadingState:
        """Independent copy — the partial line of a query is NOT persisted."""
        clone = _HeadingState()
        clone.heading = self.heading
        clone.fence = self.fence
        clone.in_frontmatter = self.in_frontmatter
        clone.open_backticks = self.open_backticks
        return clone

    def fold(self, line: str, index: int) -> None:
        """Folds a line over the state, with the semantics of the naive sweep (F1, T4).

        `line` may or may not carry its final separator (`str.splitlines()` does not care)
        and `index` is its document position —the index the naive sweep
        obtained with `enumerate`—, needed for the line-0 rules.
        """
        line = line.rstrip(_LINE_SEPARATORS)
        if index == 0:
            line = line.removeprefix(_BOM)
        if self.in_frontmatter:
            self.in_frontmatter = line.strip() != _FRONTMATTER_DELIMITER
            return
        if index == 0 and line.strip() == _FRONTMATTER_DELIMITER:
            self.in_frontmatter = True
            return
        if self.fence is not None:
            if _closes_fence(line, self.fence):
                self.fence = None
            return
        opened_fence = _FENCE_OPEN.match(line)
        if opened_fence is not None:
            self.fence = opened_fence.group(1)
            self.open_backticks = (
                0  # the block killed the paragraph: the unclosed span stays literal.
            )
            return
        if self.open_backticks == 0 and (atx := _ATX_HEADING.match(line)) is not None:
            self.heading = _clean_heading_title(atx.group(1))
            return
        self.open_backticks = _update_code_span(line, self.open_backticks)


class HeadingScanner:
    """Incremental cursor over the lines of a document to cite headings (F1, T4).

    Semantics EXACTLY equivalent to the naive prefix sweep
    (`text[:char_start].splitlines()`) —the T4 edge tests pin it and a
    differential test asserts it offset by offset over difficult separators—,
    but without re-scanning the document per chunk: `chunk_document` shares ONE
    scanner among the chunks of a file —which arrive in order— and only advances
    over new lines. With `max_file_bytes = 100MB` (F5), re-scanning the
    prefix per chunk would be a self-DoS against the Δ<30s budget.

    Scan semantics (identical to the naive sweep, in this order):

    * ATX `#`..`######` with a non-empty title (CommonMark: up to 3 leading
      spaces, space after the hashes, closing sequence `# Title #` removed).
    * Fenced blocks ``` / ~~~ (info string included) do not count.
    * Multi-line inline code spans (backticks) do not count.
    * YAML frontmatter is skipped: `---` delimiters and `#` comments are not
      headings. The BOM (`\ufeff`) of line 0 is ignored before these
      rules —without that cleanup a `\ufeff---` does not open the block and a YAML comment
      would be cited as a heading—.
    * Setext (`===`/`---`) NOT supported — documented limitation: ATX only.
    * No previous heading → `None` (neither `""` nor the file name): the schema
      admits null here and that null is the stored value (spec-mcp-server.md).

    Queries must advance (chunk offsets are monotonic); a
    backwards query restarts the cursor and answers like the naive function.
    """

    def __init__(self, text: str) -> None:
        """Prepare the cursor over `text` without folding any line."""
        self._text = text
        self._lines = text.splitlines(keepends=True)
        self._state = _HeadingState()
        self._next_line = 0
        self._scanned = 0

    def heading_before(self, char_start: int) -> str | None:
        """Last ATX heading preceding `char_start`, advancing the cursor (F1, T4)."""
        if char_start < self._scanned:
            self._state = _HeadingState()
            self._next_line = 0
            self._scanned = 0
        while self._next_line < len(self._lines):
            line = self._lines[self._next_line]
            if self._scanned + len(line) > char_start:
                break
            self._state.fold(line, index=self._next_line)
            self._scanned += len(line)
            self._next_line += 1
        # The partial line reaching `char_start` is folded over a copy: if the
        # next query falls on the same line, it re-folds it completely.
        pending = self._state.copy()
        tail = self._text[self._scanned : char_start]
        for index, line in enumerate(tail.splitlines(), start=self._next_line):
            pending.fold(line, index=index)
        return pending.heading

    def heading_for_chunk(self, char_start: int) -> str | None:
        """Heading of a chunk: includes the ATX that opens `char_start` (cocoindex 1.4.0).

        The 1.4.0 `RecursiveSplitter` starts chunks at the heading line
        (`## Section`): `heading_before` (previous lines only) would cite the
        previous section. When `char_start` falls at the exact start of a line
        (`_scanned == char_start`), that line is folded over a copy without
        advancing the shared cursor; the rest of the semantics is `heading_before`.
        """
        heading = self.heading_before(char_start)
        if self._scanned != char_start or self._next_line >= len(self._lines):
            return heading
        pending = self._state.copy()
        pending.fold(self._lines[self._next_line], index=self._next_line)
        return pending.heading


def heading_before(text: str, char_start: int) -> str | None:
    """Extract the last ATX heading preceding `char_start` (F1, T4).

    One-shot shape: a single query with a disposable cursor. The full
    semantics lives in `HeadingScanner`, which `chunk_document` shares among
    a document's chunks so as not to re-scan the text per chunk.
    """
    return HeadingScanner(text).heading_before(char_start)


def validate_offsets(text: str, char_start: int, char_end: int) -> tuple[int, int]:
    """Validate and returns the character offsets of the citation (F1, §Chunking).

    Requires `0 <= char_start < char_end <= len(text)`; any violation RAISES
    `CitationError` — never trimmed: the citation must be exact.
    """
    if not 0 <= char_start < char_end <= len(text):
        raise CitationError(
            f"Offsets inválidos [{char_start}, {char_end}) sobre texto de {len(text)} "
            "caracteres (exigido: 0 <= char_start < char_end <= len(text))"
        )
    return char_start, char_end


def verify_slice_identity(text: str, char_start: int, char_end: int, chunk_text: str) -> bool:
    """Check the F1 identity `text[char_start:char_end] == chunk_text` (T1: 51/51).

    Returns False —without raising— if the offsets are out of range, so that
    T5/T6 can do a cheap hot `assert` without try/except.
    """
    if not 0 <= char_start < char_end <= len(text):
        return False
    return text[char_start:char_end] == chunk_text


def doc_kind_for(path: str | Path) -> DocKind:
    """Derive `doc_kind` from the path extension, lowercased (§Sources, D43).

    ∈ {md, markdown, txt, pdf, docx, pptx, xlsx, xls}. An unknown or
    missing extension RAISES `UnsupportedDocKindError` — `txt` is never assumed, so that
    the walk fails early on material outside the whitelist.
    """
    suffix = Path(os.fspath(path)).suffix.lower().removeprefix(".")
    kind = _DOC_KIND_BY_SUFFIX.get(suffix)
    if kind is None:
        raise UnsupportedDocKindError(
            f"Extensión desconocida {suffix!r} en {os.fspath(path)!r}; "
            "doc_kind ∈ {md, markdown, txt, pdf, docx, pptx, xlsx, xls}"
        )
    return kind


def model_id(config: Config) -> str:
    """Return the id of the embedder the row stores in `model` (ADR-020, T4).

    No default model (C5.5): the resolved config is the ONLY source of the id.
    """
    return config.embedding.model


def _closes_fence(line: str, fence: str) -> bool:
    """Check whether `line` closes the fenced block: same char, length ≥, no info string."""
    match = _FENCE_CLOSE.match(line)
    return match is not None and match.group(1)[0] == fence[0] and len(match.group(1)) >= len(fence)


def _update_code_span(line: str, open_run: int) -> int:
    """State of the inline code span after `line` (CommonMark: an equal backtick run closes)."""
    for match in _BACKTICK_RUN.finditer(line):
        run_length = len(match.group())
        if open_run == 0:
            open_run = run_length
        elif run_length == open_run:
            open_run = 0
    return open_run


def _clean_heading_title(raw_title: str) -> str:
    """Remove the ATX closing sequence (`## Title ##` → `Title`, CommonMark §ATX)."""
    return _ATX_CLOSING.sub("", raw_title).strip()
