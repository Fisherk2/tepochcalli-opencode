"""Tests de fuentes y parseo Markdown/TXT (Phase 1, T5) — escritos en rojo antes que los módulos.

Fuentes de verdad:

* specs/spec-rag-engine.md §Fuentes — whitelist `.md/.markdown/.txt/.pdf`,
  exclusiones de segmentos-punto y `.git/**`, F3 (los include patterns por sí
  solos NO excluyen dirs-punto) y F5 (`localfs` sin límite de tamaño ni hook:
  >100MB / symlink roto / ilegible → `skipped` con motivo, sin abortar el delta).
* specs/spec-rag-engine.md §Chunking — `RecursiveSplitter` con
  `chunk_size=1536`, `chunk_overlap=192` en BYTES (D11); metadatos por chunk:
  `source_path`, `heading` (nullable, D13), `char_start`/`char_end`, `doc_kind`
  no nulos y `model`; identidad F1 `text[char_start:char_end] == chunk.text`.
* tasks/todo.md → T5 (AC): fixture de anidamiento libre con 2 indexados y 1
  excluido; skips tipados sin abortar el pase.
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
"""BOM UTF-8 como carácter: la lectura estricta lo conserva (contrato F1, ver Finding 1/2)."""

# --- walk: fixture dorada de T5 ------------------------------------------------


def _entries(items: Iterable[source.WalkItem]) -> list[source.SourceEntry]:
    """Filtra los elementos indexables de un pase de walk."""
    return [item for item in items if isinstance(item, source.SourceEntry)]


def _skips(items: Iterable[source.WalkItem]) -> list[source.SkippedSource]:
    """Filtra los elementos descartados de un pase de walk."""
    return [item for item in items if isinstance(item, source.SkippedSource)]


def test_walk_sources_returns_two_indexable_files_with_canonical_source_paths() -> None:
    """La fixture produce exactamente 2 entradas, con `source_path` POSIX prefijado (AC)."""
    items = source.walk_sources(FIXTURE_VAULT)

    assert {entry.source_path for entry in _entries(items)} == {
        "00-resources/nota.md",
        "00-resources/sub/carpeta/anidada.md",
    }
    assert _skips(items) == []


def test_walk_sources_excludes_dot_directories_f3() -> None:
    """`.oculto/ignorar.md` jamás aparece: los segmentos-punto exigen excluded_patterns (F3)."""
    items = source.walk_sources(FIXTURE_VAULT)

    assert all(".oculto" not in entry.source_path for entry in _entries(items))


def test_walk_sources_excludes_non_whitelisted_extensions() -> None:
    """`blob.bin` queda fuera de la whitelist sin abortar el pase (§Fuentes)."""
    items = source.walk_sources(FIXTURE_VAULT)

    assert all(entry.doc_kind != "bin" for entry in _entries(items))
    assert all("blob" not in entry.source_path for entry in _entries(items))


def test_include_patterns_alone_would_index_dot_paths_proving_excludes_are_mandatory_f3() -> None:
    """Control F3: SOLO con include patterns el globset real sí casa `.oculto/ignorar.md`.

    Este test fallaría si `excluded_patterns=["**/.*", "**/.git/**"]` dejara de
    aplicarse: con el matcher de solo-inclusión el archivo oculto se indexa.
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
    """El matcher por defecto rechaza `.oculto/`, `.git/` y `.oculto-secreto.md`.

    La negación corre en tiempo de globset, a nivel de fichero y de directorio.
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
    """Un vault sin `00-resources/` es una instalación rota: fallo ruidoso, no vacío silencioso."""
    with pytest.raises(FileNotFoundError, match="00-resources"):
        source.walk_sources(Path("/definitely/not/a/vault"))


# --- walk: skips tipados por archivo (F5) --------------------------------------


def test_walk_sources_skips_oversized_files_without_aborting_the_pass_f5(
    tmp_path: Path,
) -> None:
    """Un archivo sobre el umbral se reporta como `oversized` y el resto del pase sigue (F5).

    El umbral es inyectable para no generar ficheros de 100MB en el repo: la
    spec fija 100MB (DEFAULT_MAX_FILE_BYTES) y aquí un fichero de bytes basta.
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
    assert _skips(items)[0].detail  # el motivo lleva explicación, no solo el enum


def test_walk_sources_reports_broken_symlinks_with_reason_without_aborting_f5(
    tmp_path: Path,
) -> None:
    """Un symlink roto se emite como `broken_symlink` —el conector lo traga en silencio (F5)—."""
    recursos = tmp_path / citation.RESOURCES_DIR
    recursos.mkdir(parents=True)
    (recursos / "sana.md").write_text("# Sana\n\nprosa.\n", encoding="utf-8")
    try:
        (recursos / "roto.md").symlink_to(tmp_path / "objetivo_inexistente.md")
    except (OSError, NotImplementedError) as exc:  # pragma: no cover - FS sin symlinks
        pytest.skip(f"el filesystem no soporta symlinks: {exc}")

    items = source.walk_sources(tmp_path)

    assert [(skip.source_path, skip.reason) for skip in _skips(items)] == [
        ("00-resources/roto.md", source.SkipReason.BROKEN_SYMLINK),
    ]
    assert [entry.source_path for entry in _entries(items)] == ["00-resources/sana.md"]


def test_walk_sources_rejects_symlinks_whose_target_escapes_the_vault(
    tmp_path: Path,
) -> None:
    """Symlink cuyo objetivo resuelve FUERA del vault → `symlink_escape` (frontera D47).

    La frontera es el VAULT, no la raíz pedida: con N raíces, un link de una raíz
    a otra es legítimo; solo lo que sale del vault se rechaza. Cubre los tres
    caminos que el conector sí entrega: archivo apuntando fuera, cadena de dos
    links (el segundo fuera) y directorio apuntando fuera. El conector emite
    candidatos ya resueltos (`FilePath.__fspath__` devuelve el target), así que
    la referencia del descarte es el propio target resuelto.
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
        (recursos / "cadena.md").symlink_to(recursos / "secreto.md")  # cadena de dos links
        (recursos / "directorio").symlink_to(directorio_fuera, target_is_directory=True)
    except (OSError, NotImplementedError) as exc:  # pragma: no cover - FS sin symlinks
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
    """`classify_file` con la ruta-del-link (forma no resuelta) rechaza con cita localizable."""
    vault = tmp_path / "vault"
    recursos = vault / citation.RESOURCES_DIR
    recursos.mkdir(parents=True)
    fuera = tmp_path / "fuera.md"
    fuera.write_text("# Fuera\n\nsecreto.\n", encoding="utf-8")
    try:
        (recursos / "secreto.md").symlink_to(fuera)
    except (OSError, NotImplementedError) as exc:  # pragma: no cover - FS sin symlinks
        pytest.skip(f"el filesystem no soporta symlinks: {exc}")

    item = source.classify_file(
        vault,
        recursos / "secreto.md",
        max_file_bytes=source.DEFAULT_MAX_FILE_BYTES,
    )

    assert isinstance(item, source.SkippedSource)
    assert item.reason == source.SkipReason.SYMLINK_ESCAPE
    assert item.source_path == "00-resources/secreto.md"  # la cita del LINK, localizable
    assert item.detail  # el motivo lleva explicación, no solo el enum


def test_walk_sources_still_indexes_symlinks_that_stay_inside_the_resource(
    tmp_path: Path,
) -> None:
    """Un symlink cuyo objetivo vive DENTRO del recurso NO se descarta: su contenido se indexa.

    El conector resuelve los symlinks al emitir candidatos, así que la cita de
    un link interno es la de su objetivo: aquí se afirma que ningún
    `symlink_escape` aparece y que el contenido acaba indexado.
    """
    recursos = tmp_path / citation.RESOURCES_DIR
    recursos.mkdir(parents=True)
    real = recursos / "real"
    real.mkdir()
    (real / "original.md").write_text("# Original\n\nprosa.\n", encoding="utf-8")
    try:
        (recursos / "enlace.md").symlink_to(real / "original.md")
    except (OSError, NotImplementedError) as exc:  # pragma: no cover - FS sin symlinks
        pytest.skip(f"el filesystem no soporta symlinks: {exc}")

    items = source.walk_sources(tmp_path)

    assert _skips(items) == []
    assert {entry.source_path for entry in _entries(items)} == {"00-resources/real/original.md"}


def test_walk_sources_skips_unreadable_files_without_aborting_f5(
    tmp_path: Path,
) -> None:
    """Un archivo sin permiso de lectura se emite como `unreadable` y el pase completa (F5)."""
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
    """El umbral por defecto es el de la spec: >100MB → skipped (§Fuentes, F5)."""
    assert source.DEFAULT_MAX_FILE_BYTES == 100 * 1024 * 1024


def test_whitelist_covers_the_eight_supported_formats_in_one_place() -> None:
    """D43: las 8 extensiones viven en `WHITELIST_PATTERNS` y el matcher real las acepta."""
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
        assert matcher.is_file_included(Path(name)), f"{name} debe estar en la whitelist"
    assert not matcher.is_file_included(Path("a.rtf"))


# --- extract_text ---------------------------------------------------------------


def test_extract_text_reads_markdown_and_txt_directly(tmp_path: Path) -> None:
    """`.md`, `.markdown` y `.txt` se leen directamente (§Fuentes: lectura directa en T5)."""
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
    """Equivalencia EXACTA con `read_text(encoding="utf-8", errors="strict")`, BOM incluido.

    `app.index_file` delega la lectura en `extract_text`, así que ESTE string es
    el documento de referencia sobre el que miden los offsets F1 (M2/F1): cualquier
    divergencia del decodificador (`utf-8-sig` quita el BOM, `errors="replace"`
    insera U+FFFD) desplazaría los offsets y rompería la identidad de cada fila
    ya indexada. El caso con BOM ancla el peor byte posible del contrato.
    """
    path = tmp_path / filename
    path.write_bytes(BOM.encode("utf-8") + "# Título\n\nprosa con café.\n".encode())

    assert parsers.extract_text(path) == path.read_text(encoding="utf-8", errors="strict")


# T7 retiró `PdfParserPendingError` y el skip `pdf_parser_pending`: la rama PDF vive en
# `test_pdf.py` (parseo Docling, skip oversized de un PDF y error en PDF corrupto).


def test_extract_text_rejects_extensions_outside_the_whitelist(tmp_path: Path) -> None:
    """`doc_kind_for` de T4 manda: extensión fuera de {md,markdown,txt,pdf} lanza, nunca degrada."""
    binario = tmp_path / "blob.bin"
    binario.write_bytes(b"\x00\x01")

    with pytest.raises(citation.UnsupportedDocKindError, match="bin"):
        parsers.extract_text(binario)


# --- BOM: contrato único de decodificación (F1) ---------------------------------


def test_extract_text_keeps_the_utf8_bom_as_a_character(tmp_path: Path) -> None:
    """UTF-8 estricto conserva el BOM: forma parte del string sobre el que miden los offsets F1.

    Ancla del decodificador de la lectura directa: si cambia a `utf-8-sig` (lo
    elimina) o a `errors="replace"` (insera U+FFFD), la ruta de escritura de T6
    debe cambiar a la vez — la identidad F1 exige UN solo string por archivo.
    """
    con_bom = tmp_path / "con_bom.md"
    con_bom.write_bytes(BOM.encode() + "# Título\n\nprosa.\n".encode())

    assert parsers.extract_text(con_bom) == BOM + "# Título\n\nprosa.\n"


def test_extract_text_raises_on_bytes_that_are_not_utf8(tmp_path: Path) -> None:
    """Bytes no UTF-8 → `UnicodeDecodeError`: el contrato es strict, nunca `replace` en silencio."""
    latin = tmp_path / "latin.md"
    latin.write_bytes(b"# T\xedtulo\n")  # latin-1: inválido en UTF-8 estricto

    with pytest.raises(UnicodeDecodeError):
        parsers.extract_text(latin)


def test_heading_before_does_not_mis_cite_a_yaml_comment_hidden_behind_a_bom() -> None:
    """BOM + frontmatter: el comentario `#` YAML NO se devuelve como heading (falsa cita)."""
    text = BOM + "---\n# comentario YAML\ntitle: Nota\n---\n\nCuerpo.\n"

    assert citation.heading_before(text, text.index("Cuerpo")) is None


def test_heading_before_recovers_the_first_atx_heading_hidden_by_a_bom() -> None:
    """BOM + `# Título` en la línea 0: el BOM no oculta el heading ATX inicial."""
    text = BOM + "# Título con BOM\n\nprosa.\n"

    assert citation.heading_before(text, text.index("prosa")) == "Título con BOM"


# --- chunk_document -------------------------------------------------------------


def test_chunk_document_respects_the_byte_budget_and_overlap_d11() -> None:
    """Chunks ≤1536 BYTES, solape ≤192 BYTES en prosa y sin contenido perdido (D11).

    cocoindex 1.4.0 corta limpio en cada borde de heading (el chunk empieza en
    la línea ATX, sin solape); dentro de prosa sí aplica el solape pedido. Por
    eso se afirma el PRESUPUESTO sobre `nota.md` —ningún solape supera 192
    bytes y los huecos son solo separadores— y que una prosa sintética sin
    headings produce solape real entre chunks.
    """
    text = (FIXTURE_VAULT / citation.RESOURCES_DIR / "nota.md").read_text(encoding="utf-8")

    chunks = parsers.chunk_document(text, "nota.md")

    assert len(chunks) >= 3  # la fixture debe producir «varios» chunks
    for chunk in chunks:
        assert len(chunk.text.encode("utf-8")) <= 1536
    for previous, current in itertools.pairwise(chunks):
        if current.char_start <= previous.char_end:
            overlap = len(text[current.char_start : previous.char_end].encode("utf-8"))
            assert overlap <= 192  # jamás exceder el presupuesto de solape (bytes)
        else:
            gap = text[previous.char_end : current.char_start]
            assert gap.strip() == ""  # corte limpio en heading: solo cae el separador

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
    assert len(overlaps) == len(prose_chunks) - 1, "en prosa debe haber solape entre cada par"
    assert all(0 < overlap <= 192 for overlap in overlaps)


def test_every_chunk_carries_complete_non_null_citation_metadata() -> None:
    """`source_path`, `char_start`, `char_end`, `doc_kind` y `model` no nulos en todo chunk (AC)."""
    text = (FIXTURE_VAULT / citation.RESOURCES_DIR / "nota.md").read_text(encoding="utf-8")
    config = flow_config.Config(
        models_dir=Path("/tmp/modelos"),
        embedding=flow_config.EmbeddingConfig(model="modelo-de-prueba"),
    )

    chunks = parsers.chunk_document(text, "00-resources/nota.md", config=config)

    assert chunks
    for chunk in chunks:
        assert chunk.source_path == "00-resources/nota.md"  # POSIX relativo al vault
        assert chunk.doc_kind == "md"
        assert isinstance(chunk.char_start, int)
        assert isinstance(chunk.char_end, int)
        assert chunk.model == citation.model_id(config) == "modelo-de-prueba"


def test_heading_is_present_and_nullable_per_chunk_d13() -> None:
    """`heading` siempre presente: el último `##` previo en md; `None` en un .txt sin jerarquía."""
    text = (FIXTURE_VAULT / citation.RESOURCES_DIR / "nota.md").read_text(encoding="utf-8")
    chunks = parsers.chunk_document(text, "nota.md")
    headings = [chunk.heading for chunk in chunks]

    assert any(heading is not None for heading in headings)
    assert all(
        heading is None or isinstance(heading, str) for heading in headings
    )  # presente y nullable, jamás "" sintético

    plano = "Primera línea de texto plano.\nSegunda línea también plana.\n"
    txt_chunks = parsers.chunk_document(plano, "plano.txt")

    assert txt_chunks, "un .txt debe producir chunks aunque no tenga headings"
    for chunk in txt_chunks:
        assert chunk.heading is None  # D13: nullable explícito, campo presente
        assert chunk.doc_kind == "txt"


def test_chunk_opening_on_an_atx_heading_cites_that_heading() -> None:
    """Cocoindex 1.4.0 abre chunks en la línea ATX: ese chunk cita el heading que lo abre."""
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
    """F3.1 beta.17: donde el extracto trae ATX real, el escáner deriva el heading.

    Sin ATX previo al chunk sigue siendo `None` honesto, jamás inventado.
    """
    text = "# Título del documento\n\n" + ("Prosa del informe con contenido citable. " * 120)
    chunks = parsers.chunk_document(text, "00-resources/informe.docx")

    assert chunks
    assert all(chunk.doc_kind == "docx" for chunk in chunks)
    assert any(chunk.heading == "Título del documento" for chunk in chunks)
    assert all(chunk.heading in (None, "Título del documento") for chunk in chunks), (
        "ningún heading que no venga del ATX del extracto"
    )


def test_extracted_pdf_without_atx_keeps_heading_none_f31() -> None:
    """F3.1: un extracto PDF sin ATX (texto plano numerado) sigue `None` honesto.

    Las líneas numeradas eran referencias al pie: prohibido inventar headings
    por heurística — sin ATX en el extracto no hay heading que derivar.
    """
    text = "1. Primera referencia numerada del pie.\n2. Segunda línea plana sin título.\n" * 30
    chunks = parsers.chunk_document(text, "00-resources/articulo.pdf")

    assert chunks
    assert all(chunk.heading is None for chunk in chunks)
    assert all(chunk.doc_kind == "pdf" for chunk in chunks)


def test_chunk_document_returns_no_chunks_for_empty_text() -> None:
    """Texto vacío → lista vacía: nada que citar, nada que validar."""
    assert parsers.chunk_document("", "vacia.md") == []


def test_chunk_document_normalizes_source_path_before_citing() -> None:
    """La ruta citada se normaliza con el dominio de T4 (vault-relativa).

    Sin prefijo, sin `./`, anidamiento intacto: el llamador entrega la ruta ya
    relativa al vault (`relative_to(vault_root)`).
    """
    text = "# Título\n\nprosa.\n"

    chunks = parsers.chunk_document(text, "./sub/archivo.markdown")

    assert {chunk.source_path for chunk in chunks} == {"sub/archivo.markdown"}
    assert {chunk.doc_kind for chunk in chunks} == {"markdown"}


# --- camino vertical end-to-end (T5) -------------------------------------------


def test_chunk_document_raises_instead_of_citing_a_chunk_whose_offsets_do_not_reproduce_its_text(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Contrato F1: un chunk cuya cita no se reproduce NUNCA se devuelve — se lanza.

    Si el splitter produjera offsets incoherentes con su propio texto,
    `chunk_document` debe propagar `CitationError` en vez de emitir un
    `DocumentChunk` con cita rota: la fila de Phase 2 no puede citar un rango
    que no reproduce `text[char_start:char_end]`. Se fuerza la comprobación a
    False para aislar la política de la aritmética real del splitter.
    """
    monkeypatch.setattr(parsers, "verify_slice_identity", lambda *args, **kwargs: False)

    with pytest.raises(citation.CitationError, match="identidad F1 rota"):
        parsers.chunk_document("# Título\n\nprosa suficiente para un chunk.\n", "nota.md")


def test_end_to_end_walk_extract_chunk_preserves_nesting_and_slices() -> None:
    """Walk → extract → chunk sobre la fixture: anidamiento conservado e identidad F1 por chunk."""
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
            ), f"identidad F1 rota en {chunk.source_path} [{chunk.char_start}, {chunk.char_end})"

    assert total_chunks >= 4  # la nota raíz da varios chunks y la anidada al menos uno
    assert {entry.source_path for entry in entries} == {
        "00-resources/nota.md",
        "00-resources/sub/carpeta/anidada.md",  # anidamiento libre preservado (D9.1)
    }


# --- heading: cursor incremental ≡ barrido naive (F1, sin deriva semántica) -----

_TORTURA_SEPARADORES = (
    "---\n# comentario YAML\ntitle: Tortura\n---\n\n"
    "# Título A\r\n\r\nProsa con `código\r\n# dentro del span\r\nfin`.\r\n\r\n"
    "~~~\n# falso\n~~~~\n\n````python\n# en bloque\n````\n\n"
    "Párrafo con \u2028 separador unicode.\nOtra línea con \x85 NEL.\n"
    "Y un \rviejo salto de carro.\n\n## Cierre ##\n\nFinal.\n"
)
"""Documento de tortura SIN BOM (el BOM tiene sus tests dedicados arriba)."""


def _naive_heading_before(text: str, char_start: int) -> str | None:
    """Referencia congelada del barrido naive previo al cursor (espejo del algoritmo de T4)."""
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
    """Cursor incremental ≡ barrido naive, offset a offset (F1: cero deriva semántica).

    Los tests de borde de `test_citation.py` pinan la semántica en casos puntuales;
    este diferencial la afirma COMPLETA sobre separadores difíciles (CRLF partido
    a media, carro suelto, separadores Unicode) usando UN solo cursor compartido
    —el patrón de `chunk_document`— con consultas monótonas, una consulta
    retrocedente (que reinicia) y una negativa (slicing de Python).
    """
    scanner = citation.HeadingScanner(_TORTURA_SEPARADORES)
    offsets = [-3, -1, 0, *range(len(_TORTURA_SEPARADORES) + 1)]

    for offset in offsets:
        assert scanner.heading_before(offset) == _naive_heading_before(
            _TORTURA_SEPARADORES, offset
        ), f"divergencia cursor vs naive en offset {offset}"
