"""Tests of the citation domain (Phase 1, T4) — written red before the module.

Sources of truth:

* specs/spec-rag-engine.md §Chunking — per-chunk derived fields and F1:
`text[char_start:char_end] == chunk.text` over character offsets.
* specs/spec-mcp-server.md §search — frozen shape of the result
`{text, source_path, heading, char_start, char_end, score}`.
* tasks/todo.md → T4 (AC): POSIX `source_path` with `00-resources/` prefix,
`heading` = last parent heading, verifiable offsets, `doc_kind` ∈
{md, markdown, txt, pdf}, `model` = configured embedder, 100% coverage.
"""

from __future__ import annotations

from pathlib import Path

import pytest
from tepochcalli_flow import citation
from tepochcalli_flow import config as flow_config


def test_source_path_is_vault_relative_and_preserves_free_nesting() -> None:
    """The citation is POSIX, vault-relative: it prefixes nor strips any root (ADR-010 D41)."""
    assert citation.normalize_source_path("lit/pediatría/ruiz2024.md") == (
        "lit/pediatría/ruiz2024.md"
    )
    assert citation.normalize_source_path(Path("a/b/c/d.txt")) == "a/b/c/d.txt"


def test_source_path_keeps_existing_prefix_unchanged() -> None:
    """An already vault-relative path is returned as-is (spec-mcp-server §search)."""
    assert (
        citation.normalize_source_path("00-resources/lit-pediatría/ruiz2024.pdf")
        == "00-resources/lit-pediatría/ruiz2024.pdf"
    )


def test_source_path_drops_dot_segments_and_resolves_internal_parents() -> None:
    """`./` is removed and `..` resolved inside the vault, prefixing nothing."""
    assert citation.normalize_source_path("./lit/a.md") == "lit/a.md"
    assert citation.normalize_source_path("lit/tema/../a.md") == "lit/a.md"
    assert citation.normalize_source_path("00-resources/../a.md") == "a.md"


def test_source_path_rejects_a_parent_segment_that_escapes_the_vault() -> None:
    """`..` with no previous segment to resolve escapes the vault ⇒ `CitationError` (D41)."""
    for escaping in ("../a.md", "../../a.md", "lit/../../a.md"):
        with pytest.raises(citation.CitationError, match="escapes the vault"):
            citation.normalize_source_path(escaping)


def test_source_path_converts_backslashes_to_posix() -> None:
    r"""Input with `\` (Windows) → forward POSIX separators."""
    assert citation.normalize_source_path("lit\\a.md") == "lit/a.md"
    assert citation.normalize_source_path("00-resources\\lit\\a.md") == "00-resources/lit/a.md"


def test_source_path_collapses_duplicate_separators() -> None:
    """Repeated separators produce no empty segments in the output."""
    assert citation.normalize_source_path("00-resources//lit///a.md") == "00-resources/lit/a.md"


def test_source_path_rejects_an_empty_citation() -> None:
    """Empty (`` | `.` | `./` | `/`) is not a citation: `CitationError`."""
    for empty in ("", ".", "./", "/"):
        with pytest.raises(citation.CitationError):
            citation.normalize_source_path(empty)


def test_heading_returns_last_parent_before_offset() -> None:
    """The returned heading is the last (deepest) one preceding `char_start`."""
    text = "# Introducción\n\n## Sección dos\n\nContenido del chunk.\n"
    char_start = text.index("Contenido")

    assert citation.heading_before(text, char_start) == "Sección dos"


def test_heading_is_none_without_preceding_heading() -> None:
    """With no preceding heading → `None` (neither `""` nor the file name; F1/T4)."""
    text = "Solo prosa.\n\nMás prosa.\n"

    assert citation.heading_before(text, len(text)) is None


def test_heading_ignores_hash_lines_inside_backtick_fence() -> None:
    """``` with info string: the `#` inside the fenced block does not count (§Chunking)."""
    text = "# Real\n\n```python\n# comentario de código\n```\n\nDespués del bloque.\n"
    char_start = text.index("Después")

    assert citation.heading_before(text, char_start) == "Real"


def test_heading_ignores_hash_lines_inside_tilde_fence() -> None:
    """`~~~` block (closed with more tildes): no `#` inside it counts."""
    text = "~~~\n# falso\n~~~~\nCuerpo sin heading.\n"
    char_start = text.index("Cuerpo")

    assert citation.heading_before(text, char_start) is None


def test_heading_ignores_hash_inside_inline_code_span() -> None:
    """`#` inside an inline code span on the same line is not a heading."""
    text = "Párrafo con `# no es heading` y cierre del span.\n\nContenido.\n"
    char_start = text.index("Contenido")

    assert citation.heading_before(text, char_start) is None


def test_heading_ignores_span_opened_on_a_previous_line() -> None:
    """Multi-line span: the `#` on the inner line stays inside the span (CommonMark)."""
    text = "# Título real\n\nPárrafo con `código\n# dentro del span\nsigue aquí`.\n\nCierre.\n"
    char_start = text.index("Cierre")

    assert citation.heading_before(text, char_start) == "Título real"


def test_heading_after_char_start_never_affects_the_result() -> None:
    """A `#` after `char_start` cannot alter the citation (spec-mcp-server §search)."""
    text = "Contenido citado primero.\n\n# Posterior\n\nMás contenido.\n"
    char_start = text.index("Contenido")

    assert citation.heading_before(text, char_start) is None


def test_heading_skips_yaml_frontmatter_including_hash_comments() -> None:
    """YAML frontmatter: `---` delimiters and `#` comments are not headings."""
    text = "---\n# comentario YAML\ntitle: Nota\n---\n\n# Real\n\nCuerpo.\n"
    char_start = text.index("Cuerpo")

    assert citation.heading_before(text, char_start) == "Real"


def test_heading_does_not_half_support_setext() -> None:
    """Setext (`===`/`---`) unsupported — documented limitation: ATX only."""
    setext_equal = "Título setext\n=============\n\nContenido.\n"
    setext_dash = "Título setext\n------------\n\nContenido.\n"

    assert citation.heading_before(setext_equal, setext_equal.index("Contenido")) is None
    assert citation.heading_before(setext_dash, setext_dash.index("Contenido")) is None


def test_heading_strips_atx_closing_sequence() -> None:
    """`## Título ##` → `Título`: the closing sequence is not part of the title."""
    text = "## Título ##\n\nContenido.\n"

    assert citation.heading_before(text, text.index("Contenido")) == "Título"


def test_heading_ignores_a_hash_after_a_mismatched_backtick_run_inside_an_open_span() -> None:
    """Open inline span: a backtick run of ANOTHER length does not close it (CommonMark).

    `_update_code_span` documents that only a run of the SAME length closes the
    span. Here the first line opens a span with one backtick and inside carries a
    run of two (`` `` ``) plus a `#` —which does not close it either—, so the
    next line, starting with `#`, stays INSIDE the span and is not a
    heading: `heading_before` ignores it. If any backtick closed the
    span, `# falso dentro del span` would be cited as a parent heading.

    The positive control goes in the same arc: with a run of the SAME length
    closing the span, a later `#` is cited again — the scanner does not
    get stuck.
    """
    text = "`a ``b`` # no-es-heading\n# falso dentro del span\nsigue el span\n`\n\nCuerpo real.\n"
    mismo_run_cierra = "`a ``b`` c`\n\n# Real después\n\nCuerpo real.\n"

    assert citation.heading_before(text, text.index("Cuerpo real")) is None
    assert (
        citation.heading_before(mismo_run_cierra, mismo_run_cierra.index("Cuerpo real"))
        == "Real después"
    )


def test_heading_for_chunk_includes_the_atx_line_that_opens_char_start() -> None:
    """A chunk opening at `## X` cites `X`; `heading_before` still returns the previous one."""
    text = "# Raíz\n\n## Sección X\n\nProsa.\n"
    scanner = citation.HeadingScanner(text)
    start = text.index("## Sección X")

    assert scanner.heading_for_chunk(start) == "Sección X"
    assert scanner.heading_before(start) == "Raíz"


def test_heading_for_chunk_mid_prose_keeps_the_previous_heading() -> None:
    """A chunk opening mid-prose keeps the last previous heading."""
    text = "# Raíz\n\n## Sección X\n\nProsa del cuerpo.\n"
    scanner = citation.HeadingScanner(text)

    assert scanner.heading_for_chunk(text.index("Prosa")) == "Sección X"


def test_heading_for_chunk_respects_fence_frontmatter_and_bom() -> None:
    """The ATX opening the chunk folds with the same rules as `heading_before`."""
    fenced = "## Real\n\n```\n## Falso\n```\n\nCuerpo.\n"
    assert citation.HeadingScanner(fenced).heading_for_chunk(fenced.index("## Falso")) == "Real"
    frontmatter = "---\n# comentario YAML\n---\n## Real\n\nCuerpo.\n"
    assert (
        citation.HeadingScanner(frontmatter).heading_for_chunk(frontmatter.index("# comentario"))
        is None
    )
    bom = "\ufeff## Con BOM\n\nCuerpo.\n"
    assert citation.HeadingScanner(bom).heading_for_chunk(0) == "Con BOM"


def test_heading_scanner_shared_cursor_sequential_and_backward_reset() -> None:
    """G14: shared cursor: the opening ATX does not consume; going backwards resets."""
    text = "# A\n\n## B\n\nprosa1\n\n## C\n\nprosa2\n"
    scanner = citation.HeadingScanner(text)
    start_b = text.index("## B")
    mid_prosa_b = text.index("prosa1")
    start_c = text.index("## C")

    assert scanner.heading_for_chunk(start_b) == "B"
    assert scanner.heading_before(start_b) == "A", "the opening ATX does not advance the cursor"
    assert scanner.heading_for_chunk(start_b) == "B", "repeating the query still cites B"
    assert scanner.heading_for_chunk(mid_prosa_b) == "B"
    assert scanner.heading_for_chunk(start_c) == "C"
    assert scanner.heading_before(start_b) == "A", "a backwards query resets the cursor"


@pytest.mark.parametrize(
    ("doc_kind", "expected"),
    [
        ("md", "source"),
        ("markdown", "source"),
        ("txt", "source"),
        ("pdf", "extract"),
        ("docx", "extract"),
        ("pptx", "extract"),
        ("xlsx", "extract"),
        ("xls", "extract"),
    ],
)
def test_offsets_ref_for_pins_the_t7_coordinate_space(
    doc_kind: citation.DocKind, expected: str
) -> None:
    """Frozen T7/D50 decision: `source` for plain text; `extract` for binaries."""
    assert citation.offsets_ref_for(doc_kind) == expected


def test_citation_offsets_are_character_level_for_multibyte_text() -> None:
    """F1 offsets are CHAR-level (Python): multibyte does not shift the slice.

    `'😀 ñ 日'` —3 characters— measures offsets per CHARACTER, never per UTF-8
    byte (which would give 10). The char slice reproduces the exact chunk.
    """
    text = "\U0001f600 ñ 日fragmento multibyte"
    char_start = text.index("fragmento")
    char_end = char_start + len("fragmento multibyte")

    assert citation.verify_slice_identity(text, char_start, char_end, "fragmento multibyte")
    assert text[char_start:char_end] == "fragmento multibyte"
    # The byte-index length cannot be the offset: explicit char-level.
    assert char_start != len(text.encode("utf-8"))


def test_validate_offsets_returns_the_exact_slice_bounds() -> None:
    """Valid bounds are returned as-is: `0 <= start < end <= len(text)`."""
    text = "hola mundo"

    assert citation.validate_offsets(text, 0, len(text)) == (0, len(text))
    assert citation.validate_offsets(text, 6, 10) == (6, 10)


def test_validate_offsets_rejects_end_beyond_text_length() -> None:
    """`char_end > len(text)` is rejected: the citation never overshoots the text (F1)."""
    text = "hola mundo"

    with pytest.raises(citation.CitationError, match="Invalid offsets"):
        citation.validate_offsets(text, 0, len(text) + 1)


@pytest.mark.parametrize(
    ("char_start", "char_end"),
    [(-1, 5), (5, 5), (7, 3)],
)
def test_validate_offsets_rejects_bad_ranges(char_start: int, char_end: int) -> None:
    """Negative, empty (`start == end`) or inverted → `CitationError`."""
    with pytest.raises(citation.CitationError):
        citation.validate_offsets("hola mundo", char_start, char_end)


def test_verify_slice_identity_holds_for_real_chunk_text() -> None:
    """F1 identity: `text[char_start:char_end] == chunk_text` → True."""
    text = "# Título\n\nfragmento exacto del chunk.\n"
    char_start = text.index("fragmento")
    char_end = char_start + len("fragmento exacto del chunk.")

    assert citation.verify_slice_identity(text, char_start, char_end, "fragmento exacto del chunk.")


def test_verify_slice_identity_is_false_on_mismatch() -> None:
    """Chunk text not matching the slice → False, never a partial True."""
    text = "contenido real"

    assert not citation.verify_slice_identity(text, 0, 5, "otro texto")


def test_verify_slice_identity_is_false_on_out_of_bounds_offsets() -> None:
    """Out-of-range offsets → False with no raise, for a cheap assert in T5/T6."""
    text = "contenido real"

    assert not citation.verify_slice_identity(text, 0, len(text) + 1, "contenido real")


@pytest.mark.parametrize(
    ("filename", "expected"),
    [
        ("nota.md", "md"),
        ("nota.markdown", "markdown"),
        ("nota.txt", "txt"),
        ("paper.pdf", "pdf"),
        ("informe.docx", "docx"),
        ("presentacion.pptx", "pptx"),
        ("hoja.xlsx", "xlsx"),
        ("viejo.xls", "xls"),
        ("NOTA.MD", "md"),
    ],
)
def test_doc_kind_from_extension(filename: str, expected: citation.DocKind) -> None:
    """`doc_kind` ∈ the 8 supported extensions, lowercase, derived from the extension."""
    assert citation.doc_kind_for(filename) == expected


def test_doc_kind_raises_on_unknown_extension() -> None:
    """Unknown extension → `UnsupportedDocKindError`; `txt` is never assumed."""
    with pytest.raises(
        citation.UnsupportedDocKindError, match="md, markdown, txt, pdf, docx, pptx, xlsx, xls"
    ):
        citation.doc_kind_for("pagina.html")


def test_doc_kind_raises_when_extension_is_missing() -> None:
    """No extension is also a typed error and hangs from `CitationError` (CODE_STYLE)."""
    with pytest.raises(citation.CitationError):
        citation.doc_kind_for("sin-extension")


def test_model_id_requires_the_resolved_config() -> None:
    """C5.5: with no default model, `model_id` requires the config (TypeError without it)."""
    with pytest.raises(TypeError):
        citation.model_id()  # type: ignore[call-arg]


def test_citation_module_has_no_hardcoded_model() -> None:
    """`citation.py` rewrites no model id: it only reads the config."""
    assert citation.__file__ is not None
    module_source = Path(citation.__file__).read_text(encoding="utf-8")

    assert "DEFAULT_EMBEDDING_MODEL" not in module_source
    assert "paraphrase-multilingual" not in module_source


def test_model_id_uses_the_resolved_config_model() -> None:
    """With a resolved config, `model` stores the configured embedder's real id (ADR-006)."""
    cfg = flow_config.Config(
        models_dir=Path("/tmp/modelos"),
        embedding=flow_config.EmbeddingConfig(model="otro-embedder"),
    )

    assert citation.model_id(cfg) == "otro-embedder"


# --- W-09 (5-axis review): heading capped when building the CitedChunk ------------------


def test_cited_chunk_heading_is_truncated_to_two_hundred_chars() -> None:
    """W-09: a 300-char heading is delivered truncated to 200 in the `CitedChunk`.

    The heading crosses the wire in every `search` result: uncapped, a
    kilometric heading (a 50k-char `#`) inflates the payload outside the
    budget (criterion 4). Single-homed constant in `citation`.
    """
    from tepochcalli_flow.adapters import lancedb_reader

    rows: list[dict[str, object]] = [
        {
            "text": "cuerpo",
            "source_path": "00-resources/a.md",
            "heading": "H" * 300,
            "char_start": 0,
            "char_end": 6,
            "score": 1.0,
            "doc_kind": "md",
            "_relevance_score": 1.0,
        }
    ]
    (chunk,) = lancedb_reader._to_cited_chunks(rows)
    assert chunk.heading is not None and len(chunk.heading) == 200, "truncated to the cap"
    assert str(citation.MAX_HEADING_LENGTH) == "200"
