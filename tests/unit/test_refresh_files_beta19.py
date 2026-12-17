"""D-FILE2 beta.19: `files[]` clasifica por fase y `ms` mide el núcleo.

* Fallo del embedder dentro del núcleo ⇒ `reason="embed_failed"` + `cause`
  del vocabulario cerrado (`provider_cause_token`); el tipo interno de fase
  debe sobrevivir al componente memoizado de cocoindex (evidencia: este
  fichero corre el engine real en subproceso con un embedder falso).
* Fallo de extracción ⇒ sigue `extraction_failed`.
* `ms` = núcleo + sellado (el fake duerme 80 ms por embed: falsearía un
  `ms` de solo-sellado); en error, tiempo hasta el fallo.
* `cause` viaja SOLO en entradas `error` (presente con `null` si no
  clasifica) al serializar en el composition root.

El subproceso sigue el patrón de `tests/integration/test_documents.py`
(`refresh_blocking()` + JSON por stdout), sin modelo real: el embedder se
fakea parcheando `_build_embedder` dentro del script.
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
import zipfile
from pathlib import Path

import pytest

_REFRESH_SCRIPT = """
import asyncio, dataclasses, json
import numpy as np
from cocoindex.resources.schema import VectorSchema
from tepochcalli_flow import app as flow_app

class RateLimitError(Exception):
    status_code = 429

class FakeEmbedder:
    async def embed(self, text):
        await asyncio.sleep(0.08)
        if "EMBEDFAIL" in text:
            raise RateLimitError("429 PROVIDER-BODY-MARKER")
        return np.zeros(8, dtype=np.float32)

    async def __coco_vector_schema__(self):
        return VectorSchema(dtype=np.dtype("float32"), size=8)

    def __coco_memo_key__(self):
        return ("fake-beta19", 8)

flow_app._build_embedder = lambda config, **kwargs: FakeEmbedder()
report = flow_app.refresh_blocking(latency_gate=False)
print(json.dumps(dataclasses.asdict(report)), flush=True)
"""

_BREAKER_SCRIPT = """
import asyncio, dataclasses, json, os
import numpy as np
from cocoindex.resources.schema import VectorSchema
from tepochcalli_flow import app as flow_app

SIDECAR = os.environ["BETA19_SIDECAR"]

class RateLimitError(Exception):
    status_code = 429

class FakeEmbedder:
    async def embed(self, text):
        with open(SIDECAR, "a", encoding="utf-8") as fh:
            fh.write(text + "\\n")
        await asyncio.sleep(0.05)
        raise RateLimitError("429 PROVIDER-BODY-MARKER")

    async def __coco_vector_schema__(self):
        return VectorSchema(dtype=np.dtype("float32"), size=8)

    def __coco_memo_key__(self):
        return ("fake-breaker", 8)

flow_app._build_embedder = lambda config, **kwargs: FakeEmbedder()
report = flow_app.refresh_blocking(latency_gate=False)
print(json.dumps(dataclasses.asdict(report)), flush=True)
"""


def _write_docx(path: Path, text: str) -> None:
    """Un `.docx` mínimo legible por markitdown (patrón de test_documents)."""
    content_types = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
        '<Default Extension="rels" ContentType="application/'
        'vnd.openxmlformats-package.relationships+xml"/>'
        '<Default Extension="xml" ContentType="application/xml"/>'
        "</Types>"
    )
    rels = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/'
        'relationships" xmlns:r="http://schemas.openxmlformats.org/officeDocument/'
        '2006/relationships"><Relationship Id="rId1" '
        'Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/'
        'officeDocument" Target="word/document.xml"/></Relationships>'
    )
    document = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>'
        f"<w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:body></w:document>"
    )
    with zipfile.ZipFile(path, "w") as archive:
        archive.writestr("[Content_Types].xml", content_types)
        archive.writestr("_rels/.rels", rels)
        archive.writestr("word/document.xml", document)


def _refresh_in_subprocess(
    vault: Path,
    script: str = _REFRESH_SCRIPT,
    extra_env: dict[str, str] | None = None,
) -> dict[str, object]:
    env = {
        **os.environ,
        "TEPOCHCALLI_VAULT_ROOT": str(vault),
        "FAKE_KEY_ENV": "sk-fake",
        **(extra_env or {}),
    }
    env.pop("COCOINDEX_DB", None)
    proc = subprocess.run(
        [sys.executable, "-c", script],
        env=env,
        capture_output=True,
        text=True,
        timeout=300,
        check=False,
    )
    assert proc.returncode == 0, f"el refresh abortó:\n{proc.stderr}"
    report: dict[str, object] = json.loads(proc.stdout.strip().splitlines()[-1])
    return report


def test_files_classify_embed_vs_extraction_and_ms_measures_core(
    tmp_path: Path,
) -> None:
    """Engine real + fake lento: embed_failed+cause, extraction_failed, ms del núcleo."""
    vault = tmp_path / "vault"
    resources = vault / "00-resources"
    resources.mkdir(parents=True)
    (vault / ".tepochcalli").mkdir(exist_ok=True)
    (vault / ".tepochcalli" / "tepochcalli.toml").write_text(
        '[embedding]\nprovider = "litellm"\nmodel = "fake-model"\n'
        'env_name_api_key = "FAKE_KEY_ENV"\n',
        encoding="utf-8",
    )
    _write_docx(resources / "informe.docx", "Cuerpo citable del informe. " * 10)
    (resources / "embedfail.md").write_text("# Falla\n\nEMBEDFAIL aqui.\n", encoding="utf-8")
    (resources / "corrupto.pdf").write_bytes(bytes(range(256)) * 4)

    report = _refresh_in_subprocess(vault)

    assert report["scanned"] == report["indexed"] + report["skipped"]  # type: ignore[operator]
    by_path = {entry["path"]: entry for entry in report["files"]}  # type: ignore[union-attr]

    embed_entry = by_path["00-resources/embedfail.md"]
    assert embed_entry["status"] == "error"
    assert embed_entry["reason"] == "embed_failed"
    assert embed_entry["cause"] == "rate_limited"  # status_code 429 → tabla cerrada
    assert embed_entry["ms"] >= 50, "ms cubre el núcleo (embed falso duerme 80 ms)"

    extract_entry = by_path["00-resources/corrupto.pdf"]
    assert extract_entry["status"] == "error"
    assert extract_entry["reason"] == "extraction_failed"
    assert extract_entry["cause"] is None  # presente (null), nunca un token inventado

    docx_entry = by_path["00-resources/informe.docx"]
    assert docx_entry["status"] == "indexed"
    assert docx_entry["ms"] >= 50, "ms indexado incluye extracción + embed del núcleo"

    assert "PROVIDER-BODY-MARKER" not in json.dumps(report)


def test_files_serialization_cause_only_in_error_entries(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """`_refresh_once`: `cause` presente (null ok) solo en `error`; ausente si no."""
    from tepochcalli_flow import app as flow_app
    from tepochcalli_flow.models import FileDetail, RefreshReport
    from tepochcalli_mcp import server as mcp_server

    def fake_refresh(_directories: object = None, *, latency_gate: bool = True) -> object:
        return RefreshReport(
            scanned=3,
            indexed=1,
            skipped=2,
            elapsed_ms=5,
            locked=False,
            roots=("00-resources",),
            files=(
                FileDetail(path="00-resources/informe.docx", status="indexed", ms=90, cause=None),
                FileDetail(
                    path="00-resources/embedfail.md",
                    status="error",
                    ms=85,
                    reason="embed_failed",
                    cause="rate_limited",
                ),
                FileDetail(
                    path="00-resources/corrupto.pdf",
                    status="error",
                    ms=3,
                    reason="extraction_failed",
                    cause=None,
                ),
            ),
        )

    monkeypatch.setattr(flow_app, "refresh_blocking", fake_refresh)
    report = mcp_server._refresh_once(("00-resources",))

    entries = {entry["path"]: entry for entry in report["files"]}  # type: ignore[union-attr]
    assert entries["00-resources/informe.docx"] == {
        "path": "00-resources/informe.docx",
        "status": "indexed",
        "ms": 90,
    }
    assert entries["00-resources/embedfail.md"] == {
        "path": "00-resources/embedfail.md",
        "status": "error",
        "ms": 85,
        "reason": "embed_failed",
        "cause": "rate_limited",
    }
    assert entries["00-resources/corrupto.pdf"]["cause"] is None
    assert "cause" in entries["00-resources/corrupto.pdf"]


def test_breaker_trips_after_three_embed_failures_and_spares_pending_calls(
    tmp_path: Path,
) -> None:
    """D-ATTEMPTS (engine): embedder que siempre falla ⇒ el breaker corta los pendientes.

    Cotas (concurrencia ≤4 en vuelo, sin orden exacto): llegan al embedder
    entre 3 (para disparar) y 6 documentos (4 en vuelo + 1 tras el 1.º y 1
    tras el 2.º fallo, antes del 3.º que dispara); el resto nunca toca el
    embedder (fichero lateral), sale `embed_failed` con la misma cause y
    `ms` sin el sleep del fake (pendiente ≈ solo sellado < trabajo real).
    """
    vault = tmp_path / "vault"
    resources = vault / "00-resources"
    resources.mkdir(parents=True)
    (vault / ".tepochcalli").mkdir(exist_ok=True)
    (vault / ".tepochcalli" / "tepochcalli.toml").write_text(
        '[embedding]\nprovider = "litellm"\nmodel = "fake-model"\n'
        'env_name_api_key = "FAKE_KEY_ENV"\n',
        encoding="utf-8",
    )
    total = 8
    for i in range(total):
        (resources / f"doc{i}.md").write_text(
            f"# Doc {i}\n\nBREAKERDoc{i} cuerpo unico del documento {i}.\n",
            encoding="utf-8",
        )
    sidecar = tmp_path / "embedder_calls.txt"

    report = _refresh_in_subprocess(
        vault,
        script=_BREAKER_SCRIPT,
        extra_env={"BETA19_SIDECAR": str(sidecar)},
    )

    assert (report["scanned"], report["indexed"], report["skipped"]) == (total, 0, total)
    by_path = {entry["path"]: entry for entry in report["files"]}  # type: ignore[union-attr]
    for i in range(total):
        entry = by_path[f"00-resources/doc{i}.md"]
        assert entry["status"] == "error"
        assert entry["reason"] == "embed_failed"
        assert entry["cause"] == "rate_limited"

    called_text = sidecar.read_text(encoding="utf-8") if sidecar.exists() else ""
    called = {i for i in range(total) if f"BREAKERDoc{i}" in called_text}
    pending = set(range(total)) - called
    assert 3 <= len(called) <= 6, "entre disparar (3) y la cota de en-vuelo (4+2)"
    assert len(pending) >= 2, "los pendientes no llegaron al embedder tras el disparo"

    ms_of = {i: int(by_path[f"00-resources/doc{i}.md"]["ms"]) for i in range(total)}
    assert max(ms_of[i] for i in pending) < min(ms_of[i] for i in called), (
        "pendiente ≈ core 0 + sellado, sin el sleep de 50 ms del embedder falso"
    )
    assert "PROVIDER-BODY-MARKER" not in json.dumps(report)
