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
//! Application layer (L3-1): after the git mv of
//! `archive.rs`/`fetch.rs` to `src/adapters/`, the application layer can now only
//! reach infra via the `adapters` module — never `use
//! crate::archive|fetch` (modules that no longer exist) nor the infra crates
//! (`ureq`, `tar`, `zip`, `flate2`) on its own.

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
/// An e2e file launches a process with `bin()` (the shared helper of
/// `tests/common/helpers.rs`) or with `Command::new`.
///
/// The guard is TEXTUAL (substring per line): it does not parse Rust. It looks for the marker
/// in any line that is not a comment (`//`) and requires it not glued
/// to an identifier (thus `..._no_bin()` does not count as a `bin()` call).
/// Declared limit: an alias or a macro hiding the spawn is not detected.
const SPAWN_MARKERS: &[&str] = &[
    concat!("Command", "::new"),
    concat!("std::process", "::Command"),
    concat!("bin", "()"),
];

/// `true` if `line` contains `marker` not glued to an identifier.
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

/// `true` if the target launches a process (markers, ignoring comments).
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
    // (in `use` or inline) is a violation, except for the composition root
    // explicit below. Infra crates are vetoed by name.
    let dir = manifest_dir().join("src").join("application");
    let files = std::fs::read_dir(&dir)
        .expect("src/application must exist")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "rs"))
        .collect::<Vec<_>>();
    assert!(!files.is_empty(), "src/application must contain .rs files");

    // TUI modules live under `adapters`, not in the root the plan cites.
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
    // Composition root: `installer.rs` + `installer_venv.rs` (uv bootstrap) and
    // `prereqs.rs` (`find_tool_in`) are the points where the application builds
    // infra by hand — a decision already documented. Any other file naming
    // `crate::adapters` breaks the boundary.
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
            // `contains` (not `starts_with`): also catches the inline form
            // `crate::adapters::x` inside an expression.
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
        "application/ touches neither adapters nor infra; only domain + ports:\n{}",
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

/// C7 / ADR-019 (Accepted 2026-12-01): the `ratatui`/`crossterm` TUI left
/// the console wizard's manifest. The `use` guard only looks at `src/`,
/// so a dependency reintroduced silently would pass unnoticed. Textual
/// parsing by sections (std only): the retired name may not appear in
/// `[dependencies]` nor `[dev-dependencies]`, not even as a table key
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
            // `[dependencies]`, `[dev-dependencies]` and their table variants
            // (`[dependencies.x]`) or by target (`[target.…​.dependencies]`).
            en_dependencias = matches!(seccion, "dependencies" | "dev-dependencies")
                || seccion.starts_with("dependencies.")
                || seccion.starts_with("dev-dependencies.")
                || seccion.ends_with(".dependencies")
                || seccion.ends_with(".dev-dependencies");
            if en_dependencias {
                let clave = seccion.rsplit('.').next().unwrap_or(seccion);
                if RETIRADAS.contains(&clave) {
                    violaciones.push(format!(
                        "line {}: retired dependency as table: {trimmed}",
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
                violaciones.push(format!("line {}: {trimmed}", n + 1));
            }
        }
    }
    assert!(
        violaciones.is_empty(),
        "ratatui/crossterm stay retired from the manifest (ADR-019/C7):\n{}",
        violaciones.join("\n")
    );
}
