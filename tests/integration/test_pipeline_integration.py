"""T6 integration: walk → parse → split → embed → LanceDB row with full citation.

Sources of truth:

* specs/spec-rag-engine.md §Target LanceDB + indexes — `chunks` table over
`.tepochcalli/db/tepochcalli.lance`, ANN index over `embedding` + FTS over
`text`, 10-field schema with **nullable** `heading` (D13) and the other
four citation fields non-null.
* specs/spec-rag-engine.md §Embeddings — E1 (`device` read from config, default
`"cpu"`), F6 (`normalize_embeddings` lives in `embed()`), ADR-006 (384 dims and
per-row `model` to detect mixed indexes).
* tasks/todo.md → T6 AC — **M2** (100% of written rows with non-null citation,
POSIX `source_path` prefixed `00-resources/` with nesting intact,
F1 identity `text[char_start:char_end] == text`) and **M3** (indexing with
zero LLM calls: neither LLM modules imported nor network egress).

Test decisions, documented on purpose:

* **Model cache OUTSIDE the repo.** MiniLM (~470MB) must never land in
`obsidian-workspace/.tepochcalli/models/` (payload). The cache is resolved by
`model_cache`: external `HF_HOME` (CI) > T1 spike if it already exists >
`~/.cache/huggingface` — never a mandatory `/tmp` path (T11). The temporary vault
creates `.tepochcalli/models` as a **symlink** to that cache: the real
lifespan's `apply_model_cache_env()` points —as in production— to the
test vault, but the binary lives outside the repo and persists across runs.
* **M3(b) double-sealed.** `update_blocking()` runs with `socket.connect` for
`AF_INET`/`AF_INET6` blocked (any attempt is recorded and one
attempt = test failure) and `HF_HUB_OFFLINE=1` (verified by probe that the
cached model loads with **0** network attempts; the socket patch remains
what forbids any other egress).
"""

from __future__ import annotations

import asyncio
import contextlib
import inspect
import os
import shutil
import socket
import sys
from collections.abc import AsyncIterator, Iterator
from dataclasses import dataclass, fields
from datetime import datetime
from pathlib import Path, PurePosixPath
from typing import Any, get_args, get_type_hints

import cocoindex as coco
import numpy as np
import pytest
from cocoindex.connectors import lancedb
from cocoindex.ops.sentence_transformers import SentenceTransformerEmbedder
from cocoindex.resources.schema import VectorSchema
from model_cache import SAMPLE_MODEL, link_model_cache, resolve_model_cache
from tepochcalli_flow import app as flow_app
from tepochcalli_flow import citation
from tepochcalli_flow import config as flow_config
from tepochcalli_flow import models as flow_models
from tepochcalli_flow import parsers as flow_parsers

FIXTURE_VAULT = Path(__file__).parents[1] / "fixtures" / "vault_markdown"

BOM = "\ufeff"
"""UTF-8 BOM as a character: the strict reading keeps it in both decoders' string."""

# Contract of the temporary vault's sources: the golden fixture (2 md) + a plain .txt WITHOUT
# headings (D13) + a .md with BOM (single decoder, F1) + a .md duplicated byte for
# byte from `anidada.md` (id uniqueness across files, T8) — the last two created
# by this module, like `plano.txt`.
EXPECTED_SOURCE_PATHS = {
    "00-resources/nota.md",
    "00-resources/sub/carpeta/anidada.md",
    "00-resources/plano.txt",
    "00-resources/con_bom.md",
    "00-resources/duplicada.md",
}

PLAIN_TXT_CONTENT = (
    "Texto plano de prueba sin jerarquía de headings.\n\n"
    "Segundo párrafo: un archivo sin ningún heading padre debe producir chunks "
    "cuyo campo `heading` exista en la fila con valor null —nunca una cadena "
    "vacía— según D13 en spec-rag-engine.md §Target LanceDB.\n"
)

CON_BOM_CONTENT = (
    "# Nota con BOM\n\n"
    "Este archivo de prueba comienza con un BOM UTF-8. El decodificador estricto lo "
    "conserva como carácter, y los offsets F1 almacenados deben reproducir exactamente "
    "`parsers.extract_text` sobre ESTE string, BOM incluido: si la ruta de escritura "
    "usara otro decodificador —`utf-8-sig` lo elimina, `errors='replace'` insera "
    "U+FFFD—, los offsets se desplazarían y la identidad se rompería.\n\n"
    + "Relleno para que el primer corte caiga ANTES de la segunda sección: "
    * 24
    + "\n\n## Sección tras el BOM\n\n"
    "Cierre breve: este chunk secundario aún cita el heading bajo el BOM.\n"
)
CON_BOM_BYTES = b"\xef\xbb\xbf" + CON_BOM_CONTENT.encode("utf-8")
"""File with a real BOM (bytes): written raw so the BOM reaches the disk."""

CONTRACT_FIELDS = [
    "id",
    "source_path",
    "doc_kind",
    "heading",
    "char_start",
    "char_end",
    "text",
    "embedding",
    "model",
    "indexed_at",
]

LLM_MODULES = frozenset({"litellm", "openai", "anthropic"})


@dataclass(frozen=True)
class IndexedRun:
    """Result of the temporary vault's indexing run (T6)."""

    vault: Path
    """Root of the indexed temporary vault."""

    rows: list[dict[str, object]]
    """All rows read from the `chunks` table after the update."""

    blocked_attempts: list[object]
    """IPv4/IPv6 addresses the socket patch blocked during the update."""

    update_completed: bool
    """True ⇔ `update_blocking()` returned with no exception with the network blocked."""

    model_cache: Path
    """Stable cache the vault's `.tepochcalli/models` symlink resolves to."""


@pytest.fixture(scope="module")
def indexed_run(tmp_path_factory: pytest.TempPathFactory) -> Iterator[IndexedRun]:
    """Temporary vault indexed with outbound network blocked (single run).

    The update is expensive enough (CPU embeddings) to run once
    per module: all M2/M3 tests read from this single run. The
    `yield` keeps the vault env active during the tests and restores it at
    teardown.
    """
    monkeypatch = pytest.MonkeyPatch()
    try:
        vault = tmp_path_factory.mktemp("vault-t6")
        shutil.copytree(FIXTURE_VAULT, vault, dirs_exist_ok=True)
        (vault / citation.RESOURCES_DIR / "plano.txt").write_text(
            PLAIN_TXT_CONTENT, encoding="utf-8"
        )
        (vault / citation.RESOURCES_DIR / "con_bom.md").write_bytes(CON_BOM_BYTES)
        # Byte-for-byte duplicate of the nested fixture: the SAME text chunks in TWO
        # different files —T8 pin for id uniqueness across files.
        (vault / citation.RESOURCES_DIR / "duplicada.md").write_bytes(
            (FIXTURE_VAULT / citation.RESOURCES_DIR / "sub" / "carpeta" / "anidada.md").read_bytes()
        )

        model_cache = resolve_model_cache()
        models_link = link_model_cache(vault, model_cache)

        monkeypatch.setenv("HF_HOME", str(models_link))
        monkeypatch.setenv("SENTENCE_TRANSFORMERS_HOME", str(models_link))
        monkeypatch.setenv(flow_app.VAULT_ROOT_ENV, str(vault))
        # The lifespan sets `db_path` only if COCOINDEX_DB is not defined: that
        # default (<vault>/.tepochcalli/db/…, D14) is deliberately demonstrated.
        monkeypatch.delenv("COCOINDEX_DB", raising=False)

        _warm_model_cache()

        blocked_attempts: list[object] = []
        with _outbound_blocked(blocked_attempts):
            flow_app.app.update_blocking()
        update_completed = True

        rows = asyncio.run(_read_all_rows(vault))
        yield IndexedRun(
            vault=vault,
            rows=rows,
            blocked_attempts=blocked_attempts,
            update_completed=update_completed,
            model_cache=model_cache,
        )
    finally:
        monkeypatch.undo()


# --- M2: citation metadata in 100% of rows -----------------------------


def test_update_writes_rows_for_exactly_the_indexable_files(
    indexed_run: IndexedRun,
) -> None:
    """The update materializes rows ONLY for indexable files (`.oculto/` and `blob.bin` out)."""
    assert indexed_run.update_completed
    assert len(indexed_run.rows) >= 5  # nota.md ≥3 + anidada.md ≥1 + plano.txt/BOM/duplicada ≥1
    assert {row["source_path"] for row in indexed_run.rows} == EXPECTED_SOURCE_PATHS
    ids = [row["id"] for row in indexed_run.rows]
    assert all(isinstance(value, int) for value in ids)
    assert len(ids) == len(set(ids))  # primary key: unique ids in the table


def test_duplicate_chunk_text_across_files_gets_unique_ids_t8(
    indexed_run: IndexedRun,
) -> None:
    """T8: byte-identical chunks in two files receive distinct ids.

    `duplicada.md` is a byte-for-byte copy of `anidada.md`, so its text
    chunks repeat EXACT in two different `source_path`s. `index_file`'s
    `IdGenerator` (one per file component) hands out own ids; if a
    refactor ever collapsed them (e.g. a text-memoized `generate_id`),
    this pin would fail before T8's `search` contract.
    """
    originales = [
        row
        for row in indexed_run.rows
        if row["source_path"] == "00-resources/sub/carpeta/anidada.md"
    ]
    duplicadas = [
        row for row in indexed_run.rows if row["source_path"] == "00-resources/duplicada.md"
    ]
    assert originales and duplicadas, "the duplicated fixture must be indexed next to its original"

    comunes = {row["text"] for row in originales} & {row["text"] for row in duplicadas}
    assert comunes, "duplicada.md's chunks must be byte-identical to anidada.md's"

    # Across files: the same text does NOT collide in id.
    for texto in comunes:
        id_original = next(row["id"] for row in originales if row["text"] == texto)
        id_duplicado = next(row["id"] for row in duplicadas if row["text"] == texto)
        assert id_original != id_duplicado, f"id collision for duplicated chunk: {texto[:60]!r}"

    # Per file (ordinal): each file hands out own ids with no repeats.
    for grupo in (originales, duplicadas):
        ids = [row["id"] for row in grupo]
        assert len(ids) == len(set(ids))


def test_every_row_carries_complete_non_null_citation_metadata_m2(
    indexed_run: IndexedRun,
) -> None:
    """M2: non-null `source_path`/`char_start`/`char_end`/`doc_kind` and present `heading`.

    “Present” means the key exists in the row even if its value can be
    `None` (D13); the other four citation fields are never `None`.
    """
    assert indexed_run.rows
    for row in indexed_run.rows:
        for field_name in ("source_path", "char_start", "char_end", "doc_kind"):
            assert row[field_name] is not None, f"{field_name} null in {row['source_path']}"
        assert "heading" in row  # present, even if the value can be None (D13)
        assert row["heading"] is None or isinstance(row["heading"], str)
        assert isinstance(row["char_start"], int)
        assert isinstance(row["char_end"], int)
        assert row["char_start"] < row["char_end"]


def test_source_paths_are_posix_vault_relative_and_preserve_nesting_m2(
    indexed_run: IndexedRun,
) -> None:
    """M2: POSIX `source_path`, vault-relative with `00-resources/` prefix and nested."""
    for row in indexed_run.rows:
        source_path = row["source_path"]
        assert isinstance(source_path, str)
        assert "\\" not in source_path  # POSIX, never a Windows separator
        assert source_path.startswith("00-resources/")
        pure = PurePosixPath(source_path)
        assert not pure.is_absolute()
        assert ".." not in pure.parts
    assert "00-resources/sub/carpeta/anidada.md" in {
        row["source_path"] for row in indexed_run.rows
    }  # three-level nesting intact (D9.1)


def test_slice_identity_holds_for_every_row_written_m2(indexed_run: IndexedRun) -> None:
    """M2: `text[char_start:char_end] == text` in 100% of rows (F1 identity)."""
    texts_by_path = {
        source_path: (indexed_run.vault / source_path).read_text(encoding="utf-8")
        for source_path in EXPECTED_SOURCE_PATHS
    }
    checked = 0
    for row in indexed_run.rows:
        source_path = row["source_path"]
        char_start = row["char_start"]
        char_end = row["char_end"]
        chunk_text = row["text"]
        assert isinstance(source_path, str)
        assert isinstance(char_start, int)
        assert isinstance(char_end, int)
        assert isinstance(chunk_text, str)
        document = texts_by_path[source_path]
        assert citation.verify_slice_identity(document, char_start, char_end, chunk_text), (
            f"F1 identity broken in {source_path} [{char_start}, {char_end})"
        )
        checked += 1
    assert checked == len(indexed_run.rows)


def test_bom_file_offsets_reproduce_extract_text_exactly_m2(
    indexed_run: IndexedRun,
) -> None:
    """Single decoder + F1: in a BOM file the offsets reproduce `extract_text`.

    The reference document is read by `parsers.extract_text` (strict UTF-8, BOM
    kept as a character) —the SAME string the write route `app.index_file` must
    produce. With `utf-8-sig` (auto-detected BOM) or with
    `errors="replace"` the offsets would shift and every `con_bom.md` row's
    identity would break here.
    """
    ruta = indexed_run.vault / citation.RESOURCES_DIR / "con_bom.md"
    documento = flow_parsers.extract_text(ruta)
    assert documento.startswith(BOM)  # contract: the BOM travels inside the string

    filas = [row for row in indexed_run.rows if row["source_path"] == "00-resources/con_bom.md"]
    assert len(filas) >= 2  # >1536 bytes: several chunks, at least one with char_start > 0
    for row in filas:
        char_start = row["char_start"]
        char_end = row["char_end"]
        chunk_text = row["text"]
        assert isinstance(char_start, int)
        assert isinstance(char_end, int)
        assert isinstance(chunk_text, str)
        assert citation.verify_slice_identity(documento, char_start, char_end, chunk_text), (
            f"F1 identity broken in con_bom.md [{char_start}, {char_end})"
        )
    assert any(row["heading"] == "Nota con BOM" for row in filas), (
        "the BOM must not hide the initial ATX heading for later chunks"
    )


def test_heading_is_stored_as_null_for_files_without_hierarchy_d13(
    indexed_run: IndexedRun,
) -> None:
    """D13: `plano.txt` (no headings) writes `heading=null`; `nota.md` writes text."""
    plain_rows = [row for row in indexed_run.rows if row["source_path"] == "00-resources/plano.txt"]
    assert plain_rows
    assert all(row["heading"] is None for row in plain_rows)
    assert any(isinstance(row["heading"], str) and row["heading"] for row in indexed_run.rows), (
        "some row with a non-null parent heading (nota.md has ## sections)"
    )


def test_model_matches_configured_embedder_and_vector_dimension_is_384_m2(
    indexed_run: IndexedRun,
) -> None:
    """M2: `model` = configured id (ADR-006) and every vector measures 384 dims."""
    config = flow_config.load_config(indexed_run.vault)
    for row in indexed_run.rows:
        assert row["model"] == citation.model_id(config) == SAMPLE_MODEL
        embedding = row["embedding"]
        # 384 = real dims of SAMPLE_MODEL (no factory dims, ADR-020).
        assert len(embedding) == 384
    assert indexed_run.rows[0]["indexed_at"] is not None
    indexed_at = indexed_run.rows[0]["indexed_at"]
    assert isinstance(indexed_at, str)
    datetime.fromisoformat(indexed_at)  # readable ISO-8601, never null


# --- M3: zero LLM calls -----------------------------------------------------


def test_update_completes_with_outbound_network_blocked_m3(
    indexed_run: IndexedRun,
) -> None:
    """M3(b): the update completes with AF_INET/AF_INET6 blocked and not a single attempt."""
    assert indexed_run.update_completed, "update_blocking() failed with the network blocked"
    assert indexed_run.blocked_attempts == [], (
        f"there were {len(indexed_run.blocked_attempts)} network egress "
        f"attempts: {indexed_run.blocked_attempts[:5]}"
    )


def test_no_llm_client_modules_are_imported_during_indexing_m3(
    indexed_run: IndexedRun,
) -> None:
    """M3(a): after indexing, neither `litellm` nor `openai` nor `anthropic` is in `sys.modules`."""
    imported = sorted(name for name in sys.modules if name.split(".")[0] in LLM_MODULES)
    assert imported == []
    assert indexed_run.rows  # the run that imported no LLMs did write rows


# --- ANN + FTS indexes ----------------------------------------------------------


def test_ann_vector_index_and_fts_index_are_declared_on_the_table(
    indexed_run: IndexedRun,
) -> None:
    """Both indexes declared in the flow exist as LanceDB table indexes."""
    indices = asyncio.run(_list_indices(indexed_run.vault))
    names = {info.name for info in indices}
    assert "embedding" in names  # declare_vector_index(column="embedding")
    assert "text" in names  # declare_fts_index(column="text")
    by_name = {info.name: info for info in indices}
    assert "embedding" in list(by_name["embedding"].columns)
    assert "text" in list(by_name["text"].columns)


def test_vector_query_and_fts_query_both_return_rows(indexed_run: IndexedRun) -> None:
    """Both the vector (ANN) and the lexical (FTS) searches return rows over the table."""
    vector_hits, fts_hits = asyncio.run(_query_both_indexes(indexed_run.vault))
    assert vector_hits, "the vector query returned zero rows"
    assert fts_hits, "the FTS ('markdown') query returned zero rows"
    assert {hit["source_path"] for hit in fts_hits} <= EXPECTED_SOURCE_PATHS


# --- Schema contract (ChunkRow) --------------------------------------------


def test_chunk_row_has_exactly_the_ten_contract_fields() -> None:
    """`ChunkRow` exposes exactly the 10 fields of the T9/Phase 2 contract."""
    assert [field.name for field in fields(flow_models.ChunkRow)] == CONTRACT_FIELDS


def test_heading_field_is_nullable_and_citation_fields_are_not() -> None:
    """D13 at schema level: nullable `heading`; the 4 citation fields, non-null."""
    schema = asyncio.run(_schema_from_chunk_row())
    nullable = {name: column.nullable for name, column in schema.columns.items()}
    assert nullable["heading"] is True
    for field_name in ("source_path", "char_start", "char_end", "doc_kind"):
        assert nullable[field_name] is False, f"{field_name} must be non-null (D13)"

    hints = get_type_hints(flow_models.ChunkRow, include_extras=True)
    assert hints["heading"] == str | None


def test_embedding_dims_come_from_the_embedder_annotation_not_a_literal() -> None:
    """`Annotated[NDArray, EMBEDDER]`: the embedder resolves the dims (not a fixed 384)."""
    hints = get_type_hints(flow_models.ChunkRow, include_extras=True)
    annotation_args = get_args(hints["embedding"])
    assert annotation_args[0] is not None
    assert flow_models.EMBEDDER in annotation_args[1:]  # the anchor is the real ContextKey
    assert flow_models.EMBEDDER is flow_app.EMBEDDER  # a single key, shared with app


# --- E1: device and config provider -------------------------------------------


def test_embedder_is_built_with_the_configured_model_and_device_e1(
    indexed_run: IndexedRun,
) -> None:
    """E1/T6: the lifespan embedder loads the **stable path** `<slug>@<sha>` and `cpu`."""
    assert indexed_run.update_completed
    embedder = _embedder_from_default_env()
    model_path = flow_config.load_config(indexed_run.vault).embedding_model_path
    assert embedder.__coco_memo_key__() == (
        str(model_path),
        flow_config.DEFAULT_EMBEDDING_DEVICE,
        False,
    )


def test_apply_model_cache_env_runs_before_the_embedder_is_constructed() -> None:
    """AC: `apply_model_cache_env()` BEFORE building the embedder in the lifespan.

    The order is not observable at runtime (the embedder loads the model
    lazily, inside `embed()`), so it is asserted over the lifespan's source order — the only
    direct proof available.

    Known limitation (like its `test_elapsed_ms` sister): it inspects
    source TEXT — an equivalent refactor in another style (e.g.
    extracting the order to another module) would break this assert while runtime
    stays fine; if that happens the test is rewritten, not the AC order.
    **T6 applied that clause:** construction was extracted to the
    `_build_embedder` factory (per-provider Strategy), so the anchor moved from
    `SentenceTransformerEmbedder` to the CALL `_build_embedder(config)` —
    which stays AFTER `apply_model_cache_env` in the lifespan body,
    and the factory internally builds nothing before its own entry.
    **D-ATTEMPTS:** the call adds `timeout_seconds=flow_config.EMBED_TIMEOUT_SECONDS`;
    the anchor is the full call.
    """
    source = _lifespan_source()
    assert source.index("apply_model_cache_env") < source.index(
        "_build_embedder(config, timeout_seconds=flow_config.EMBED_TIMEOUT_SECONDS)"
    )


def test_model_cache_lands_outside_the_repo_never_in_the_payload(
    indexed_run: IndexedRun,
) -> None:
    """The temporary vault's model cache resolves OUTSIDE the repo (payload intact)."""
    models_link = indexed_run.vault / ".tepochcalli" / "models"
    assert models_link.is_symlink()
    assert models_link.resolve() == indexed_run.model_cache.resolve()
    assert os.environ["HF_HOME"] == str(models_link)
    assert os.environ["SENTENCE_TRANSFORMERS_HOME"] == str(models_link)
    payload_models = Path(__file__).parents[2] / "obsidian-workspace" / ".tepochcalli" / "models"
    assert not payload_models.exists()  # the model was never downloaded into the payload


def test_engine_state_default_lives_under_the_gitignored_db_dir_d14(
    indexed_run: IndexedRun,
) -> None:
    """D14: the engine's derived state lands in `db/` (gitignored), never in `flow/` (source).

    The `db/` gitignore rule is asserted by T2 (`.gitignore` → `…/.tepochcalli/db/`);
    here the PATH is anchored by code: co-located with LanceDB, a single
    `rm -r .tepochcalli/db/` rebuilds both (spec-rag-engine §Rollback).
    """
    assert flow_app.ENGINE_STATE_RELPATH == Path(".tepochcalli/db/cocoindex")
    assert flow_app.ENGINE_STATE_RELPATH.parts[:2] == (".tepochcalli", "db")
    assert flow_app.ENGINE_STATE_RELPATH.parent == flow_app.DB_RELPATH.parent
    # This run's update (no COCOINDEX_DB) materialized the state there:
    assert (indexed_run.vault / flow_app.ENGINE_STATE_RELPATH).exists()


def test_litellm_provider_wires_lifespan_with_lite_llm_embedder(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """T6 REVERSES the sense of this test: `provider = "litellm"` IS now wired.

    Before (Phase 1) the lifespan raised `EmbeddingProviderNotImplementedError`
    — T6 exists to lift that limitation. It now provides
    `LiteLLMEmbedder(model, api_key=…)` with the key from `env_name_api_key` read
    from the environment, with NO API call in the lifespan (the constructor is
    inert; the dim is discovered in `__coco_vector_schema__`, inside the update).
    `COCOINDEX_DB` is set to skip the builder stub's settings.
    """
    from cocoindex.ops.litellm import LiteLLMEmbedder  # lazy import: litellm is heavy

    monkeypatch.setenv(flow_app.VAULT_ROOT_ENV, str(tmp_path))
    monkeypatch.setenv("COCOINDEX_DB", str(tmp_path / "engine-state"))
    monkeypatch.setenv("TEPOCHCALLI_EMBED_API_KEY", "sk-t6-fake-key")
    config_dir = tmp_path / ".tepochcalli"
    config_dir.mkdir(parents=True)
    (config_dir / "tepochcalli.toml").write_text(
        '[embedding]\nprovider = "litellm"\nmodel = "openai/text-embedding-3-small"\n',
        encoding="utf-8",
    )
    builder = _RecordingBuilder()
    lifespan = flow_app.provide_resources(builder)
    asyncio.run(_advance_and_close(lifespan))  # RED: today it raises the old typed error

    embedders = [value for key, value in builder.provided if key is flow_app.EMBEDDER]
    assert len(embedders) == 1, "the lifespan must provide EXACTLY the embedder"
    embedder = embedders[0]
    assert isinstance(embedder, LiteLLMEmbedder)
    # Canonical memo key (installed source): (model, kwargs) — the key travels in kwargs.
    assert embedder.__coco_memo_key__() == (
        "openai/text-embedding-3-small",
        {"api_key": "sk-t6-fake-key"},
    )
    assert any(key is flow_app.LANCE_DB for key, _ in builder.provided), (
        "the LanceDB connection is provided BEFORE the embedder (lifespan order)"
    )


def _warm_model_cache() -> None:
    """Load the model ONCE with network allowed (afterwards: cache read only).

    Runs before blocking sockets —the env already points at the vault symlink—: on
    the first run it downloads ~470MB to the stable cache; on later ones it is
    just a local cache hit. Never re-downloads on successive runs.
    """
    from sentence_transformers import SentenceTransformer

    SentenceTransformer(SAMPLE_MODEL, device="cpu")


@contextlib.contextmanager
def _outbound_blocked(attempts: list[object]) -> Iterator[None]:
    """Blocks AF_INET/AF_INET6 `connect` recording each attempt (M3(b)).

    `HF_HUB_OFFLINE=1` is added so the HF client does not even ATTEMPT
    to contact (probe: loaded cache → 0 attempts); the socket patch is what
    would really forbid any other egress, including an LLM call.
    """
    real_connect = socket.socket.connect

    def _guard(self: socket.socket, address: object, *args: object, **kwargs: object) -> None:
        if self.family in (socket.AF_INET, socket.AF_INET6):
            attempts.append(address)
            raise OSError("T6 M3: salida de red bloqueada durante la indexación")
        return real_connect(self, address, *args, **kwargs)  # type: ignore[attr-defined]

    socket.socket.connect = _guard  # type: ignore[method-assign]
    old_offline = os.environ.get("HF_HUB_OFFLINE")
    os.environ["HF_HUB_OFFLINE"] = "1"
    try:
        yield
    finally:
        socket.socket.connect = real_connect  # type: ignore[method-assign]
        if old_offline is None:
            os.environ.pop("HF_HUB_OFFLINE", None)
        else:
            os.environ["HF_HUB_OFFLINE"] = old_offline


async def _read_all_rows(vault: Path) -> list[dict[str, object]]:
    """Read the complete `chunks` table from disk (post-update)."""
    connection = await lancedb.connect_async(str(_db_uri(vault)))
    table = await connection.open_table("chunks")
    arrow = await table.to_arrow()
    return arrow.to_pylist()


async def _list_indices(vault: Path) -> list[Any]:
    """List the indexes created over the `chunks` table."""
    connection = await lancedb.connect_async(str(_db_uri(vault)))
    table = await connection.open_table("chunks")
    return list(await table.list_indices())


async def _query_both_indexes(
    vault: Path,
) -> tuple[list[dict[str, Any]], list[dict[str, Any]]]:
    """ANN query (with a stored row's vector) and FTS (`markdown`)."""
    rows = await _read_all_rows(vault)
    assert rows, "there are no rows to query"
    query_vector = rows[0]["embedding"]
    connection = await lancedb.connect_async(str(_db_uri(vault)))
    table = await connection.open_table("chunks")
    vector_search = await table.search(query_vector, vector_column_name="embedding")
    vector_hits = await vector_search.limit(3).to_list()
    fts_search = await table.search("markdown", query_type="fts")
    fts_hits = await fts_search.limit(5).to_list()
    return vector_hits, fts_hits


def _db_uri(vault: Path) -> Path:
    """Return the vault's LanceDB base: `.tepochcalli/db/tepochcalli.lance` (§Target)."""
    return vault / ".tepochcalli" / "db" / "tepochcalli.lance"


class _RecordingBuilder:
    """Stub of `EnvironmentBuilder` recording resources and the exception handler.

    T6: the litellm lifespan NO LONGER fails earlier, so the stub must cover the
    complete step (including `set_exception_handler`).
    """

    def __init__(self) -> None:
        self.provided: list[tuple[object, object]] = []
        self.exception_handler: object | None = None

    def provide(self, key: object, value: object) -> None:
        self.provided.append((key, value))

    def set_exception_handler(self, handler: object) -> None:
        self.exception_handler = handler


async def _advance_and_close(lifespan: AsyncIterator[None]) -> None:
    """Run the lifespan's first step (setup) as the engine would and closes it.

    Close IN THE SAME `asyncio.run` as the advance (T6): the async gen leaves
    provided resources (lancedb connection) hanging from the advance loop; closing it
    in the same loop avoids crossed finalizers. Before T6 it was only used on
    the error path (which exhausted the gen) — the SUCCESS path requires the
    explicit close.
    """
    await lifespan.__anext__()
    await lifespan.aclose()


def _lifespan_source() -> str:
    """Lifespan source, for the cache→embedder order assertion."""
    return inspect.getsource(flow_app.provide_resources)


def _embedder_from_default_env() -> SentenceTransformerEmbedder:
    """Real Environment embedder that ran the update (E1).

    `default_env()` is async in cocoindex==1.0.25 and the environment already lives in its
    background loop (started by the update): awaiting it is idempotent.
    """

    async def _get_embedder() -> SentenceTransformerEmbedder:
        environment = await coco.default_env()
        return environment.get_context(flow_app.EMBEDDER)

    return asyncio.run(_get_embedder())


async def _schema_from_chunk_row() -> lancedb.TableSchema[flow_models.ChunkRow]:
    """Return `ChunkRow`'s LanceDB schema with a substitute embedder (outside the engine)."""

    class _FixedProvider:
        async def __coco_vector_schema__(self) -> VectorSchema:
            return VectorSchema(dtype=np.dtype(np.float32), size=384)

    return await lancedb.TableSchema.from_class(
        flow_models.ChunkRow,
        primary_key=["id"],
        column_specs={"embedding": _FixedProvider()},
    )
