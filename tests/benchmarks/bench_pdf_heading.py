r"""Bench of D54's impact: the PDF citation **without `heading`** — Phase 6 T10 (TD-27).

It measures the **two layers** D54 mixes, because they are different things and only one can
be changed with an ADR:

1. **Policy layer (our code).** `parsers._to_document_chunk` forces
`heading=None` for every extracted `doc_kind` (`if kind in SOURCE_OFFSETS_DOC_KINDS
else None`). There the fraction of citations without a heading is **1.0 by construction**, not
by the corpus: it is still counted (`chunks_with_heading`) so the 1.0 stays
measured, not asserted.
2. **Extraction layer (markitdown).** If markitdown's extract **contains no
ATX lines** (`#`, `##`…), reverting D54 in code would produce not a single heading:
the cost would belong to the extractor, not the policy. This is what discriminates, and it is
measured with the DOMAIN'S OWN scanner (`citation.HeadingScanner`), not with a
private regex: `headings_in_extract` is what `heading_before` would return if the
policy allowed it.

Also, for a query whose only material is a PDF (`--phase query`), it publishes
the real fields left to the agent: `source_path`, `doc_kind`, `heading`,
`char_start`/`char_end`, `offsets_ref`, `score` and the persisted `text`.

Protocol (docs/TRD.md §6.1; method published with the figure, D-P6-7):

* In-process extraction with `MarkItDown().convert(path).markdown` (`markitdown==0.1.9`,
the payload's extractor, not an imitation).
* Chunking with the real pipeline (`parsers.chunk_document`, 1536/192 bytes, D11).
* `headings_in_extract` = transitions of the domain scanner line by line (O(n):
the `HeadingScanner` cursor is incremental and only advances).
* `query` = real index in a temporary vault (model cached by `link_model_cache`,
offline), `refresh_blocking()` + `LanceDBChunkReader.search(top_k=5)` — the exact
server path, with no IPC — plus the F1 identity re-verified per result.

Phases (one foreground call per phase; nothing in the background)::

just python-bench-pdf-heading --phase extract --pdf tests/fixtures/pdf/16-pages.pdf
just python-bench-pdf-heading --phase corpus-sample --n 20
just python-bench-pdf-heading --phase query --pdf tests/fixtures/pdf/16-pages.pdf \
    --query “…”
just python-bench-pdf-heading --phase report

Each phase writes `<WORK_DIR>/<phase>-<slug>.json`; `report` joins them. Does not run in CI
(not `test_*`). Does not touch `obsidian-workspace/.tepochcalli/{db,models}` nor the payload:
the vault is temporary under `--dir` and deleted unless `--keep`.
"""

from __future__ import annotations

import argparse
import asyncio
import json
import os
import re
import shutil
import sys
import time
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from model_cache import link_model_cache, offline_env, resolve_model_cache  # noqa: E402

REPO_ROOT = Path(__file__).resolve().parents[2]
FIXTURES_PDF = REPO_ROOT / "tests" / "fixtures" / "pdf"
PAYLOAD_FLOW = REPO_ROOT / "obsidian-workspace" / ".tepochcalli" / "flow"
DEFAULT_DIR = Path("/tmp/opencode/phase6-t10")
DEFAULT_CORPUS_SAMPLE = Path("/tmp/opencode/phase6-corpus/00-Resources/pdfs")
DEFAULT_N = 20
TOP_K = 5

# Line shaped like a numbered section (“2.3 Result measures”): the precision
# that DOES survive in the extracted text even though the `heading` field is null.
_SECTION_LINE = re.compile(r"^\s{0,6}\d{1,3}(?:\.\d{1,3}){0,3}\.?\s+\S")

# Setext underline (`===` / `---` on its own line): hierarchy our scanner
# (ATX only, documented limitation) does not recognize. Counted so as not to overclaim that
# the extractor delivers no hierarchy at all.
_SETEXT_LINE = re.compile(r"^ {0,3}(?:=+|-{2,})\s*$")


def _vm_hwm_kib() -> int:
    """Peak RSS of the process (`VmHWM` of the kernel, not a sampling)."""
    for line in Path("/proc/self/status").read_text().splitlines():
        if line.startswith("VmHWM:"):
            return int(line.split()[1])
    return 0


def _host_block() -> dict[str, Any]:
    """Host and method, so the figure travels with its provenance (D-P6-7)."""
    return {
        "host": {
            "cpus": os.cpu_count(),
            "rss_peak_kib": _vm_hwm_kib(),
            "python": sys.version.split()[0],
        },
        "method": {
            "extractor": "markitdown==0.1.9 MarkItDown().convert(path).markdown",
            "chunker": "parsers.chunk_document (1536/192 bytes, D11)",
            "heading_scanner": "citation.HeadingScanner (the pipeline's own, not a regex)",
        },
        "generated_at": datetime.now(UTC).isoformat(timespec="seconds"),
    }


def _extract(path: Path) -> tuple[str, float]:
    """Extract with markitdown (the real extractor) and returns (text, ms)."""
    from markitdown import MarkItDown

    started = time.monotonic()
    text = MarkItDown().convert(path).markdown
    return text, round((time.monotonic() - started) * 1000, 1)


def _headings_in(text: str) -> list[dict[str, Any]]:
    """Headings the domain would derive over `text` if the policy let them through.

    Uses `HeadingScanner` (the same cursor as `chunk_document`), advancing line by line:
    a transition of the returned value is an ATX line the scanner recognizes.
    """
    from tepochcalli_flow.citation import HeadingScanner

    scanner = HeadingScanner(text)
    found: list[dict[str, Any]] = []
    previous: str | None = None
    offset = 0
    for line in text.splitlines(keepends=True):
        offset += len(line)
        heading = scanner.heading_before(offset)
        if heading is not None and heading != previous:
            found.append({"char_start": offset - len(line), "heading": heading})
            previous = heading
    return found


def _headings_per_chunk(text: str, chunks: list[Any]) -> int:
    """Chunks that would have a heading if the policy did NOT force `None` on extracted ones.

    It is D54's exact delta at the code layer: `heading_before` over the
    extract, without the `doc_kind` gate of `parsers._to_document_chunk`.
    """
    from tepochcalli_flow.citation import HeadingScanner

    scanner = HeadingScanner(text)
    return sum(1 for chunk in chunks if scanner.heading_before(chunk.char_start) is not None)


def _analyse(path: Path, source_path: str) -> dict[str, Any]:
    """Analyzes a PDF: extraction, available headings, chunks and remaining precision."""
    from tepochcalli_flow.parsers import chunk_document

    text, extract_ms = _extract(path)
    headings = _headings_in(text)
    chunks = chunk_document(text, source_path)
    if_policy_allowed = _headings_per_chunk(text, chunks)
    sections = [line.strip() for line in text.splitlines() if _SECTION_LINE.match(line)]
    lines = text.splitlines()
    setext = [
        f"{lines[i - 1].strip()[:40]} ← {lines[i].strip()}"
        for i in range(1, len(lines))
        if _SETEXT_LINE.match(lines[i]) and lines[i - 1].strip()
    ]
    return {
        "pdf": str(path),
        "bytes": path.stat().st_size,
        "extract_ms": extract_ms,
        "chars": len(text),
        "lines": len(text.splitlines()),
        "page_breaks": text.count("\x0c"),
        "headings_in_extract": len(headings),
        "headings_sample": headings[:5],
        "numbered_section_lines": len(sections),
        "numbered_section_sample": sections[:5],
        "setext_candidates": len(setext),
        "setext_sample": setext[:3],
        "chunks": len(chunks),
        "chunks_with_heading": sum(1 for chunk in chunks if chunk.heading is not None),
        "chunks_with_heading_if_policy_allowed": if_policy_allowed,
        "distinct_headings_in_chunks": len(
            {chunk.heading for chunk in chunks if chunk.heading is not None}
        ),
        "first_chunk": chunks[0].text[:120] if chunks else "",
    }


def _phase_extract(paths: list[Path], work: Path) -> int:
    """`extract`: one record per PDF, in the parent (no children: in-process markitdown)."""
    for path in paths:
        record = {**_host_block(), "phase": "extract", **_analyse(path, path.name)}
        _emit(record, f"extract-{path.stem}", work)
    return 0


def _phase_corpus_sample(directory: Path, n: int, work: Path) -> int:
    """`corpus-sample`: n PDFs of the T1 corpus (first n in lexicographic order)."""
    pdfs = sorted(p for p in directory.glob("*.pdf"))[:n]
    if not pdfs:
        raise SystemExit(f"no PDFs in {directory}")
    records = [_analyse(path, path.name) for path in pdfs]
    totals = {
        "pdfs": len(records),
        "chunks": sum(r["chunks"] for r in records),
        "chunks_with_heading": sum(r["chunks_with_heading"] for r in records),
        "pdfs_with_headings_in_extract": sum(1 for r in records if r["headings_in_extract"]),
        "page_breaks": sum(r["page_breaks"] for r in records),
        "numbered_section_lines": sum(r["numbered_section_lines"] for r in records),
    }
    _emit(
        {
            **_host_block(),
            "phase": "corpus-sample",
            "directory": str(directory),
            "selection": f"first {n} in lexicographic order",
            "totals": totals,
            "per_file": records,
        },
        "corpus-sample",
        work,
    )
    return 0


def _measure_env(vault: Path) -> None:
    """Env of the query phase: temporary vault + model cache + offline."""
    from tepochcalli_flow.app import VAULT_ROOT_ENV

    models = vault / ".tepochcalli" / "models"
    os.environ[VAULT_ROOT_ENV] = str(vault)
    os.environ["HF_HOME"] = str(models)
    os.environ["SENTENCE_TRANSFORMERS_HOME"] = str(models)
    os.environ.update(offline_env(resolve_model_cache()))
    os.environ.pop("COCOINDEX_DB", None)


def _phase_query(pdf: Path, query: str, work: Path) -> int:
    """`query`: indexes a vault whose ONLY material is the PDF and returns the citations."""
    from tepochcalli_flow import app as flow_app
    from tepochcalli_flow.adapters.lancedb_reader import LanceDBChunkReader
    from tepochcalli_flow.citation import doc_kind_for, verify_slice_identity
    from tepochcalli_flow.config import load_config
    from tepochcalli_flow.layout import DB_RELPATH
    from tepochcalli_mcp.backend import _read_embedder

    vault = work / "vault-single-pdf"
    if vault.exists():
        shutil.rmtree(vault)
    resources = vault / "00-resources"
    resources.mkdir(parents=True)
    shutil.copy2(pdf, resources / pdf.name)
    models_link = link_model_cache(vault, resolve_model_cache())
    _measure_env(vault)

    report = flow_app.refresh_blocking()
    if report.locked or report.indexed != 1:
        raise SystemExit(f"unexpected refresh: {report}")

    config = load_config(vault)
    config.apply_model_cache_env()
    reader = LanceDBChunkReader(vault / DB_RELPATH, embed=_read_embedder(config))
    chunks = asyncio.run(reader.search(query, TOP_K))

    extract, _ = _extract(pdf)
    citations = []
    for chunk in chunks:
        citations.append(
            {
                "source_path": chunk.source_path,
                "doc_kind": doc_kind_for(chunk.source_path),
                "heading": chunk.heading,
                "char_start": chunk.char_start,
                "char_end": chunk.char_end,
                "offsets_ref": chunk.offsets_ref,
                "score": round(chunk.score, 6),
                "text_head": chunk.text[:100].replace("\n", " "),
                "f1_ok": verify_slice_identity(
                    extract, chunk.char_start, chunk.char_end, chunk.text
                ),
            }
        )
    _emit(
        {
            **_host_block(),
            "phase": "query",
            "pdf": str(pdf),
            "vault": str(vault),
            "models_cache": str(models_link.resolve()),
            "query": query,
            "top_k": TOP_K,
            "refresh": {
                "scanned": report.scanned,
                "indexed": report.indexed,
                "elapsed_ms": report.elapsed_ms,
            },
            "citations": citations,
            "distinct_source_paths": len({c["source_path"] for c in citations}),
            "citations_with_heading": sum(1 for c in citations if c["heading"] is not None),
            "f1_ok": sum(1 for c in citations if c["f1_ok"]),
        },
        "query",
        work,
    )
    return 0


def _phase_report(work: Path) -> int:
    """`report`: joins the phases' JSON into a single archivable document."""
    files = [p for p in sorted(work.glob("*.json")) if p.name != "pdf-heading.json"]
    if not files:
        raise SystemExit(f"no JSON in {work}; run the phases first")
    merged = {"phases": [json.loads(path.read_text(encoding="utf-8")) for path in files]}
    target = work / "pdf-heading.json"
    target.write_text(json.dumps(merged, indent=1, ensure_ascii=False), encoding="utf-8")
    print(json.dumps({"merged": str(target), "phases": len(files)}))
    return 0


def _write_docx(path: Path) -> None:
    """Minimal `.docx` with Heading1/Heading2 (the case where markitdown DOES emit `#`).

    No dependencies (zipfile + hand-made OOXML): the same shape used by
    `tests/e2e/test_format_matrix.py` for the `docx` cell.
    """
    import zipfile

    prose = (
        "Prosa introductoria del informe con texto citable, deliberadamente larga para "
        "que el splitter canonico de 1536 bytes produzca varios chunks y la seccion se "
        "pueda citar por su heading igual que en un markdown. "
    ) * 8
    document = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">'
        "<w:body>"
        '<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr>'
        "<w:r><w:t>Informe Trimestral</w:t></w:r></w:p>"
        f"<w:p><w:r><w:t>{prose}</w:t></w:r></w:p>"
        '<w:p><w:pPr><w:pStyle w:val="Heading2"/></w:pPr>'
        "<w:r><w:t>Resultados</w:t></w:r></w:p>"
        f"<w:p><w:r><w:t>{prose}</w:t></w:r></w:p>"
        "</w:body></w:document>"
    )
    types = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
        '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.'
        'relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>'
        '<Override PartName="/word/document.xml" ContentType="application/vnd.'
        'openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>'
    )
    rels = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
        '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/'
        'relationships/officeDocument" Target="word/document.xml"/></Relationships>'
    )
    with zipfile.ZipFile(path, "w") as archive:
        archive.writestr("[Content_Types].xml", types)
        archive.writestr("_rels/.rels", rels)
        archive.writestr("word/document.xml", document)


def _emit(record: dict[str, Any], slug: str, work: Path) -> None:
    """Print the record and archives it at `<WORK_DIR>/<phase>-<slug>.json`."""
    work.mkdir(parents=True, exist_ok=True)
    (work / f"{record['phase']}-{slug}.json").write_text(
        json.dumps(record, indent=1, ensure_ascii=False), encoding="utf-8"
    )
    print(json.dumps(record, ensure_ascii=False))


def main() -> int:
    """CLI: one phase per call, in the foreground."""
    parser = argparse.ArgumentParser(
        description="D54/TD-27: impact of the PDF citation without heading"
    )
    parser.add_argument(
        "--phase", required=True, choices=["extract", "corpus-sample", "query", "report"]
    )
    parser.add_argument("--pdf", action="append", default=[], help="PDF to analyse (repeatable)")
    parser.add_argument(
        "--dir", default=str(DEFAULT_DIR), help="work dir (btrfs, outside the repo)"
    )
    parser.add_argument("--corpus", default=str(DEFAULT_CORPUS_SAMPLE))
    parser.add_argument("--n", type=int, default=DEFAULT_N)
    parser.add_argument("--query", default="¿de qué trata el documento?")
    parser.add_argument(
        "--docx", action="store_true", help="generates and analyses a .docx with Heading1/Heading2"
    )
    args = parser.parse_args()

    work = Path(args.dir)
    if args.phase == "extract":
        paths = [Path(p) for p in args.pdf] or sorted(FIXTURES_PDF.glob("*-pages.pdf"))
        if args.docx:
            work.mkdir(parents=True, exist_ok=True)
            path = work / "informe-heading.docx"
            _write_docx(path)
            paths.append(path)
        return _phase_extract(paths, work)
    if args.phase == "corpus-sample":
        return _phase_corpus_sample(Path(args.corpus), args.n, work)
    if args.phase == "query":
        if not args.pdf:
            raise SystemExit("--phase query requires --pdf")
        return _phase_query(Path(args.pdf[0]), args.query, work)
    return _phase_report(work)


if __name__ == "__main__":
    raise SystemExit(main())
