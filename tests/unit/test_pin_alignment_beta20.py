"""Guards estáticos beta.20: alineación de pins entre repo/CI/Rust y callers de sync.

G12 (sin red): los pins duplicados en `Justfile`, `pyproject.toml`, workflows y
constantes Rust deben coincidir; una deriva silenciosa entre sitios rompe el
build publicado o el bootstrap de `uv`/HF.

G16: las invocaciones efectivas de `run_deps_sync(` en `crates/tepochcalli/src`
solo viven en `application/update.rs` y `cli/install_venv_deps.rs` — excluida
la definición (`application/installer_venv.rs`), re-exports (`mod.rs`/`lib.rs`,
sin paréntesis) y comentarios (`//`).
"""

from __future__ import annotations

import re
from pathlib import Path
from typing import Final

REPO_ROOT: Final = Path(__file__).resolve().parents[2]
FLOW_PYPROJECT: Final = REPO_ROOT / "obsidian-workspace" / ".tepochcalli" / "pyproject.toml"
CRATE_SRC: Final = REPO_ROOT / "crates" / "tepochcalli" / "src"


def _read(relative: str) -> str:
    """Lee un fichero del repo como UTF-8."""
    return (REPO_ROOT / relative).read_text(encoding="utf-8")


def _match(pattern: str, text: str, *, description: str) -> str:
    """Extrae el primer grupo de `pattern` o falla nombrando el pin ausente."""
    match = re.search(pattern, text, flags=re.MULTILINE)
    assert match is not None, f"pin no encontrado: {description}"
    return match.group(1)


def test_maturin_pin_is_aligned_across_wheel_script_pyproject_and_wheels_workflow() -> None:
    """Maturin igual en `scripts/rust-wheel.sh`, crates pyproject y wheels.yml."""
    wheel_script = _match(
        r"maturin\[patchelf\]\s*==\s*([0-9][0-9.]*)",
        _read("scripts/rust-wheel.sh"),
        description="scripts/rust-wheel.sh maturin[patchelf]",
    )
    crate_pyproject = _match(
        r"requires\s*=\s*\[[^\]]*\"maturin\s*==\s*([0-9][0-9.]*)\"",
        _read("crates/tepochcalli/pyproject.toml"),
        description="crates/tepochcalli/pyproject.toml requires",
    )
    wheels = _match(
        r"maturin-version:\s*[\"']?v?([0-9][0-9.]*)",
        _read(".github/workflows/wheels.yml"),
        description="wheels.yml maturin-version",
    )

    assert wheel_script == crate_pyproject == wheels
    # Sitio único: el cuerpo se extrajo a scripts/; el Justfile no porta el pin.
    assert not re.search(r"maturin\[patchelf\]\s*==", _read("Justfile"))


def test_ruff_pin_is_aligned_between_justfile_and_payload_dev_dependencies() -> None:
    """Ruff igual en `Justfile` y en dev deps del payload `pyproject.toml`."""
    justfile = _match(
        r"\bruff@([0-9][0-9.]*)",
        _read("Justfile"),
        description="Justfile ruff@",
    )
    dev_dep = _match(
        r"\"ruff\s*==\s*([0-9][0-9.]*)\"",
        FLOW_PYPROJECT.read_text(encoding="utf-8"),
        description="payload pyproject dev ruff==",
    )

    assert justfile == dev_dep


def test_huggingface_hub_constraint_equals_hf_pin_constant() -> None:
    """Constraint `huggingface-hub==X` del payload == `HF_PIN` de `hf_cli.rs`."""
    constraint_line = next(
        line
        for line in FLOW_PYPROJECT.read_text(encoding="utf-8").splitlines()
        if line.strip().startswith("constraint-dependencies")
    )
    payload_version = _match(
        r"huggingface[-_]hub\s*==\s*([0-9][0-9.]*)",
        constraint_line,
        description="constraint-dependencies huggingface-hub",
    )
    hf_pin = _match(
        r"HF_PIN:\s*&str\s*=\s*\"(huggingface[-_]hub==[^\"]+)\"",
        _read("crates/tepochcalli/src/application/hf_cli.rs"),
        description="hf_cli.rs HF_PIN",
    )

    assert hf_pin in (f"huggingface_hub=={payload_version}", f"huggingface-hub=={payload_version}")


def test_torch_extras_are_divergent_by_variant() -> None:
    """`cpu`/`rocm714` = 2.15.0; `cu126`/`cu130` = 2.14.1 (ADR-029)."""
    text = FLOW_PYPROJECT.read_text(encoding="utf-8")
    expected = {
        "cpu": "2.15.0",
        "cu126": "2.14.1",
        "cu130": "2.14.1",
        "rocm714": "2.15.0",
    }
    found = {
        extra: _match(
            rf"^\s*{extra}\s*=\s*\[[^\n]*?\btorch\s*==\s*([0-9][0-9.]*)",
            text,
            description=f"extra torch {extra}",
        )
        for extra in expected
    }

    assert found == expected


def test_uv_version_is_aligned_across_workflows_and_fetch_constant() -> None:
    """`uv` de `ci.yml`/`publish.yml` == `UV_VERSION` de `fetch.rs`."""
    ci = _match(
        r"^\s+version:\s*[\"']?([0-9][0-9.]*)",
        _read(".github/workflows/ci.yml"),
        description="ci.yml setup-uv version",
    )
    publish = _match(
        r"^\s+version:\s*[\"']?([0-9][0-9.]*)",
        _read(".github/workflows/publish.yml"),
        description="publish.yml setup-uv version",
    )
    rust = _match(
        r"UV_VERSION:\s*&str\s*=\s*\"([0-9][0-9.]*)\"",
        _read("crates/tepochcalli/src/adapters/fetch.rs"),
        description="fetch.rs UV_VERSION",
    )

    assert ci == publish == rust


def test_run_deps_sync_callers_are_only_update_and_cli_install_venv_deps() -> None:
    """G16: invocaciones efectivas de `run_deps_sync(` solo en los dos callers esperados."""
    call_sites: set[Path] = set()
    for path in sorted(CRATE_SRC.rglob("*.rs")):
        for line in path.read_text(encoding="utf-8").splitlines():
            code = line.split("//", 1)[0]
            if not re.search(r"\brun_deps_sync\s*\(", code):
                continue
            if re.search(r"\bfn\s+run_deps_sync\s*\(", code):
                continue  # definición, no invocación
            call_sites.add(path.relative_to(CRATE_SRC))

    assert call_sites == {
        Path("application/update.rs"),
        Path("cli/install_venv_deps.rs"),
    }
