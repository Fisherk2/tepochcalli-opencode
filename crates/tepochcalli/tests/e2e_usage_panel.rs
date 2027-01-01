//! P0-2: a missing flag in `--non-interactive` is a USAGE failure, not a
//! cancellation. The panel names what is missing and the corrective command — never
//! the `cancelled by user` Display of `UserAborted` (nobody cancelled) nor a
//! `estado:` cancellation line.

mod common;

use std::process::Stdio;

use common::helpers::bin;

fn state() -> tempfile::TempDir {
    tempfile::tempdir().expect("state home fixture")
}

/// `tepochcalli --non-interactive` without `--vault`: the cwd is the vault, so
/// the only thing that may be missing is the menu selection (no script). The directory is
/// never asked for nor is a cancellation asserted.
#[test]
fn home_non_interactive_without_vault_reports_menu_usage_not_cancel() {
    let state = state();
    let cwd = tempfile::tempdir().expect("cwd fixture");
    let out = bin()
        .arg("--non-interactive")
        .current_dir(cwd.path())
        .env("XDG_STATE_HOME", state.path())
        .env("LOCALAPPDATA", state.path())
        .stdin(Stdio::null())
        .output()
        .expect("spawn binary");

    assert_eq!(
        out.status.code(),
        Some(41),
        "stderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("menu selection failed"),
        "the only missing answer is the menu button:\n{stderr}"
    );
    assert!(
        !stderr.contains("missing: --vault"),
        "the vault is no longer a question:\n{stderr}"
    );
    assert!(!stderr.contains("status: cancelled"), "{stderr}");
    assert!(!stderr.contains("cancelled by user"), "{stderr}");
    assert!(
        !stderr.contains("tepochcalli failed"),
        "the menu had no script, not a failure:\n{stderr}"
    );
}

/// `update --non-interactive` without `--vault`: the cwd is the vault; with no installed
/// runtime the failure is a stage failure (2), not a missing-flag panel.
#[test]
fn update_non_interactive_without_vault_uses_cwd_and_fails_for_missing_install() {
    let state = state();
    let cwd = tempfile::tempdir().expect("cwd fixture");
    let out = bin()
        .args(["update", "--non-interactive"])
        .current_dir(cwd.path())
        .env("XDG_STATE_HOME", state.path())
        .env("LOCALAPPDATA", state.path())
        .stdin(Stdio::null())
        .output()
        .expect("spawn binary");

    assert_eq!(
        out.status.code(),
        Some(2),
        "stderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("no installation") && stderr.contains(cwd.path().to_str().unwrap()),
        "the cwd must be named as the target:\n{stderr}"
    );
    assert!(
        !stderr.contains("missing: --vault") && !stderr.contains("status: cancelled"),
        "no vault question was asked:\n{stderr}"
    );
    assert!(!stderr.contains("cancelled by user"), "{stderr}");
}

/// `remove --non-interactive` without `--vault`: the cwd is the vault. `--confirm`
/// travels because its absence remains a usage gate (2).
#[test]
fn remove_non_interactive_without_vault_uses_cwd_and_is_idempotent() {
    let state = state();
    let cwd = tempfile::tempdir().expect("cwd fixture");
    let out = bin()
        .args(["remove", "--non-interactive", "--confirm"])
        .current_dir(cwd.path())
        .env("XDG_STATE_HOME", state.path())
        .env("LOCALAPPDATA", state.path())
        .stdin(Stdio::null())
        .output()
        .expect("spawn binary");

    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("nothing to remove"),
        "an empty cwd has no runtime to remove:\n{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !stderr.contains("missing: --vault"),
        "no vault question was asked:\n{stderr}"
    );
    assert!(!stderr.contains("cancelled"), "{stderr}");
    assert!(!stderr.contains("cancelled by user"), "{stderr}");
}

/// `install --non-interactive` with an `--payload-url` override to a non-loopback
/// `http` mirror (TEST-NET-2, no real network): the L4-2 gate cannot ask for
/// consent without a TUI ⇒ usage
/// (a TLS transport or consent is missing), not cancellation. Today the usage arm
/// of `install_phases` returns `UserAborted.exit_code()` = 41.
#[test]
fn install_mirror_http_non_interactive_reports_usage() {
    let state = state();
    let vault = tempfile::tempdir().expect("vault fixture");
    let out = bin()
        .args([
            "install",
            "--non-interactive",
            "--skip-model",
            "--vault",
            vault.path().to_str().expect("utf8 vault path"),
            "--payload-url",
            "http://198.51.100.7/dl/p.tar.gz",
            "--payload-sha256",
            &"0".repeat(64),
        ])
        .env("XDG_STATE_HOME", state.path())
        .env("LOCALAPPDATA", state.path())
        .stdin(Stdio::null())
        .output()
        .expect("spawn binary");

    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(41), "stderr:\n{stderr}");
    assert!(
        stderr.contains("missing:"),
        "the panel must name what is missing:\n{stderr}"
    );
    assert!(!stderr.contains("cancelled"), "{stderr}");
    assert!(!stderr.contains("cancelled by user"), "{stderr}");
}

/// `config embedder --non-interactive` without `--confirm`: the missing flag is usage
/// (2, like `remove`), not cancellation (41). The panel keeps
/// naming `--confirm` as the corrective.
#[test]
fn config_embedder_non_interactive_without_confirm_reports_usage() {
    let state = state();
    let vault = tempfile::tempdir().expect("vault fixture");
    let out = bin()
        .args([
            "config",
            "embedder",
            "--non-interactive",
            "--vault",
            vault.path().to_str().expect("utf8 vault path"),
        ])
        .env("XDG_STATE_HOME", state.path())
        .env("LOCALAPPDATA", state.path())
        .stdin(Stdio::null())
        .output()
        .expect("spawn binary");

    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "stderr:\n{stderr}");
    assert!(
        stderr.contains("missing:") && stderr.contains("--confirm"),
        "the panel must name the missing flag:\n{stderr}"
    );
    assert!(!stderr.contains("cancelled"), "{stderr}");
    assert!(!stderr.contains("cancelled by user"), "{stderr}");
}

// Precedence 2 vs 41: with `--confirm` missing AND no TTY, the first-checked gate wins
// each command checks first. The order is contract (not uniform):
//   remove ···················· `--confirm` (2) → tty (41)
//   config embedder ···· tty (41) → `--confirm` (2)
//   update ············· `--payload*` (2, has no `--confirm`) → tty (41)
// The four cases are pinned here: with no TTY, stdin is `/dev/null` (not a terminal).

/// `remove` without `--confirm` and without TTY: the usage gate (2) precedes 41.
#[test]
fn remove_without_confirm_and_without_tty_exits_2_before_41() {
    let state = state();
    let cwd = tempfile::tempdir().expect("cwd fixture");
    let out = bin()
        .arg("remove")
        .current_dir(cwd.path())
        .env("XDG_STATE_HOME", state.path())
        .env("LOCALAPPDATA", state.path())
        .stdin(Stdio::null())
        .output()
        .expect("spawn binary");

    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "stderr:\n{stderr}");
    assert!(
        stderr.contains("--confirm"),
        "the usage gate names the missing flag:\n{stderr}"
    );
    assert!(
        !stderr.contains("no TTY detected"),
        "the usage gate wins: the TTY is not even consulted:\n{stderr}"
    );
}

/// `config embedder` without `--confirm` and without TTY: here the TTY goes first, so
/// the exit is 41 (cancellation) and the `--confirm` panel never gets emitted.
#[test]
fn config_embedder_without_confirm_and_without_tty_exits_41_before_2() {
    let state = state();
    let cwd = tempfile::tempdir().expect("cwd fixture");
    let out = bin()
        .args(["config", "embedder"])
        .current_dir(cwd.path())
        .env("XDG_STATE_HOME", state.path())
        .env("LOCALAPPDATA", state.path())
        .stdin(Stdio::null())
        .output()
        .expect("spawn binary");

    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(41), "stderr:\n{stderr}");
    assert!(
        stderr.contains("no TTY detected"),
        "the TTY is consulted before the `--confirm` gate:\n{stderr}"
    );
    assert!(
        !stderr.contains("missing: --confirm"),
        "the usage gate is not emitted: the TTY won:\n{stderr}"
    );
}

/// `update` with no TTY and with `--payload-url` with no sha: `update` has no
/// `--confirm`, and its usage gate (`--payload*`) precedes the TTY ⇒ 2, not 41.
#[test]
fn update_without_tty_and_without_sha_exits_2_before_41() {
    let state = state();
    let cwd = tempfile::tempdir().expect("cwd fixture");
    let out = bin()
        .args([
            "update",
            "--payload-url",
            "https://example.invalid/p.tar.gz",
        ])
        .current_dir(cwd.path())
        .env("XDG_STATE_HOME", state.path())
        .env("LOCALAPPDATA", state.path())
        .stdin(Stdio::null())
        .output()
        .expect("spawn binary");

    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "stderr:\n{stderr}");
    assert!(
        stderr.contains("needs --payload-sha256"),
        "the usage gate names the missing flag:\n{stderr}"
    );
    assert!(
        !stderr.contains("no TTY detected"),
        "the usage gate wins: the TTY is not even consulted:\n{stderr}"
    );
}
