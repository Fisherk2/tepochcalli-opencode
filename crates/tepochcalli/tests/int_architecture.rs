//! Architecture guard (T4): `src/domain/` is pure — no I/O, no adapters,
//! no third-party infra crates. Mirrors the Phase 1 Python guard
//! (`tests/unit/test_architecture.py`).
//!
//! Fails if any `src/domain/*.rs` line opens a forbidden `use`.
//! (T4 also asserted `src/adapters/` did not exist yet; T5 owns it now.)
//!
//! Also guards the test tier (`tests_layout_uses_tier_prefix` and friends):
//! the tier is readable from the filename, so a misfiled target fails here
//! instead of a reviewer's memory.
//!
//! `application_has_no_infra_imports` (L3-1): tras el git mv de
//! `archive.rs`/`fetch.rs` a `src/adapters/`, la capa de aplicación ya solo
//! puede alcanzar la infra vía el módulo `adapters` — nunca `use
//! crate::archive|fetch` (módulos que ya no existen) ni los crates de infra
//! (`ureq`, `tar`, `zip`, `flate2`) por su cuenta.

use std::path::{Path, PathBuf};

const FORBIDDEN_USE_PREFIXES: &[&str] = &[
    "use std::fs",
    "use std::process",
    "use std::net",
    "use crate::adapters",
    "use crate::archive",
    "use crate::fetch",
    "use crate::ports",
    "use tar",
    "use zip",
    "use flate2",
    "use sha2",
    "use ureq",
    "use sysinfo",
    "use dialoguer",
    "use clap",
];

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// `tests/*.rs` (Cargo's plain auto-discovered targets). `tests/common/` is
/// support code, not a target, so it is out of scope by construction.
fn test_targets() -> Vec<PathBuf> {
    let tests = manifest_dir().join("tests");
    let mut files = std::fs::read_dir(&tests)
        .expect("tests/ must exist")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && p.extension().is_some_and(|e| e == "rs"))
        .collect::<Vec<_>>();
    files.sort();
    files
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// `^(int|e2e)_[a-z0-9_]+\.rs$` without pulling in a regex dependency.
fn has_tier_prefix(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".rs") else {
        return false;
    };
    let topic = stem
        .strip_prefix("int_")
        .or_else(|| stem.strip_prefix("e2e_"));
    match topic {
        Some(topic) => {
            !topic.is_empty()
                && topic
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        }
        None => false,
    }
}

/// Built at compile time so this file does not contain the marker it forbids.
/// Un fichero e2e lanza un proceso con `bin()` (el helper compartido de
/// `tests/common/helpers.rs`) o con `Command::new`.
///
/// El guard es TEXTUAL (substring por línea): no parsea Rust. Busca el marcador
/// en cualquier línea que no sea comentario (`//`) y exige que no venga pegado
/// a un identificador (así `..._no_bin()` no cuenta como llamada a `bin()`).
/// Límite declarado: un alias o una macro que esconda el spawn no se detecta.
const SPAWN_MARKERS: &[&str] = &[
    concat!("Command", "::new"),
    concat!("std::process", "::Command"),
    concat!("bin", "()"),
];

/// `true` si `line` contiene `marker` sin ir pegado a un identificador.
fn has_marker(line: &str, marker: &str) -> bool {
    let mut from = 0;
    while let Some(pos) = line[from..].find(marker) {
        let at = from + pos;
        let glued = line[..at]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
        if !glued {
            return true;
        }
        from = at + marker.len();
    }
    false
}

/// `true` si el target lanza un proceso (marcadores, ignorando comentarios).
fn source_spawns(src: &str) -> bool {
    src.lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .any(|line| SPAWN_MARKERS.iter().any(|marker| has_marker(line, marker)))
}

#[test]
fn tests_layout_uses_tier_prefix() {
    let files = test_targets();
    assert!(!files.is_empty(), "tests/ must contain .rs targets");
    let offenders = files
        .iter()
        .map(|f| file_name(f))
        .filter(|name| !has_tier_prefix(name))
        .collect::<Vec<_>>();
    assert!(
        offenders.is_empty(),
        "every tests/*.rs must be `int_<topic>.rs` (no subprocess) or \
         `e2e_<topic>.rs` (spawns the binary or a shell script):\n{}",
        offenders.join("\n")
    );
}

#[test]
fn e2e_tests_spawn_a_process() {
    let offenders = test_targets()
        .iter()
        .filter(|f| file_name(f).starts_with("e2e_"))
        .filter(|f| {
            let src = std::fs::read_to_string(f).expect("test target readable");
            !source_spawns(&src)
        })
        .map(|f| file_name(f))
        .collect::<Vec<_>>();
    assert!(
        offenders.is_empty(),
        "e2e_*.rs must spawn a real process ({}); these do not — file them as int_*:\n{}",
        SPAWN_MARKERS.join(" or "),
        offenders.join("\n")
    );
}

#[test]
fn int_tests_do_not_spawn_a_process() {
    let offenders = test_targets()
        .iter()
        .filter(|f| file_name(f).starts_with("int_"))
        .filter(|f| {
            let src = std::fs::read_to_string(f).expect("test target readable");
            source_spawns(&src)
        })
        .map(|f| file_name(f))
        .collect::<Vec<_>>();
    assert!(
        offenders.is_empty(),
        "int_*.rs must stay in-process; these spawn a process — file them as e2e_*:\n{}",
        offenders.join("\n")
    );
}

#[test]
fn application_has_no_infra_imports() {
    // `src/application/` depende de `domain` + `ports`: nombrar `adapters`
    // (en `use` o inline) es una violación, salvo el composition root
    // explícito de abajo. Los crates de infra quedan vetados por nombre.
    let dir = manifest_dir().join("src").join("application");
    let files = std::fs::read_dir(&dir)
        .expect("src/application must exist")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "rs"))
        .collect::<Vec<_>>();
    assert!(!files.is_empty(), "src/application must contain .rs files");

    // Los módulos de TUI viven bajo `adapters`, no en la raíz que cita el plan.
    const FORBIDDEN: &[&str] = &[
        "use crate::archive",
        "use crate::fetch",
        "use ureq",
        "use tar",
        "use zip",
        "use flate2",
        "use ratatui",
        "use crossterm",
        "use dialoguer",
        "use indicatif",
        "use crate::adapters::ui_ratatui",
        "use crate::adapters::ui_selection",
    ];
    // Composition root: `installer.rs` + `installer_venv.rs` (bootstrap de `uv`) y
    // `prereqs.rs` (`find_tool_in`) son los puntos donde la aplicación construye
    // infra a mano — decisión ya documentada. Cualquier otro fichero que nombre
    // `crate::adapters` rompe la frontera.
    const COMPOSITION_ROOT: &[&str] = &["installer.rs", "installer_venv.rs", "prereqs.rs"];
    let mut violations = Vec::new();
    for file in &files {
        if COMPOSITION_ROOT.iter().any(|name| file_name(file) == *name) {
            continue;
        }
        let src = std::fs::read_to_string(file).expect("application file readable");
        for (n, line) in src.lines().enumerate() {
            let trimmed = line.trim_start();
            if trimmed.starts_with("//") {
                continue;
            }
            // `contains` (no `starts_with`): caza también la forma inline
            // `crate::adapters::x` dentro de una expresión.
            if trimmed.contains("crate::adapters") {
                violations.push(format!(
                    "{}:{}: application reaches `adapters` directly: {}",
                    file.display(),
                    n + 1,
                    trimmed
                ));
            }
            if FORBIDDEN.iter().any(|p| trimmed.starts_with(p)) {
                violations.push(format!(
                    "{}:{}: infra import escapes `adapters`: {}",
                    file.display(),
                    n + 1,
                    trimmed
                ));
            }
        }
    }
    assert!(
        violations.is_empty(),
        "application/ no toca adapters ni infra; solo domain + ports:\n{}",
        violations.join("\n")
    );
}

#[test]
fn domain_has_no_infra_imports() {
    let domain = manifest_dir().join("src").join("domain");
    let mut files = std::fs::read_dir(&domain)
        .expect("src/domain must exist")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "rs"))
        .collect::<Vec<_>>();
    files.sort();
    assert!(!files.is_empty(), "src/domain must contain .rs files");

    let mut violations = Vec::new();
    for file in &files {
        let src = std::fs::read_to_string(file).expect("domain file readable");
        for (n, line) in src.lines().enumerate() {
            let trimmed = line.trim_start();
            if FORBIDDEN_USE_PREFIXES
                .iter()
                .any(|p| trimmed.starts_with(p))
            {
                violations.push(format!(
                    "{}:{}: forbidden import: {}",
                    file.display(),
                    n + 1,
                    trimmed
                ));
            }
        }
    }
    assert!(
        violations.is_empty(),
        "domain/ must stay pure (no I/O, adapters, or infra crates):\n{}",
        violations.join("\n")
    );
}

/// C7 / ADR-019 (Accepted 2026-12-01): la TUI `ratatui`/`crossterm` salió
/// del manifest del wizard de consola. El guard de `use` solo mira `src/`,
/// así que una dependencia reintroducida en silencio pasaría sin más. Parseo
/// textual por secciones (std only): el nombre retirado no puede aparecer en
/// `[dependencies]` ni `[dev-dependencies]`, ni siquiera como clave de tabla
/// `[dependencies.ratatui]`.
#[test]
fn el_manifest_no_reintegra_ratatui_ni_crossterm() {
    let manifest =
        std::fs::read_to_string(manifest_dir().join("Cargo.toml")).expect("Cargo.toml legible");
    const RETIRADAS: &[&str] = &["ratatui", "crossterm"];
    let mut en_dependencias = false;
    let mut violaciones = Vec::new();
    for (n, line) in manifest.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            let seccion = trimmed.trim_start_matches('[').trim_end_matches(']');
            // `[dependencies]`, `[dev-dependencies]` y sus variantes de
            // tabla (`[dependencies.x]`) o por target (`[target.…​.dependencies]`).
            en_dependencias = matches!(seccion, "dependencies" | "dev-dependencies")
                || seccion.starts_with("dependencies.")
                || seccion.starts_with("dev-dependencies.")
                || seccion.ends_with(".dependencies")
                || seccion.ends_with(".dev-dependencies");
            if en_dependencias {
                let clave = seccion.rsplit('.').next().unwrap_or(seccion);
                if RETIRADAS.contains(&clave) {
                    violaciones.push(format!(
                        "línea {}: dependencia retirada como tabla: {trimmed}",
                        n + 1
                    ));
                }
            }
            continue;
        }
        if !en_dependencias || trimmed.starts_with('#') {
            continue;
        }
        for nombre in RETIRADAS {
            let es_clave = trimmed
                .strip_prefix(nombre)
                .is_some_and(|resto| resto.starts_with([' ', '=', '.', '\t']));
            if es_clave {
                violaciones.push(format!("línea {}: {trimmed}", n + 1));
            }
        }
    }
    assert!(
        violaciones.is_empty(),
        "ratatui/crossterm siguen retirados del manifest (ADR-019/C7):\n{}",
        violaciones.join("\n")
    );
}
