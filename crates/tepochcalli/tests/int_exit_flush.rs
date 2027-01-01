//! S7 exit contract (TDD regression 2026-12-08): the documented log flush
//! in `main.rs`/`adapters::logging` must also happen on
//! salidas ≠ 0.
//!
//! `std::process::exit` does not run destructors, so the `WorkerGuard`
//! only dumps its buffer if `main` drops the guard BEFORE exiting. The test
//! is structural ON PURPOSE: in tracing-appender 0.2.5 the worker writes
//! as soon as it wakes (microsecond race against the exit), so
//! asserting "last trail line present in the file after a ≠ 0 exit"
//! would be random red/green; the order in the source is the contract
//! observable and deterministic. A `main` returning `ExitCode` without
//! `process::exit` also complies (destructors run by scope).
//!
//! Tier: `int_*` — no child process.

const MAIN_SRC: &str = include_str!("../src/main.rs");

/// Byte offset of the first appearance of `needle` in code (ignores comment
/// lines: `main`'s documentation cites `std::process::exit`).
fn code_offset(needle: &str) -> Option<usize> {
    let mut offset = 0;
    for line in MAIN_SRC.split_inclusive('\n') {
        if !line.trim_start().starts_with("//") {
            if let Some(at) = line.find(needle) {
                return Some(offset + at);
            }
        }
        offset += line.len();
    }
    None
}

#[test]
fn main_suelta_el_guard_de_log_antes_de_process_exit() {
    // Without `process::exit` there is no shortcut skipping destructors: the drop by
    // scope upon leaving `main` already guarantees the flush.
    let Some(exit_at) = code_offset("std::process::exit") else {
        return;
    };
    let init_line = MAIN_SRC
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .find(|line| line.contains("init_logging()"))
        .expect("main initializes levelled logging (S7)");
    // The binding the guard is tied to (`let logging =` / `let _logging =`).
    let binding = init_line
        .trim_start()
        .strip_prefix("let ")
        .and_then(|rest| rest.split_once(" ="))
        .map(|(name, _)| name.trim())
        .expect("init_logging is tied to a named binding so it can be dropped");
    let drop_marker = format!("drop({binding})");
    let drop_at = code_offset(&drop_marker)
        .unwrap_or_else(|| panic!("main must drop the guard explicitly: {drop_marker}"));
    assert!(
        drop_at < exit_at,
        "the log guard drop must go BEFORE process::exit (flush on != 0 exits)"
    );
}
