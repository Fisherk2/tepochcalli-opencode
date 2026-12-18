"""CLI verifier of the read port — M4 “queryable row” (T9).

Closes the Phase 1 gate “rows in LanceDB queryable with `{source_path,
heading, char_start, char_end}`” (tasks/todo.md → CP-C / M4) and the T9 AC
“executable CLI verifier”: opens the DB of a REAL vault passed as an argument,
counts the rows of `chunks`, runs a sample hybrid ANN+FTS query
and prints the cited chunks with their score.

**Read-only.** The whole surface used (`connect_async`, `open_table`,
`count_rows`, hybrid search) is read-only; the T9 test snapshots
`<vault>/.tepochcalli/db/` before/after this run and asserts nothing
changed. It never writes to the vault nor to the index (the index is derived and
rebuildable — spec-rag-engine §Rollback—, but even so never a single byte of it
is touched).

Usage:

    python -m tepochcalli_flow.verify <vault_root> [--query TEXT]
        [--top-k N] [--path-filter GLOB] [--spot-check N]

`--spot-check N` (TD-13) samples up to N rows and re-verifies the F1 identity
(`text[char_start:char_end] == chunk.text`) against the LIVE FILE: `source`
slices the original, `extract` re-extracts the document with markitdown (D50). If
some citation no longer reproduces its text —external edit after
indexing, TD-4— it publishes the rate and exits with code 1.

The query vector is produced by the SAME configured embedder of the vault
(`tepochcalli.toml` → `[embedding]`), mounted by
`adapters.lancedb_reader.build_reader`. Exits with code 2 if the DB does not exist
(it never creates it: if the path is missing, the user has not indexed yet) and 3 if the DB
exists but the table/index fails (half-done indexing or broken schema).
"""

from __future__ import annotations

import argparse
import asyncio
import sys
from pathlib import Path
from typing import Final

from .adapters.lancedb_reader import LanceDBChunkReader, build_reader
from .citation import OFFSETS_REF_SOURCE, verify_slice_identity
from .config import load_config
from .layout import DB_RELPATH
from .parsers import ExtractionError, extract_text
from .ports import CitedChunk

EXIT_OK: Final = 0
EXIT_NO_DB: Final = 2
"""Exit code when the vault has no index — no traceback."""
EXIT_DB_BROKEN: Final = 3
"""Exit when the DB exists but the index/table fails (broken schema, halfway
indexed): distinct from 2 to tell “no index yet” from “index exists but
unusable”. Actionable message on stderr, no traceback."""
EXIT_SPOT_BROKEN: Final = 1
"""Exit when `--spot-check` finds non-reproducible citations (TD-13).

The index exists and was read, but at least one citation no longer reproduces its text
against the LIVE file (edited by another app, deleted or differently re-extracted):
the citation is structurally valid and false — direct damage to criterion 5.
"""


def main(argv: list[str] | None = None) -> int:
    """Run the verifier entrypoint: parse args, verify the vault and cite chunks."""
    parser = argparse.ArgumentParser(
        prog="python -m tepochcalli_flow.verify",
        description=(
            "Verificador de lectura (T9/M4): cuenta filas de `chunks` en el vault "
            "y ejecuta una búsqueda híbrida ANN+FTS imprimiendo los chunks citados. "
            "SOLO LEE — nunca escribe en el vault ni en el índice."
        ),
    )
    parser.add_argument("vault_root", type=Path, help="Raíz del vault (contiene .tepochcalli/)")
    parser.add_argument(
        "--query",
        default="citas y offsets de carácter",
        help="Consulta de ejemplo (default: 'citas y offsets de carácter')",
    )
    parser.add_argument(
        "--top-k",
        type=int,
        default=5,
        help="Número de chunks citados a devolver (default: 5)",
    )
    parser.add_argument(
        "--path-filter",
        default=None,
        help="Glob relativo al vault, p. ej. '00-resources/sub/**/*.md' (opcional)",
    )
    parser.add_argument(
        "--spot-check",
        type=int,
        default=None,
        metavar="N",
        help=(
            "Re-verifica la identidad F1 de hasta N filas muestreadas contra el "
            "archivo vivo (TD-13); exit 1 si alguna cita ya no reproduce su texto"
        ),
    )
    args = parser.parse_args(argv)
    if args.top_k < 1:
        parser.error(f"--top-k debe ser >= 1, recibido: {args.top_k}")
    if args.spot_check is not None and args.spot_check < 1:
        parser.error(f"--spot-check debe ser >= 1, recibido: {args.spot_check}")

    vault_root: Path = args.vault_root.resolve()
    db_uri = vault_root / DB_RELPATH
    if not db_uri.exists():
        print(
            f"ERROR: la base LanceDB no existe en {db_uri} — el vault aún no indexó "
            "(corre `app.update_blocking()` o `cocoindex update` sobre el flow primero)",
            file=sys.stderr,
        )
        return EXIT_NO_DB

    try:
        reader = build_reader(vault_root)
    except FileNotFoundError as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return EXIT_DB_BROKEN
    config = load_config(vault_root)  # for the print: building the embedder is the expensive part

    try:
        rows = asyncio.run(reader.count_rows())
    except Exception as exc:  # noqa: BLE001  # CLI boundary: lance/schema/IO count the same
        print(
            f"ERROR: la DB existe ({db_uri}) pero la tabla 'chunks' no se pudo leer — "
            f"el índice está a medio indexar o el esquema cambió: {exc}\n"
            "(borra .tepochcalli/db/ y reconstruye el índice con `app.update_blocking()`)",
            file=sys.stderr,
        )
        return EXIT_DB_BROKEN
    print(f"Vault:  {vault_root}")
    print(f"DB:     {db_uri} (solo lectura)")
    print(f"Modelo: {config.embedding.model} @ {config.embedding.device}")
    print(f"Filas en `chunks`: {rows}")

    try:
        results = asyncio.run(reader.search(args.query, args.top_k, args.path_filter))
    except Exception as exc:  # noqa: BLE001  # CLI boundary, same policy as count_rows
        print(
            f"ERROR: la búsqueda sobre 'chunks' falló (índice roto o esquema inesperado): {exc}",
            file=sys.stderr,
        )
        return EXIT_DB_BROKEN
    print(f"\nConsulta: {args.query!r} (top_k={args.top_k}, path_filter={args.path_filter!r})")
    print(f"Chunks citados: {len(results)}")
    for position, chunk in enumerate(results, start=1):
        _print_chunk(position, vault_root, chunk)
    if args.spot_check is not None:
        return _run_spot_check(vault_root, reader, args.spot_check)
    return EXIT_OK


def _live_identity(vault_root: Path, chunk: CitedChunk) -> str | None:
    """Re-verifies the F1 identity against the LIVE file (TD-13); `None` if it reproduces.

    `offsets_ref == "source"` slices the ORIGINAL file (md/markdown/txt);
    `"extract"` slices the text markitdown extracts TODAY from the binary (D50) —
    the binary is never a citation space. Returns the failure severity:
    `MISSING` if the file is no longer there, `BROKEN` if the slice does not reproduce
    `text` or extraction fails. Never raises: a broken citation is the finding,
    not a verifier crash.
    """
    path = vault_root / chunk.source_path
    if not path.is_file():
        return "MISSING"
    if chunk.offsets_ref == OFFSETS_REF_SOURCE:
        return None if _source_identity(vault_root, chunk) else "BROKEN"
    try:
        text = extract_text(path)
    except (OSError, ValueError, ExtractionError):
        return "BROKEN"
    if verify_slice_identity(text, chunk.char_start, chunk.char_end, chunk.text):
        return None
    return "BROKEN"


def _source_identity(vault_root: Path, chunk: CitedChunk) -> bool:
    """Read the ORIGINAL and verifies the F1 identity; `False` if the read fails.

    Impossible read (missing, unreadable or non-UTF-8 file) ⇒ `False`: the
    citation is not reproducible (TD-13). Each caller translates the failure to its
    own severity: `slice=BROKEN` in `_print_chunk`'s print and
    `MISSING`/`BROKEN` in the spot-check — never an exception to the user.
    """
    try:
        original = (vault_root / chunk.source_path).read_text(encoding="utf-8")
    except (OSError, ValueError):
        return False
    return verify_slice_identity(original, chunk.char_start, chunk.char_end, chunk.text)


def _run_spot_check(vault_root: Path, reader: LanceDBChunkReader, requested: int) -> int:
    """Sample up to `requested` rows and publishes the reproducible-citation rate (TD-13)."""
    rows = asyncio.run(reader.sample_rows(requested))
    print(f"\nSpot-check (TD-13): {len(rows)} filas muestreadas (pide {requested})")
    broken = 0
    for chunk in rows:
        severity = _live_identity(vault_root, chunk)
        if severity is not None:
            broken += 1
        print(
            f"  [{severity or 'OK'}] {chunk.source_path} offsets_ref={chunk.offsets_ref} "
            f"[{chunk.char_start}, {chunk.char_end})"
        )
    reproducible = len(rows) - broken
    rate = 100.0 * reproducible / len(rows) if rows else 100.0
    print(f"Tasa de citas reproducibles: {reproducible}/{len(rows)} ({rate:.1f}%) — {broken} rotas")
    return EXIT_SPOT_BROKEN if broken else EXIT_OK


def _source_slice_ok(vault_root: Path, chunk: CitedChunk) -> bool | None:
    """Check the F1 identity against the ORIGINAL (or `None` if not applicable).

    `source_path` is vault-relative (D41), so the original resolves
    as `vault_root / source_path` — never `vault_root / 00-resources / …`.
    Only applies to `offsets_ref == "source"`; an extracted binary is not a citation
    space (D50) ⇒ `None` (`slice=n/a` in the print). A read failure
    returns `False`: the citation is not reproducible and the verifier must
    say so (`_source_identity`).
    """
    if chunk.offsets_ref != OFFSETS_REF_SOURCE:
        return None
    return _source_identity(vault_root, chunk)


def _print_chunk(position: int, vault_root: Path, chunk: CitedChunk) -> None:
    """Print a cited chunk with the seven frozen fields of §search."""
    slice_ok = _source_slice_ok(vault_root, chunk)
    slice_label = "n/a" if slice_ok is None else ("OK" if slice_ok else "BROKEN")
    print(f"\n[{position}] score={chunk.score:.4f}")
    print(f"    source_path={chunk.source_path}")
    print(f"    heading={chunk.heading!r}")
    print(f"    [char_start={chunk.char_start}, char_end={chunk.char_end}]")
    print(f"    offsets_ref={chunk.offsets_ref}")
    print(f"    slice={slice_label}")
    print(f"    text={chunk.text!r}")


if __name__ == "__main__":
    sys.exit(main())
