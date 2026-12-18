"""Reproducible scale corpus with manifest (Phase 6, T1).

A single deterministic generator of **10 000 md notes** (10 subdirs × 1 000) and
**1 000 valid 1-page PDFs** (computed xref, extractable text via
markitdown) under `root/00-resources/`, plus the `corpus-manifest.json` manifest
at the corpus root (outside the indexable root).

Why it exists
-------------
The scale bench (`tests/benchmarks/bench_delta_scale.py`) already knew how to generate
this corpus, but deleted it at the end and left no verifiable trace. Phase 6
needs the SAME corpus twice (criteria 3 and 6) and to be able to prove it is the
same byte for byte: hence the manifest (sha256 per file + tree hash) and
reuse without re-indexing.

Contract
--------
* `materialize(root, md_count=, pdf_count=, seed=)` — writes the corpus and its
manifest; returns the `Manifest`.
* `verify(root, manifest)` — list of discrepancies (empty = OK).
* `materialize_or_verify(...)` — reuses the corpus if the manifest verifies and
**raises** if it does not: an altered corpus is not regenerated silently.

Never deletes anything it did not write itself, and never touches
`obsidian-workspace/.tepochcalli/{db,models}` (materializes only under `root`).
It remains a measurement tool: it is not a `test_*` and does not enter `just ci`.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import random
import time
from dataclasses import asdict, dataclass
from pathlib import Path
from typing import Any

RESOURCES_DIR = "00-resources"
"""Indexable vault root: the manifest stays OUTSIDE so it is not indexed."""

MANIFEST_NAME = "corpus-manifest.json"
"""Manifest name, relative to the corpus root."""

GENERATOR_VERSION = "1"
"""Mandatory bump if the generated content changes (invalidates manifests)."""

DEFAULT_SEED = 20261103
DEFAULT_MD_FILES = 10_000
DEFAULT_PDF_FILES = 1_000
MD_PER_SUBDIR = 1_000

WORDS = (
    "notas citas offsets índice lancedb cocoindex chunking vault obsidian "
    "recursos agente flujo delta refresh incremental heading párrafo "
    "documento texto fuente confianza percentil latencia presupuesto parser "
    "tablas unicode identidad fila tabla índice ann fts benchmark escala "
).split()

PDF_WORDS = (
    "brisa orfandad oficina temblor rincon laurel noria aldeas comercio "
    "tablas escala nota credito inviernos nieblas arboles cortijo "
).split()
"""ASCII vocabulary of the PDF body: Helvetica + `Tj` with no escaping or weird encoding."""


@dataclass(frozen=True)
class CorpusFile:
    """One manifest entry: corpus-root-relative path + its hash."""

    path: str
    sha256: str
    bytes: int
    kind: str


@dataclass(frozen=True)
class Manifest:
    """Corpus value object: immutable, with no timestamps or absolute paths."""

    seed: int
    generator_version: str
    files: tuple[CorpusFile, ...]

    @property
    def tree_sha256(self) -> str:
        """Tree hash: sha256 of the sorted `<sha256>  <path>` lines."""
        ordered = sorted(self.files, key=lambda entry: entry.path)
        lines = "".join(f"{entry.sha256}  {entry.path}\n" for entry in ordered)
        return hashlib.sha256(lines.encode("utf-8")).hexdigest()

    def to_dict(self) -> dict[str, Any]:
        """Complete serializable shape (includes totals and tree hash)."""
        ordered = sorted(self.files, key=lambda entry: entry.path)
        return {
            "files": [asdict(entry) for entry in ordered],
            "generator_version": self.generator_version,
            "seed": self.seed,
            "totals": {
                "bytes": sum(entry.bytes for entry in ordered),
                "files": len(ordered),
                "md": sum(1 for entry in ordered if entry.kind == "md"),
                "pdf": sum(1 for entry in ordered if entry.kind == "pdf"),
            },
            "tree_sha256": self.tree_sha256,
        }

    def canonical_json(self) -> str:
        """Canonical JSON: `sort_keys=True`, no spaces ⇒ the same corpus gives the same text."""
        return json.dumps(self.to_dict(), sort_keys=True, separators=(",", ":"))

    @classmethod
    def from_dict(cls, data: dict[str, Any]) -> Manifest:
        """Rebuilds the manifest read from `corpus-manifest.json`."""
        return cls(
            seed=int(data["seed"]),
            generator_version=str(data["generator_version"]),
            files=tuple(CorpusFile(**entry) for entry in data["files"]),
        )


def corpus_text(i: int, rng: random.Random) -> str:
    """Deterministic SMALL body (~0.5-1.2 KB ⇒ 1 chunk with the 1536/192 split)."""
    target = rng.randint(500, 1_100)
    title = f"Nota {i:05d}"
    lines = [f"# {title}", ""]
    size = len(title) + 4
    while size < target:
        body = " ".join(rng.choice(WORDS) for _ in range(rng.randint(30, 60)))
        body = body[0].upper() + body[1:] + "."
        lines.append(body)
        lines.append("")
        size += len(body) + 4
    return "\n".join(lines)


def _minimal_pdf(title: str, body_lines: list[str]) -> bytes:
    """Build a VALID 1-page PDF (correct xref, computed offsets) — not an empty dummy.

    No new dependencies: the minimal PDF-1.4 objects a real extractor
    (pdfminer via markitdown) parses with extractable text in `contents`.
    The vocabulary uses ASCII only, with no `(`/`)` ⇒ no escaping in `Tj`.
    """
    content = b"BT\n/F1 12 Tf\n72 720 Td\n"
    content += b"".join(f"({line}) Tj\n0 -14 Td\n".encode("ascii") for line in body_lines)
    content += b"ET"
    objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        (
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] "
            b"/Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>"
        ),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
        b"<< /Length %d >>\nstream\n" % len(content) + content + b"\nendstream",
    ]
    out = bytearray(b"%PDF-1.4\n")
    offsets = []
    for i, obj in enumerate(objects, 1):
        offsets.append(len(out))
        out += b"%d 0 obj\n" % i + obj + b"\nendobj\n"
    xref_pos = len(out)
    out += b"xref\n0 %d\n0000000000 65535 f \n" % (len(objects) + 1)
    for off in offsets:
        out += b"%010d 00000 n \n" % off
    out += b"trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n" % (
        len(objects) + 1,
        xref_pos,
    )
    return bytes(out)


def materialize(root: Path, *, md_count: int, pdf_count: int, seed: int) -> Manifest:
    """Materializes the deterministic corpus under `root` and writes its manifest."""
    files: list[CorpusFile] = []
    resources = root / RESOURCES_DIR
    rng = random.Random(seed)
    for i in range(md_count):
        sub = resources / f"notas-{i // MD_PER_SUBDIR:02d}"
        if i % MD_PER_SUBDIR == 0:
            sub.mkdir(parents=True, exist_ok=True)
        payload = corpus_text(i, rng).encode("utf-8")
        files.append(_write(sub / f"nota-{i:05d}.md", payload, root, "md"))

    if pdf_count:
        (resources / "pdfs").mkdir(parents=True, exist_ok=True)
    for i in range(pdf_count):
        rng_pdf = random.Random(seed + i)
        title = f"Informe PDF {i:05d}"
        lines = [title, *[rng_pdf.choice(PDF_WORDS).capitalize() for _ in range(5)]]
        payload = _minimal_pdf(title, lines)
        files.append(_write(resources / "pdfs" / f"informe-{i:05d}.pdf", payload, root, "pdf"))

    manifest = Manifest(seed=seed, generator_version=GENERATOR_VERSION, files=tuple(files))
    (root / MANIFEST_NAME).write_text(manifest.canonical_json() + "\n", encoding="utf-8")
    return manifest


def verify(root: Path, manifest: Manifest) -> list[str]:
    """Discrepancies between the manifest and the disk (empty list = intact corpus)."""
    problems: list[str] = []
    for entry in sorted(manifest.files, key=lambda item: item.path):
        path = root / entry.path
        if not path.is_file():
            problems.append(f"missing {entry.path}")
            continue
        payload = path.read_bytes()
        if len(payload) != entry.bytes:
            problems.append(f"different size at {entry.path}: {len(payload)} != {entry.bytes}")
        if hashlib.sha256(payload).hexdigest() != entry.sha256:
            problems.append(f"different sha256 at {entry.path}")
    declared = {entry.path for entry in manifest.files}
    for extra in sorted(set(_tree_files(root)) - declared):
        problems.append(f"file not declared in the manifest: {extra}")
    return problems


def materialize_or_verify(
    root: Path, *, md_count: int, pdf_count: int, seed: int
) -> tuple[Manifest, bool]:
    """Reuses the corpus if its manifest verifies; if there is no manifest, materializes it.

    Returns `(manifest, reused)`. A present but invalid manifest is **not**
    regenerated silently: it raises `RuntimeError` (deleting 11k foreign files over
    a discrepancy is exactly what must not happen without permission).
    """
    existing = _read_manifest(root)
    if existing is None:
        return materialize(root, md_count=md_count, pdf_count=pdf_count, seed=seed), False
    counts = {
        kind: sum(1 for entry in existing.files if entry.kind == kind) for kind in ("md", "pdf")
    }
    if (
        existing.seed != seed
        or existing.generator_version != GENERATOR_VERSION
        or counts != {"md": md_count, "pdf": pdf_count}
    ):
        raise RuntimeError(
            f"the manifest at {root} does not describe seed={seed}, {md_count} md and "
            f"{pdf_count} pdf "
            f"(seed={existing.seed}, v{existing.generator_version}, {counts}): use another root"
        )
    problems = verify(root, existing)
    if problems:
        sample = "; ".join(problems[:5]) + (" …" if len(problems) > 5 else "")
        raise RuntimeError(f"corpus altered at {root} ({len(problems)} discrepancies): {sample}")
    return existing, True


def _write(path: Path, payload: bytes, root: Path, kind: str) -> CorpusFile:
    path.write_bytes(payload)
    return CorpusFile(
        path=path.relative_to(root).as_posix(),
        sha256=hashlib.sha256(payload).hexdigest(),
        bytes=len(payload),
        kind=kind,
    )


def _tree_files(root: Path) -> dict[str, Path]:
    base = root / RESOURCES_DIR
    if not base.is_dir():
        return {}
    return {path.relative_to(root).as_posix(): path for path in base.rglob("*") if path.is_file()}


def _read_manifest(root: Path) -> Manifest | None:
    path = root / MANIFEST_NAME
    if not path.is_file():
        return None
    return Manifest.from_dict(json.loads(path.read_text(encoding="utf-8")))


def main() -> int:
    """CLI: materializes (or reuses) the corpus and publishes its figures as JSON."""
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--root", type=Path, required=True, help="corpus root (outside the repo)")
    parser.add_argument("--md", type=int, default=DEFAULT_MD_FILES, help="number of md notes")
    parser.add_argument("--pdf", type=int, default=DEFAULT_PDF_FILES, help="number of PDFs")
    parser.add_argument("--seed", type=int, default=DEFAULT_SEED, help="generator seed")
    args = parser.parse_args()

    started = time.monotonic()
    manifest, reused = materialize_or_verify(
        args.root, md_count=args.md, pdf_count=args.pdf, seed=args.seed
    )
    elapsed_ms = int((time.monotonic() - started) * 1000)

    print(
        json.dumps(
            {
                "root": str(args.root.resolve()),
                "reused": reused,
                "elapsed_ms": elapsed_ms,
                "seed": manifest.seed,
                "generator_version": manifest.generator_version,
                "totals": manifest.to_dict()["totals"],
                "tree_sha256": manifest.tree_sha256,
                # File hash as-is: matches `sha256sum corpus-manifest.json`.
                "manifest_sha256": hashlib.sha256(
                    (args.root / MANIFEST_NAME).read_bytes()
                ).hexdigest(),
            },
            indent=2,
        )
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
