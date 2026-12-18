#!/usr/bin/env python3
"""Criterion 1 of `docs/BACKLOG.md` — the vault works without interference (Phase 6 · T9).

Runs the `specs/spec-vault-structure.md` §Testing checklist over a vault
**installed by the wizard** (`install --non-interactive --skip-model`) and publishes
the evidence:

(a) `.obsidian/` byte-identical before/after `index_refresh()` + `search`;
(b) 0 new listening ports (`ss -ltnp` list before/after published);
(c) 0 dot-prefixed entries outside the expected hidden folders;
(d) the vault is still valid (`opencode.json` parseable, `AGENTS.md`, trays).

Exits 1 if anything fails: it is a guard, not a decorative report.

Interpretation of (c) — stated, not implicit: the product may leave
**expected** hidden folders at the root (`.tepochcalli/` runtime, `.opencode/`
harness, the user's `.obsidian/`, `.git/`, `.trash/`, and the payload's `.gitignore`)
and the `.gitkeep` with which the payload versions its empty trays. What is
pursued is that the engine does **not scatter** hidden junk: so any other
dot-prefixed entry —at the root or at any depth outside those
subtrees— is a violation.

`--fault obsidian|port` deliberately injects an interruption (bytes in
`.obsidian/app.json` or a listening `socket`) **between** the two captures: it is
the archived demonstration that the guard knows how to fail. Never used to
accept.
"""

from __future__ import annotations

import argparse
import asyncio
import hashlib
import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
PAYLOAD_SRC = REPO / "obsidian-workspace"

# Runtime/development artefacts that NEVER travel in the versioned payload
# (same exclusions as `.github/workflows/release.yml` when packaging).
PAYLOAD_SKIP = {
    "venv",
    "db",
    "models",
    "bin",
    "config",
    ".venv",
    ".payload-stage",
    ".install-intent",
    ".coverage",
    ".mypy_cache",
    ".pytest_cache",
    ".ruff_cache",
    "__pycache__",
    ".obsidian",
}

# Expected hidden folders/files at the vault root (interpretation of (c)).
HIDDEN_ALLOWED_ROOT = {".git", ".gitignore", ".obsidian", ".opencode", ".tepochcalli", ".trash"}
"""Expected dot-prefixed entries AT THE VAULT ROOT."""

HIDDEN_ALLOWED_FILES = {".gitkeep"}
"""`.gitkeep` is a payload placeholder (versioned empty trays), not junk."""

# Canonical trays (D9.1); `00-resources/` is created by the wizard (D22), the others
# travel in the release payload.
TRAYS = ["00-resources", "01-tasks", "02-drafts", "03-citations", "04-review", "05-outputs"]

INDEX_ROOT = "00-resources"
"""Root reported by `index_refresh` by default (`INDEXER_DIR`, ADR-010).

Note: the wizard creates `00-resources/` (D22) and the payload brings `00-resources/`
(pending alias in `spec-vault-structure` §Open Questions). The measurement leaves the
note at the REAL root the engine indexes —what is measured is non-interference,
not the alias— and the alias is published as an observation, never silenced.
"""

NOTE_NAME = "nota-t9-no-interferencia.md"
NOTE_BODY = (
    "# Nota T9\n\n"
    "Marcador de la medición de no-interferencia: el motor indexa este fichero\n"
    "mientras el checklist comprueba que Obsidian no percibe nada.\n"
)
QUERY = "marcador de la medición de no-interferencia"
OBSIDIAN_FILES = {
    "app.json": '{\n  "alwaysUpdateLinks": true,\n  "newFileLocation": "root"\n}\n',
    "workspace.json": (
        '{\n  "main": {"id": "t9-root", "type": "split"},\n  "active": "t9-root"\n}\n'
    ),
}


def wizard_bin(explicit: str | None) -> Path:
    """Compiled wizard: `--wizard`, `TEPOCHCALLI_BIN` or the house target."""
    candidates = [explicit, os.environ.get("TEPOCHCALLI_BIN")]
    target = os.environ.get("CARGO_TARGET_DIR", "/tmp/opencode/cargo-target")
    candidates += [
        str(Path(target) / "debug" / "tepochcalli"),
        str(REPO / "crates/tepochcalli/target/debug/tepochcalli"),
    ]
    for candidate in candidates:
        if candidate and Path(candidate).is_file():
            return Path(candidate)
    raise SystemExit(f"wizard no encontrado; compila con `just rust-build` (probado: {candidates})")


def run(argv: list[str], timeout: int, cwd: Path | None = None) -> dict[str, object]:
    """Foreground, observed subprocess: no shell, with a deadline and no orphans."""
    proc = subprocess.run(
        argv,
        cwd=str(cwd) if cwd else None,
        capture_output=True,
        text=True,
        timeout=timeout,
        check=False,
    )
    return {
        "argv": argv,
        "exit": proc.returncode,
        "stdout_tail": proc.stdout.strip().splitlines()[-12:],
        "stderr_tail": proc.stderr.strip().splitlines()[-12:],
    }


def build_payload(dest: Path) -> None:
    """Copy the COMPLETE vault template (what the release packages), with no runtime."""

    def ignore(_dir: str, names: list[str]) -> set[str]:
        return {name for name in names if name in PAYLOAD_SKIP or name.endswith(".pyc")}

    shutil.copytree(PAYLOAD_SRC, dest, ignore=ignore, dirs_exist_ok=True)


def install_vault(work: Path, wizard: Path) -> tuple[Path, dict[str, object]]:
    """Installs a new vault with the wizard; `--skip-model` = degraded output-5."""
    build_payload(work / "payload")
    vault = work / "vault"
    step = run(
        [
            str(wizard),
            "install",
            "--non-interactive",
            "--skip-model",
            "--vault",
            str(vault),
            "--payload",
            str(work / "payload"),
        ],
        timeout=1800,
    )
    if step["exit"] != 0:
        raise SystemExit(f"install falló (exit {step['exit']}): {step['stderr_tail']}")
    return vault, step


def enable_embedder(vault: Path, wizard: Path) -> dict[str, object]:
    """Documented re-entry of the wizard itself for route 5 (degraded RAG).

    The model snapshot is linked from the host's HF cache: the gate reads from
    the `<vault>/.tepochcalli/models` the wizard itself requires and downloads nothing.
    """
    sys.path.insert(0, str(REPO / "tests"))
    from model_cache import link_model_cache, resolve_model_cache  # noqa: PLC0415

    link_model_cache(vault, resolve_model_cache())
    step = run(
        [
            str(wizard),
            "config",
            "embedder",
            "--non-interactive",
            "--confirm",
            "--vault",
            str(vault),
        ],
        timeout=1800,
    )
    if step["exit"] != 0:
        raise SystemExit(f"config embedder falló (exit {step['exit']}): {step['stderr_tail']}")
    return step


def seed_obsidian(vault: Path) -> None:
    """Simulate a vault already opened by Obsidian (the wizard never touches `.obsidian/`)."""
    config = vault / ".obsidian"
    config.mkdir(exist_ok=True)
    for name, body in OBSIDIAN_FILES.items():
        (config / name).write_text(body, encoding="utf-8")
    (vault / INDEX_ROOT / NOTE_NAME).write_text(NOTE_BODY, encoding="utf-8")


def tree_hash(root: Path) -> dict[str, object]:
    """Tree hash: relative paths + bytes (never mtime, never names alone)."""
    digest = hashlib.sha256()
    files: list[str] = []
    for path in sorted(p for p in root.rglob("*") if p.is_file()):
        relative = str(path.relative_to(root))
        files.append(relative)
        digest.update(relative.encode())
        digest.update(b"\0")
        digest.update(path.read_bytes())
        digest.update(b"\0")
    return {"hash": digest.hexdigest(), "files": files}


def ss_snapshot() -> dict[str, object]:
    """`ss -ltnp` (with the raw list); `ss -ltn` if the host does not allow `-p`."""
    command = ["ss", "-ltnp"]
    proc = subprocess.run(command, capture_output=True, text=True, check=False)
    if proc.returncode != 0:
        command = ["ss", "-ltn"]
        proc = subprocess.run(command, capture_output=True, text=True, check=False)
    raw = proc.stdout.strip().splitlines()
    endpoints = set()
    for line in raw[1:]:
        fields = line.split()
        if len(fields) >= 4:
            endpoints.add(fields[3])
    return {"command": " ".join(command), "raw": raw, "endpoints": sorted(endpoints)}


def hidden_violations(vault: Path) -> list[str]:
    """Dot-prefixed entries outside the stated allowlist (pruned folders)."""
    violations: list[str] = []
    for dirpath, dirnames, filenames in os.walk(vault):
        relative = Path(dirpath).relative_to(vault)
        at_root = relative == Path(".")
        for name in sorted(dirnames):
            if not name.startswith("."):
                continue
            if at_root and name in HIDDEN_ALLOWED_ROOT:
                dirnames.remove(name)  # expected subtree: not descended into
            else:
                violations.append(str(relative / name))
        for name in sorted(filenames):
            allowed = (at_root and name in HIDDEN_ALLOWED_ROOT) or name in HIDDEN_ALLOWED_FILES
            if name.startswith(".") and not allowed:
                violations.append(str(relative / name))
    return violations


def validate_vault(vault: Path) -> dict[str, object]:
    """(d) the vault is still a vault: parseable JSON, AGENTS.md and trays."""
    checks: dict[str, object] = {}
    try:
        doc = json.loads((vault / "opencode.json").read_text(encoding="utf-8"))
        checks["opencode_json_parseable"] = True
        servers = doc.get("mcp", {}).get("servers", {})
        checks["tepochcalli_rag_registered"] = "tepochcalli-rag" in servers
    except (OSError, json.JSONDecodeError) as err:
        checks["opencode_json_parseable"] = False
        checks["error"] = str(err)
    checks["agents_md"] = (vault / "AGENTS.md").is_file()
    checks["trays"] = {tray: (vault / tray).is_dir() for tray in TRAYS}
    checks["valid"] = (
        checks.get("opencode_json_parseable") is True
        and checks.get("tepochcalli_rag_registered") is True
        and checks["agents_md"]
        and all(checks["trays"].values())  # type: ignore[union-attr]
    )
    return checks


def server_params(vault: Path) -> tuple[list[str], dict[str, str]]:
    """Spawns the server EXACTLY as the harness will: `opencode.json`."""
    doc = json.loads((vault / "opencode.json").read_text(encoding="utf-8"))
    entry = doc["mcp"]["servers"]["tepochcalli-rag"]
    program = Path(entry["command"][0])
    argv = [str(program if program.is_absolute() else vault / program), *entry["command"][1:]]
    env = {
        key: value
        for key, value in os.environ.items()
        if key not in {"COCOINDEX_DB", "PYTHONPATH", "TEPOCHCALLI_TOP_K"}
        and not key.startswith("TEPOCHCALLI_")
    }
    models = str(vault / ".tepochcalli" / "models")
    env.update(entry.get("environment", {}))
    env.update(
        {
            "TEPOCHCALLI_VAULT_ROOT": str(vault),
            "HF_HOME": models,
            "SENTENCE_TRANSFORMERS_HOME": models,
            "HF_HUB_OFFLINE": "1",
        }
    )
    return argv, env


def payload_of(result: object) -> dict[str, object]:
    """Wire payload: a single `TextContent` with JSON (never free text)."""
    content = result.content  # type: ignore[attr-defined]
    if len(content) != 1:
        raise SystemExit(f"wire inesperado: {len(content)} content blocks")
    return json.loads(content[0].text)  # type: ignore[union-attr]


async def drive_vault(vault: Path, query: str) -> dict[str, object]:
    """Real `index_refresh()` + `search` over stdio (no port, observed child)."""
    from mcp import ClientSession, StdioServerParameters  # noqa: PLC0415
    from mcp.client.stdio import stdio_client  # noqa: PLC0415

    argv, env = server_params(vault)
    params = StdioServerParameters(command=argv[0], args=argv[1:], env=env, cwd=str(vault))
    async with stdio_client(params, errlog=sys.stderr) as (read, write):
        async with ClientSession(read, write) as session:
            await session.initialize()
            refresh = payload_of(await session.call_tool("index_refresh", {}))
            search = payload_of(await session.call_tool("search", {"query": query, "top_k": 5}))
    return {"refresh": refresh, "search": search}


def main() -> int:
    """Installs (or reuses) the vault, measures the four faces and decides PASS/FAIL."""
    parser = argparse.ArgumentParser(description="Criterio 1: no-interferencia con Obsidian (T9)")
    parser.add_argument("--vault", help="vault YA instalado (omite el install del wizard)")
    parser.add_argument("--wizard", help="ruta al binario tepochcalli")
    parser.add_argument("--evidence", help="escribe el JSON de evidencia en esta ruta")
    parser.add_argument(
        "--fault",
        choices=["none", "obsidian", "port"],
        default="none",
        help="inyecta un fallo entre capturas (demuestra que la guarda falla)",
    )
    parser.add_argument("--keep", action="store_true", help="no borra el vault temporal")
    args = parser.parse_args()

    wizard = wizard_bin(args.wizard)
    work = (
        Path(args.vault)
        if args.vault
        else Path(
            tempfile.mkdtemp(
                prefix="tepochcalli-t9-", dir=os.environ.get("TEPOCHCALLI_T9_DIR", "/tmp/opencode")
            )
        )
    )
    evidence: dict[str, object] = {
        "criterion": 1,
        "task": "T9",
        "date": time.strftime("%Y-%m-%dT%H:%M:%S%z"),
        "host": {"uname": os.uname().release, "nproc": os.cpu_count()},
        "command": {
            "install": (
                f"{wizard} install --non-interactive --skip-model "
                "--vault <vault> --payload <payload>"
                if not args.vault
                else None
            ),
            "script": " ".join([Path(__file__).name, *sys.argv[1:]]),
            "fault": args.fault,
        },
        "vault": str(work / "vault") if not args.vault else str(work),
    }
    listener: socket.socket | None = None
    try:
        if args.vault:
            vault = work
        else:
            vault, evidence["install"] = install_vault(work, wizard)
        evidence["embedder"] = enable_embedder(vault, wizard)
        seed_obsidian(vault)

        before = {"obsidian": tree_hash(vault / ".obsidian"), "ports": ss_snapshot()}
        if args.fault == "port":
            listener = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
            listener.bind(("127.0.0.1", 0))
            listener.listen(1)

        tools = asyncio.run(drive_vault(vault, QUERY))

        if args.fault == "obsidian":
            with (vault / ".obsidian" / "app.json").open("a", encoding="utf-8") as handle:
                handle.write("\n")

        after = {"obsidian": tree_hash(vault / ".obsidian"), "ports": ss_snapshot()}
        new_ports = sorted(set(after["ports"]["endpoints"]) - set(before["ports"]["endpoints"]))
        if new_ports:  # confirmation: a real port persists, host noise does not
            time.sleep(1.0)
            after["ports"] = ss_snapshot()
            new_ports = sorted(set(after["ports"]["endpoints"]) - set(before["ports"]["endpoints"]))

        hidden = hidden_violations(vault)
        valid = validate_vault(vault)
        roots = list(tools["refresh"].get("roots") or [])
        observations = []
        if (vault / "00-resources").is_dir() and (vault / INDEX_ROOT).is_dir():
            observations.append(
                "alias de raíz: el wizard crea `00-resources/` (D22) y el payload trae "
                f"`{INDEX_ROOT}/`; `index_refresh` indexa roots={roots} — la nota medida vive "
                "en la raíz efectiva, no en la del scaffold (Open Question de spec-vault-structure)"
            )
        results = {
            "obsidian_identical": before["obsidian"]["hash"] == after["obsidian"]["hash"],
            "no_new_ports": not new_ports,
            "no_hidden_litter": not hidden,
            "vault_valid": valid["valid"] is True,
            "engine_did_work": int(tools["refresh"].get("indexed", 0)) >= 1
            and len(tools["search"].get("results", [])) >= 1,
        }
        passed = all(results.values())

        evidence.update(
            {
                "obsidian": {"before": before["obsidian"], "after": after["obsidian"]},
                "ports": {
                    "command": before["ports"]["command"],
                    "before": before["ports"],
                    "after": after["ports"],
                    "new": new_ports,
                },
                "hidden": {
                    "allowed_root": sorted(HIDDEN_ALLOWED_ROOT),
                    "allowed_files": sorted(HIDDEN_ALLOWED_FILES),
                    "violations": hidden,
                },
                "vault_valid": valid,
                "observations": observations,
                "tools": {
                    "refresh": tools["refresh"],
                    "search_results": len(tools["search"].get("results", [])),
                    "sources": [
                        hit.get("source_path") for hit in tools["search"].get("results", [])
                    ],
                },
                "results": results,
                "verdict": "PASS" if passed else "FAIL",
            }
        )
        publish(evidence)
        if args.evidence:
            target = Path(args.evidence)
            target = target if target.is_absolute() else REPO / target  # repo-relative
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_text(
                json.dumps(evidence, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
            )
        return 0 if passed else 1
    finally:
        if listener is not None:
            listener.close()
        if not args.vault and not args.keep:
            shutil.rmtree(work, ignore_errors=True)


def publish(evidence: dict[str, object]) -> None:
    """Human report: both complete `ss` lists, hashes and verdict."""
    obsidian = evidence["obsidian"]
    ports = evidence["ports"]
    print("== Criterio 1 — no-interferencia con Obsidian (T9) ==")
    print(f"vault: {evidence['vault']}")
    print(
        f"(a) .obsidian/ hash={obsidian['after']['hash'][:16]}… "
        f"identical={obsidian['before']['hash'] == obsidian['after']['hash']} "
        f"files={obsidian['after']['files']}"
    )
    for stage in ("before", "after"):
        print(f"(b) {ports['command']} {stage} ({len(ports[stage]['raw']) - 1} listeners):")
        for line in ports[stage]["raw"]:
            print(f"    {line}")
    print(f"(b) puertos nuevos: {ports['new'] or 'ninguno'}")
    print(
        f"(c) ocultas permitidas: raíz={evidence['hidden']['allowed_root']} "
        f"ficheros={evidence['hidden']['allowed_files']}"
    )
    print(f"(c) violaciones: {evidence['hidden']['violations'] or 'ninguna'}")
    print(f"(d) vault válido: {json.dumps(evidence['vault_valid'], ensure_ascii=False)}")
    print(f"motor: index_refresh={json.dumps(evidence['tools']['refresh'], ensure_ascii=False)}")
    print(
        f"motor: search results={evidence['tools']['search_results']} "
        f"sources={evidence['tools']['sources']}"
    )
    for observation in evidence["observations"]:
        print(f"observación: {observation}")
    print(f"resultados: {json.dumps(evidence['results'])}")
    print(f"VERDICT: {evidence['verdict']}")


if __name__ == "__main__":
    raise SystemExit(main())
