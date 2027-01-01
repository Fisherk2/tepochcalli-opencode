"""Tests of Markdown/TXT sources and parsing (Phase 1, T5) — written red before the modules.

Sources of truth:

* specs/spec-rag-engine.md §Sources — whitelist `.md/.markdown/.txt/.pdf`,
dot-segment and `.git/**` exclusions, F3 (include patterns alone do NOT exclude dot-dirs) and F5
(`localfs` with no size limit nor hook:
>100MB / broken symlink / unreadable → `skipped` with a reason, without aborting the delta).
* specs/spec-rag-engine.md §Chunking — `RecursiveSplitter` with
`chunk_size=1536`, `chunk_overlap=192` in BYTES (D11); per-chunk metadata:
`source_path`, `heading` (nullable, D13), `char_start`/`char_end`, non-null `doc_kind`
and `model`; F1 identity `text[char_start:char_end] == chunk.text`.
* tasks/todo.md → T5 (AC): free-nesting fixture with 2 indexed and 1
excluded; typed skips without aborting the pass.
"""

from __future__ import annotations

import itertools
import os
from collections.abc import Iterable
from pathlib import Path

import pytest
from cocoindex.resources.file import PatternFilePathMatcher
from tepochcalli_flow import citation, parsers, source
from tepochcalli_flow import config as flow_config

FIXTURE_VAULT = Path(__file__).parents[1] / "fixtures" / "vault_markdown"

BOM = "\ufeff"
"""UTF-8 BOM as a character: the strict reading keeps it (F1 contract, see Findings 1/2)."""

# --- walk: T5 golden fixture ------------------------------------------------


def _entries(items: Iterable[source.WalkItem]) -> list[source.SourceEntry]:
    """Filter the indexable elements of a walk pass."""
    return [item for item in items if isinstance(item, source.SourceEntry)]


def _skips(items: Iterable[source.WalkItem]) -> list[source.SkippedSource]:
    """Filter the discarded elements of a walk pass."""
    return [item for item in items if isinstance(item, source.SkippedSource)]


def test_walk_sources_returns_two_indexable_files_with_canonical_source_paths() -> None:
    """The fixture produces exactly 2 entries, with a prefixed POSIX `source_path` (AC)."""
    items = source.walk_sources(FIXTURE_VAULT)

    assert {entry.source_path for entry in _entries(items)} == {
        "00-resources/nota.md",
        "00-resources/sub/carpeta/anidada.md",
    }
    assert _skips(items) == []


def test_walk_sources_excludes_dot_directories_f3() -> None:
    """`.oculto/ignorar.md` never appears: dot-segments demand excluded_patterns (F3)."""
    items = source.walk_sources(FIXTURE_VAULT)

    assert all(".oculto" not in entry.source_path for entry in _entries(items))


def test_walk_sources_excludes_non_whitelisted_extensions() -> None:
    """`blob.bin` stays outside the whitelist without aborting the pass (§Sources)."""
    items = source.walk_sources(FIXTURE_VAULT)

    assert all(entry.doc_kind != "bin" for entry in _entries(items))
    assert all("blob" not in entry.source_path for entry in _entries(items))


def test_include_patterns_alone_would_index_dot_paths_proving_excludes_are_mandatory_f3() -> None:
    """F3 control: with ONLY include patterns the real globset does match `.oculto/ignorar.md`.

    This test would fail if `excluded_patterns=["**/.*", "**/.git/**"]` stopped
    applying: with the include-only matcher the hidden file gets indexed.
    """
    include_only = PatternFilePathMatcher(included_patterns=list(source.WHITELIST_PATTERNS))

    with_excludes = source.walk_sources(FIXTURE_VAULT)
    without_excludes = source.walk_sources(FIXTURE_VAULT, path_matcher=include_only)

    assert all(
        not entry.source_path.endswith(".oculto/ignorar.md") for entry in _entries(with_excludes)
    )
    assert any(
        entry.source_path == "00-resources/.oculto/ignorar.md"
        for entry in _entries(without_excludes)
    )


def test_default_matcher_rejects_dot_paths_at_file_and_dir_level() -> None:
    """The default matcher rejects `.oculto/`, `.git/` and `.oculto-secreto.md`.

    Negation runs at globset time, at file and directory level.
    """
    matcher = source.build_path_matcher()

    assert not matcher.is_dir_included(Path(".oculto"))
    assert not matcher.is_dir_included(Path(".git"))
    assert not matcher.is_file_included(Path(".oculto/ignorar.md"))
    assert not matcher.is_file_included(Path(".oculto-secreto.md"))
    assert not matcher.is_file_included(Path(".git/config.md"))
    assert matcher.is_dir_included(Path("sub"))
    assert matcher.is_file_included(Path("sub/carpeta/anidada.md"))


def test_walk_sources_raises_when_resource_root_is_missing() -> None:
    """A vault with no `00-resources/` is a broken installation: loud failure, not a.

    silent empty.
    """
    with pytest.raises(FileNotFoundError, match="00-resources"):
        source.walk_sources(Path("/definitely/not/a/vault"))


# --- walk: typed per-file skips (F5) --------------------------------------


def test_walk_sources_skips_oversized_files_without_aborting_the_pass_f5(
    tmp_path: Path,
) -> None:
    """A file over the threshold is reported `oversized` and the rest of the pass continues (F5).

    The threshold is injectable so as not to generate 100MB files in the repo: the
    spec sets 100MB (DEFAULT_MAX_FILE_BYTES) and here a bytes-sized file suffices.
    """
    recursos = tmp_path / citation.RESOURCES_DIR
    recursos.mkdir(parents=True)
    (recursos / "grande.md").write_text("x" * 100, encoding="utf-8")
    (recursos / "chica.md").write_text("x" * 10, encoding="utf-8")

    items = source.walk_sources(tmp_path, max_file_bytes=32)

    assert [(skip.source_path, skip.reason) for skip in _skips(items)] == [
        ("00-resources/grande.md", source.SkipReason.OVERSIZED),
    ]
    assert [entry.source_path for entry in _entries(items)] == ["00-resources/chica.md"]
    assert _skips(items)[0].detail  # the reason carries an explanation, not just the enum


def test_walk_sources_reports_broken_symlinks_with_reason_without_aborting_f5(
    tmp_path: Path,
) -> None:
    """A broken symlink is emitted as `broken_symlink` —the connector swallows it silently (F5)—."""
    recursos = tmp_path / citation.RESOURCES_DIR
    recursos.mkdir(parents=True)
    (recursos / "sana.md").write_text("# Sana\n\nprosa.\n", encoding="utf-8")
    try:
        (recursos / "roto.md").symlink_to(tmp_path / "objetivo_inexistente.md")
    except (OSError, NotImplementedError) as exc:  # pragma: no cover - FS with no symlinks
        pytest.skip(f"el filesystem no soporta symlinks: {exc}")

    items = source.walk_sources(tmp_path)

    assert [(skip.source_path, skip.reason) for skip in _skips(items)] == [
        ("00-resources/roto.md", source.SkipReason.BROKEN_SYMLINK),
    ]
    assert [entry.source_path for entry in _entries(items)] == ["00-resources/sana.md"]


def test_walk_sources_rejects_symlinks_whose_target_escapes_the_vault(
    tmp_path: Path,
) -> None:
    """A symlink whose target resolves OUTSIDE the vault → `symlink_escape` (D47 boundary).

    The boundary is the VAULT, not the requested root: with N roots, a link from one root
    to another is legitimate; only what leaves the vault is rejected. Covers the three
    paths the connector does deliver: a file pointing outside, a two-link chain
    (the second outside) and a directory pointing outside. The connector emits
    already-resolved candidates (`FilePath.__fspath__` returns the target), so
    the discard's reference is the resolved target itself.
    """
    vault = tmp_path / "vault"
    recursos = vault / citation.RESOURCES_DIR
    recursos.mkdir(parents=True)
    (recursos / "sana.md").write_text("# Sana\n\nprosa.\n", encoding="utf-8")
    fuera = tmp_path / "fuera.md"
    fuera.write_text("# Fuera del vault\n\nsecreto.\n", encoding="utf-8")
    directorio_fuera = tmp_path / "fuera_dir"
    directorio_fuera.mkdir()
    (directorio_fuera / "oculta.md").write_text("# Oculta\n\nsecreto.\n", encoding="utf-8")
    try:
        (recursos / "secreto.md").symlink_to(fuera)
        (recursos / "cadena.md").symlink_to(recursos / "secreto.md")  # chain of two links
        (recursos / "directorio").symlink_to(directorio_fuera, target_is_directory=True)
    except (OSError, NotImplementedError) as exc:  # pragma: no cover - FS with no symlinks
        pytest.skip(f"el filesystem no soporta symlinks: {exc}")

    items = source.walk_sources(vault)

    assert [(skip.source_path, skip.reason) for skip in _skips(items)] == [
        (fuera.as_posix(), source.SkipReason.SYMLINK_ESCAPE),
        (fuera.as_posix(), source.SkipReason.SYMLINK_ESCAPE),
        ((directorio_fuera / "oculta.md").as_posix(), source.SkipReason.SYMLINK_ESCAPE),
    ]
    assert [entry.source_path for entry in _entries(items)] == ["00-resources/sana.md"]


def test_classify_file_rejects_a_link_path_with_a_localizable_citation(
    tmp_path: Path,
) -> None:
    """`classify_file` with the link-path (unresolved form) rejects with a locatable citation."""
    vault = tmp_path / "vault"
    recursos = vault / citation.RESOURCES_DIR
    recursos.mkdir(parents=True)
    fuera = tmp_path / "fuera.md"
    fuera.write_text("# Fuera\n\nsecreto.\n", encoding="utf-8")
    try:
        (recursos / "secreto.md").symlink_to(fuera)
    except (OSError, NotImplementedError) as exc:  # pragma: no cover - FS with no symlinks
        pytest.skip(f"el filesystem no soporta symlinks: {exc}")

    item = source.classify_file(
        vault,
        recursos / "secreto.md",
        max_file_bytes=source.DEFAULT_MAX_FILE_BYTES,
    )

    assert isinstance(item, source.SkippedSource)
    assert item.reason == source.SkipReason.SYMLINK_ESCAPE
    assert item.source_path == "00-resources/secreto.md"  # the LINK's citation, locatable
    assert item.detail  # the reason carries an explanation, not just the enum


def test_walk_sources_still_indexes_symlinks_that_stay_inside_the_resource(
    tmp_path: Path,
) -> None:
    """A symlink whose target lives INSIDE the resource is NOT discarded: its content gets indexed.

    The connector resolves symlinks when emitting candidates, so an internal
    link's citation is its target's: here it is asserted that no
    `symlink_escape` appears and that the content ends up indexed.
    """
    recursos = tmp_path / citation.RESOURCES_DIR
    recursos.mkdir(parents=True)
    real = recursos / "real"
    real.mkdir()
    (real / "original.md").write_text("# Original\n\nprosa.\n", encoding="utf-8")
    try:
        (recursos / "enlace.md").symlink_to(real / "original.md")
    except (OSError, NotImplementedError) as exc:  # pragma: no cover - FS with no symlinks
        pytest.skip(f"el filesystem no soporta symlinks: {exc}")

    items = source.walk_sources(tmp_path)

    assert _skips(items) == []
    assert {entry.source_path for entry in _entries(items)} == {"00-resources/real/original.md"}


def test_walk_sources_skips_unreadable_files_without_aborting_f5(
    tmp_path: Path,
) -> None:
    """A file with no read permission is emitted `unreadable` and the pass completes (F5)."""
    recursos = tmp_path / citation.RESOURCES_DIR
    recursos.mkdir(parents=True)
    prohibido = recursos / "prohibido.md"
    prohibido.write_text("secreto\n", encoding="utf-8")
    legible = recursos / "legible.md"
    legible.write_text("# Legible\n\nprosa.\n", encoding="utf-8")
    os.chmod(prohibido, 0o000)
    if os.access(prohibido, os.R_OK):
        os.chmod(prohibido, 0o644)
        pytest.skip("el filesystem no enforce permisos de lectura (NTFS/fuseblk)")

    try:
        items = source.walk_sources(tmp_path)
    finally:
        os.chmod(prohibido, 0o644)

    assert [(skip.source_path, skip.reason) for skip in _skips(items)] == [
        ("00-resources/prohibido.md", source.SkipReason.UNREADABLE),
    ]
    assert [entry.source_path for entry in _entries(items)] == ["00-resources/legible.md"]


def test_default_max_file_bytes_is_the_spec_threshold_of_100_mb() -> None:
    """The default threshold is the spec's: >100MB → skipped (§Sources, F5)."""
    assert source.DEFAULT_MAX_FILE_BYTES == 100 * 1024 * 1024


def test_whitelist_covers_the_eight_supported_formats_in_one_place() -> None:
    """D43: the 8 extensions live in `WHITELIST_PATTERNS` and the real matcher accepts them."""
    expected = {
        "**/*.md",
        "**/*.markdown",
        "**/*.txt",
        "**/*.pdf",
        "**/*.docx",
        "**/*.pptx",
        "**/*.xlsx",
        "**/*.xls",
    }

    assert set(source.WHITELIST_PATTERNS) == expected

    matcher = source.build_path_matcher()
    for name in ("a.docx", "a.pptx", "a.xlsx", "a.xls"):
        assert matcher.is_file_included(Path(name)), f"{name} must be in the whitelist"
    assert not matcher.is_file_included(Path("a.rtf"))


def test_extract_text_reads_markdown_and_txt_directly(tmp_path: Path) -> None:
    """`.md`, `.markdown` and `.txt` are read directly (§Sources: direct reading at T5)."""
    md = tmp_path / "una.md"
    md.write_text("# Una\n\ncontenido **md**.\n", encoding="utf-8")
    markdown = tmp_path / "dos.markdown"
    markdown.write_text("# Dos\n\ncontenido markdown.\n", encoding="utf-8")
    txt = tmp_path / "tres.txt"
    txt.write_text("texto plano sin jerarquía\n", encoding="utf-8")

    assert parsers.extract_text(md) == "# Una\n\ncontenido **md**.\n"
    assert parsers.extract_text(markdown) == "# Dos\n\ncontenido markdown.\n"
    assert parsers.extract_text(txt) == "texto plano sin jerarquía\n"


@pytest.mark.parametrize("filename", ["una.md", "dos.markdown", "tres.txt"])
def test_extract_text_is_byte_equivalent_to_the_strict_utf8_decoder(
    tmp_path: Path, filename: str
) -> None:
    """EXACT equivalence with `read_text(encoding="utf-8", errors="strict")`, BOM included.

    `app.index_file` delegates reading to `extract_text`, so THIS string is
    the reference document F1 offsets (M2/F1) are measured over: any
    decoder divergence (`utf-8-sig` strips the BOM, `errors="replace"`
    inserts U+FFFD) would shift the offsets and break every already-indexed row's identity.
    The BOM case anchors the contract's worst possible byte.
    """
    path = tmp_path / filename
    path.write_bytes(BOM.encode("utf-8") + "# Título\n\nprosa con café.\n".encode())

    assert parsers.extract_text(path) == path.read_text(encoding="utf-8", errors="strict")


# T7 retired `PdfParserPendingError` and the `pdf_parser_pending` skip: the PDF branch lives in
# `test_pdf.py` (Docling parsing, oversized-PDF skip and error on a corrupt PDF).


def test_extract_text_rejects_extensions_outside_the_whitelist(tmp_path: Path) -> None:
    """T4's `doc_kind_for` rules: an extension outside {md,markdown,txt,pdf} raises, never.

    degrades.
    """
    binario = tmp_path / "blob.bin"
    binario.write_bytes(b"\x00\x01")

    with pytest.raises(citation.UnsupportedDocKindError, match="bin"):
        parsers.extract_text(binario)


# --- BOM: single decoding contract (F1) ---------------------------------


def test_extract_text_keeps_the_utf8_bom_as_a_character(tmp_path: Path) -> None:
    """Strict UTF-8 keeps the BOM: it is part of the string F1 offsets are measured over.

    Anchor of the direct-reading decoder: if it changed to `utf-8-sig` (it
    removes it) or to `errors="replace"` (it inserts U+FFFD), T6's write route
    must change at once — F1 identity demands ONE single string per file.
    """
    con_bom = tmp_path / "con_bom.md"
    con_bom.write_bytes(BOM.encode() + "# Título\n\nprosa.\n".encode())

    assert parsers.extract_text(con_bom) == BOM + "# Título\n\nprosa.\n"


def test_extract_text_raises_on_bytes_that_are_not_utf8(tmp_path: Path) -> None:
    """Non-UTF-8 bytes → `UnicodeDecodeError`: the contract is strict, never a silent `replace`."""
    latin = tmp_path / "latin.md"
    latin.write_bytes(b"# T\xedtulo\n")  # latin-1: invalid in strict UTF-8

    with pytest.raises(UnicodeDecodeError):
        parsers.extract_text(latin)


def test_heading_before_does_not_mis_cite_a_yaml_comment_hidden_behind_a_bom() -> None:
    """BOM + frontmatter: the YAML `#` comment is NOT returned as a heading (false citation)."""
    text = BOM + "---\n# comentario YAML\ntitle: Nota\n---\n\nCuerpo.\n"

    assert citation.heading_before(text, text.index("Cuerpo")) is None


def test_heading_before_recovers_the_first_atx_heading_hidden_by_a_bom() -> None:
    """BOM + `# Título` on line 0: the BOM does not hide the initial ATX heading."""
    text = BOM + "# Título con BOM\n\nprosa.\n"

    assert citation.heading_before(text, text.index("prosa")) == "Título con BOM"


def test_chunk_document_respects_the_byte_budget_and_overlap_d11() -> None:
    """Chunks ≤1536 BYTES, overlap ≤192 BYTES in prose and no lost content (D11).

    cocoindex 1.4.0 cuts cleanly at each heading boundary (the chunk starts at
    the ATX line, with no overlap); inside prose the requested overlap does apply. Hence
    the BUDGET is asserted over `nota.md` —no overlap exceeds 192
    bytes and gaps are separators only— and that synthetic prose with no
    headings produces real inter-chunk overlap.
    """
    text = (FIXTURE_VAULT / citation.RESOURCES_DIR / "nota.md").read_text(encoding="utf-8")

    chunks = parsers.chunk_document(text, "nota.md")

    assert len(chunks) >= 3  # the fixture must produce “several” chunks
    for chunk in chunks:
        assert len(chunk.text.encode("utf-8")) <= 1536
    for previous, current in itertools.pairwise(chunks):
        if current.char_start <= previous.char_end:
            overlap = len(text[current.char_start : previous.char_end].encode("utf-8"))
            assert overlap <= 192  # never exceed the overlap budget (bytes)
        else:
            gap = text[previous.char_end : current.char_start]
            assert gap.strip() == ""  # clean heading cut: only the separator falls

    prose = ("La prosa sintética sin headings debe partirse en chunks con solape real. ") * 100
    prose_text = prose.strip() + "\n"
    prose_chunks = parsers.chunk_document(prose_text, "nota-prosa.md")
    assert len(prose_chunks) >= 2
    for chunk in prose_chunks:
        assert len(chunk.text.encode("utf-8")) <= 1536
    overlaps = [
        len(prose_text[current.char_start : previous.char_end].encode("utf-8"))
        for previous, current in itertools.pairwise(prose_chunks)
        if current.char_start <= previous.char_end
    ]
    assert len(overlaps) == len(prose_chunks) - 1, "in prose, overlap between each pair"
    assert all(0 < overlap <= 192 for overlap in overlaps)


def test_every_chunk_carries_complete_non_null_citation_metadata() -> None:
    """`source_path`, `char_start`, `char_end`, `doc_kind` and `model` non-null in every.

    chunk (AC).
    """
    text = (FIXTURE_VAULT / citation.RESOURCES_DIR / "nota.md").read_text(encoding="utf-8")
    config = flow_config.Config(
        models_dir=Path("/tmp/modelos"),
        embedding=flow_config.EmbeddingConfig(model="modelo-de-prueba"),
    )

    chunks = parsers.chunk_document(text, "00-resources/nota.md", config=config)

    assert chunks
    for chunk in chunks:
        assert chunk.source_path == "00-resources/nota.md"  # vault-relative POSIX
        assert chunk.doc_kind == "md"
        assert isinstance(chunk.char_start, int)
        assert isinstance(chunk.char_end, int)
        assert chunk.model == citation.model_id(config) == "modelo-de-prueba"


def test_heading_is_present_and_nullable_per_chunk_d13() -> None:
    """`heading` always present: the last preceding `##` in md; `None` in an unhierarchied .txt."""
    text = (FIXTURE_VAULT / citation.RESOURCES_DIR / "nota.md").read_text(encoding="utf-8")
    chunks = parsers.chunk_document(text, "nota.md")
    headings = [chunk.heading for chunk in chunks]

    assert any(heading is not None for heading in headings)
    assert all(
        heading is None or isinstance(heading, str) for heading in headings
    )  # present and nullable, never a synthetic ""

    plano = "Primera línea de texto plano.\nSegunda línea también plana.\n"
    txt_chunks = parsers.chunk_document(plano, "plano.txt")

    assert txt_chunks, "a .txt must produce chunks even with no headings"
    for chunk in txt_chunks:
        assert chunk.heading is None  # D13: explicit nullable, present field
        assert chunk.doc_kind == "txt"


def test_chunk_opening_on_an_atx_heading_cites_that_heading() -> None:
    """Cocoindex 1.4.0 opens chunks at the ATX line: that chunk cites the heading opening it."""
    text = (
        "# Raíz\n\n"
        + ("Primera sección con prosa suficiente para el presupuesto. " * 9)
        + "\n\n## Sección X\n\n"
        + ("Prosa de la segunda seccion con contenido suficiente. " * 20)
    )
    chunks = parsers.chunk_document(text, "00-resources/nota.md")
    heading_start = text.index("## Sección X")

    opening = [c for c in chunks if c.char_start == heading_start]
    assert opening and opening[0].heading == "Sección X"
    assert citation.heading_before(text, heading_start) == "Raíz"

    prose = "## Sección X\n\n" + ("Prosa larga de la sección con contenido suficiente. " * 40)
    prose_chunks = parsers.chunk_document(prose, "00-resources/prosa.md")
    mid_prose = [c for c in prose_chunks if not c.text.startswith("#")]
    assert mid_prose and all(c.heading == "Sección X" for c in mid_prose)


def test_extracted_docx_with_atx_gets_the_scanner_heading_f31() -> None:
    """F3.1 beta.17: where the extract carries real ATX, the scanner derives the heading.

    With no ATX preceding the chunk it stays an honest `None`, never invented.
    """
    text = "# Título del documento\n\n" + ("Prosa del informe con contenido citable. " * 120)
    chunks = parsers.chunk_document(text, "00-resources/informe.docx")

    assert chunks
    assert all(chunk.doc_kind == "docx" for chunk in chunks)
    assert any(chunk.heading == "Título del documento" for chunk in chunks)
    assert all(chunk.heading in (None, "Título del documento") for chunk in chunks), (
        "no heading that does not come from the extract's ATX"
    )


def test_extracted_pdf_without_atx_keeps_heading_none_f31() -> None:
    """F3.1: a PDF extract with no ATX (numbered plain text) stays honest `None`.

    The numbered lines were footnotes: inventing headings by heuristic is forbidden
    — with no ATX in the extract there is no heading to derive.
    """
    text = "1. Primera referencia numerada del pie.\n2. Segunda línea plana sin título.\n" * 30
    chunks = parsers.chunk_document(text, "00-resources/articulo.pdf")

    assert chunks
    assert all(chunk.heading is None for chunk in chunks)
    assert all(chunk.doc_kind == "pdf" for chunk in chunks)


def test_chunk_document_returns_no_chunks_for_empty_text() -> None:
    """Empty text → empty list: nothing to cite, nothing to validate."""
    assert parsers.chunk_document("", "vacia.md") == []


def test_chunk_document_normalizes_source_path_before_citing() -> None:
    """The cited path is normalized with T4's domain (vault-relative).

    No prefix, no `./`, intact nesting: the caller delivers the path already
    vault-relative (`relative_to(vault_root)`).
    """
    text = "# Título\n\nprosa.\n"

    chunks = parsers.chunk_document(text, "./sub/archivo.markdown")

    assert {chunk.source_path for chunk in chunks} == {"sub/archivo.markdown"}
    assert {chunk.doc_kind for chunk in chunks} == {"markdown"}


# --- end-to-end vertical path (T5) -------------------------------------------


def test_chunk_document_raises_instead_of_citing_a_chunk_whose_offsets_do_not_reproduce_its_text(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """F1 contract: a chunk whose citation does not reproduce is NEVER returned — it raises.

    If the splitter produced offsets incoherent with its own text,
    `chunk_document` must propagate `CitationError` instead of emitting a
    `DocumentChunk` with a broken citation: Phase 2's row cannot cite a range
    that does not reproduce `text[char_start:char_end]`. The check is forced to
    False to isolate the policy from the splitter's real arithmetic.
    """
    monkeypatch.setattr(parsers, "verify_slice_identity", lambda *args, **kwargs: False)

    with pytest.raises(citation.CitationError, match="F1 identity broken"):
        parsers.chunk_document("# Título\n\nprosa suficiente para un chunk.\n", "nota.md")


def test_end_to_end_walk_extract_chunk_preserves_nesting_and_slices() -> None:
    """Walk → extract → chunk over the fixture: nesting preserved and F1 identity per chunk."""
    items = source.walk_sources(FIXTURE_VAULT)
    entries = _entries(items)

    assert len(entries) == 2
    total_chunks = 0
    for entry in entries:
        text = parsers.extract_text(entry.path)
        for chunk in parsers.chunk_document(text, entry.source_path):
            total_chunks += 1
            assert citation.verify_slice_identity(
                text, chunk.char_start, chunk.char_end, chunk.text
            ), f"F1 identity broken in {chunk.source_path} [{chunk.char_start}, {chunk.char_end})"

    assert total_chunks >= 4  # the root note yields several chunks and the nested one at least one
    assert {entry.source_path for entry in entries} == {
        "00-resources/nota.md",
        "00-resources/sub/carpeta/anidada.md",  # free nesting preserved (D9.1)
    }


# --- heading: incremental cursor ≡ naive sweep (F1, with no semantic drift) -----

_TORTURA_SEPARADORES = (
    "---\n# comentario YAML\ntitle: Tortura\n---\n\n"
    "# Título A\r\n\r\nProsa con `código\r\n# dentro del span\r\nfin`.\r\n\r\n"
    "~~~\n# falso\n~~~~\n\n````python\n# en bloque\n````\n\n"
    "Párrafo con \u2028 separador unicode.\nOtra línea con \x85 NEL.\n"
    "Y un \rviejo salto de carro.\n\n## Cierre ##\n\nFinal.\n"
)
"""Torture document WITHOUT a BOM (the BOM has its dedicated tests above)."""


def _naive_heading_before(text: str, char_start: int) -> str | None:
    """Frozen reference of the pre-cursor naive sweep (mirror of T4's algorithm)."""
    heading: str | None = None
    fence: str | None = None
    in_frontmatter = False
    open_backticks = 0
    for index, line in enumerate(text[:char_start].splitlines()):
        if in_frontmatter:
            in_frontmatter = line.strip() != "---"
            continue
        if index == 0 and line.strip() == "---":
            in_frontmatter = True
            continue
        if fence is not None:
            if citation._closes_fence(line, fence):
                fence = None
            continue
        opened_fence = citation._FENCE_OPEN.match(line)
        if opened_fence is not None:
            fence = opened_fence.group(1)
            open_backticks = 0
            continue
        if open_backticks == 0 and (atx := citation._ATX_HEADING.match(line)) is not None:
            heading = citation._clean_heading_title(atx.group(1))
            continue
        open_backticks = citation._update_code_span(line, open_backticks)
    return heading


def test_heading_scanner_cursor_matches_the_naive_scan_for_every_offset() -> None:
    """Incremental cursor ≡ naive sweep, offset by offset (F1: zero semantic drift).

    `test_citation.py`'s edge tests pin the semantics in point cases;
    this differential asserts it COMPLETE over hard separators (split CRLF
    midway, lone CR, Unicode separators) using ONE single shared cursor
    —`chunk_document`'s pattern— with monotone queries, one
    backwards query (which resets) and a negative one (Python slicing).
    """
    scanner = citation.HeadingScanner(_TORTURA_SEPARADORES)
    offsets = [-3, -1, 0, *range(len(_TORTURA_SEPARADORES) + 1)]

    for offset in offsets:
        assert scanner.heading_before(offset) == _naive_heading_before(
            _TORTURA_SEPARADORES, offset
        ), f"cursor vs naive divergence at offset {offset}"
