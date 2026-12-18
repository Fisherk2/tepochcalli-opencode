//! Fixture helpers and for the shared binary, used by the targets (T19).
//!
//! `common/` is not a Cargo target: the `int_architecture` guard does not see it.

use std::path::Path;
use std::process::{Command, Output};

use sha2::Digest as _;

/// `true` when running as root on Linux (`/proc/self/status`): tests that depend on
/// `0o555` preventing deletion must be skipped. No new dependencies.
pub fn running_as_root() -> bool {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| s.lines().find(|l| l.starts_with("Uid:")).map(str::to_owned))
        .and_then(|l| l.split_whitespace().nth(1).map(str::to_owned))
        .is_some_and(|uid| uid == "0")
}

/// Hex SHA-256 hash of `bytes` (payload/checksum fixtures).
pub fn sha256_hex(bytes: &[u8]) -> String {
    sha2::Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The wizard's real binary for the e2e tests.
pub fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_tepochcalli"))
}

pub fn stdout_text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

pub fn stderr_text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// Writes `body` to `root/rel`, creating parent directories.
pub fn write_rel(root: &Path, rel: &str, body: &str) {
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("fixture parent dir");
    }
    std::fs::write(path, body).expect("fixture write");
}

/// Writes `body` to `path`, creating parent directories.
pub fn write_path(path: &Path, body: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("fixture parents");
    }
    std::fs::write(path, body).expect("fixture write");
}
