//! CLI surface tests (T3): `--help`/`--version` per subcommand and
//! usage errors. The removed `reindex`/`uninstall`/`desinstall` names are
//! unknown subcommands (exit 2), never dispatched.

mod common;

use std::process::Stdio;

use common::helpers::bin;
use common::helpers::{stderr_text, stdout_text};

#[test]
fn top_level_help_mentions_all_subcommands() {
    let out = bin().arg("--help").output().expect("spawn binary");
    assert_eq!(out.status.code(), Some(0));
    let text = stdout_text(&out);
    for sub in ["install", "update", "config", "remove"] {
        assert!(text.contains(sub), "help must mention `{sub}`:\n{text}");
    }
}

/// `remove` is the canonical entry: the top-level help announces it and
/// `remove --help` documents its flags under that name.
#[test]
fn remove_is_the_canonical_help_and_dispatch_entry() {
    let out = bin()
        .args(["remove", "--help"])
        .output()
        .expect("spawn binary");
    assert_eq!(out.status.code(), Some(0));
    let text = stdout_text(&out);
    assert!(
        text.starts_with("Usage: uvx tepochcalli remove"),
        "remove --help must be the canonical entry:\n{text}"
    );
    for flag in ["--confirm", "--vault", "--non-interactive"] {
        assert!(
            text.contains(flag),
            "remove --help must document `{flag}`:\n{text}"
        );
    }

    // Without `--confirm` it is still a usage error.
    let out = bin()
        .arg("remove")
        .stdin(Stdio::null())
        .output()
        .expect("spawn binary");
    assert_eq!(out.status.code(), Some(2));
    assert!(
        stderr_text(&out).contains("--confirm"),
        "bare `remove` must explain the flag: {}",
        stderr_text(&out)
    );
}

/// `reindex`, `uninstall` and `desinstall` no longer exist as subcommands:
/// they fall to the `unknown subcommand` path (exit 2), with or without flags.
#[test]
fn removed_reindex_and_aliases_are_unknown_exit_2() {
    for sub in ["reindex", "uninstall", "desinstall"] {
        for extra in [
            vec![],
            vec!["--help"],
            vec!["--confirm", "--non-interactive"],
        ] {
            let out = bin()
                .arg(sub)
                .args(extra.iter().copied())
                .stdin(Stdio::null())
                .output()
                .expect("spawn binary");
            assert_eq!(
                out.status.code(),
                Some(2),
                "`{sub}` {extra:?} must be unknown (exit 2), stderr:\n{}",
                stderr_text(&out)
            );
            assert!(
                stderr_text(&out).contains(&format!("unknown subcommand: {sub}")),
                "`{sub}` must be named as unknown:\n{}",
                stderr_text(&out)
            );
            assert!(
                stdout_text(&out).is_empty(),
                "`{sub}` must not print to stdout:\n{}",
                stdout_text(&out)
            );
        }
    }
}

#[test]
fn top_level_version_reports_crate_version() {
    let out = bin().arg("--version").output().expect("spawn binary");
    assert_eq!(out.status.code(), Some(0));
    let text = stdout_text(&out);
    assert!(
        text.contains(env!("CARGO_PKG_VERSION")),
        "version must report crate version:\n{text}"
    );
}

#[test]
fn each_subcommand_supports_help_and_version() {
    for args in [
        vec!["install", "--help"],
        vec!["update", "--help"],
        vec!["config", "--help"],
        vec!["remove", "--help"],
        vec!["install", "--version"],
        vec!["update", "--version"],
        vec!["config", "--version"],
        vec!["remove", "--version"],
    ] {
        let out = bin().args(&args).output().expect("spawn binary");
        assert_eq!(out.status.code(), Some(0), "args {args:?} must exit 0");
    }
}

#[test]
fn bare_invocation_opens_the_menu_and_never_dumps_usage() {
    // H5 (T9): no subcommand ⇒ the menu, not a usage error. Without a TTY
    // there is no menu to draw, so the wizard aborts typed (41) after naming
    // the missing TTY — it never prints usage and never hangs.
    let out = bin().stdin(Stdio::null()).output().expect("spawn binary");
    assert_eq!(out.status.code(), Some(41));
    let combined = stdout_text(&out) + &stderr_text(&out);
    assert!(
        !combined.contains("Usage:"),
        "the menu is not a usage error:\n{combined}"
    );
    assert!(
        combined.contains("no TTY"),
        "the abort must name the missing terminal:\n{combined}"
    );
}

#[test]
fn non_interactive_menu_without_a_script_aborts_typed() {
    // Checklist T9: `--non-interactive` with no script ⇒ typed `UserAborted`,
    // never a hang. The cwd resolves the vault; what is missing is the button.
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let out = bin()
            .arg("--non-interactive")
            .stdin(Stdio::null())
            .output()
            .expect("spawn binary");
        let _ = tx.send(out);
    });
    let out = rx
        .recv_timeout(std::time::Duration::from_secs(15))
        .expect("`tepochcalli --non-interactive` blocked on closed stdin");
    assert_eq!(out.status.code(), Some(41));
}

#[test]
fn explicit_subcommands_never_open_the_menu() {
    // "Change Embedder" only exists in the H5 menu: if it shows up in a
    // subcommand's help, the dispatch leaked into the menu path.
    for args in [
        vec!["install", "--help"],
        vec!["update", "--help"],
        vec!["remove", "--help"],
    ] {
        let out = bin().args(&args).output().expect("spawn binary");
        assert_eq!(out.status.code(), Some(0), "args {args:?} must exit 0");
        let text = stdout_text(&out);
        assert!(
            text.starts_with("Usage: uvx tepochcalli"),
            "args {args:?} must print its own usage:\n{text}"
        );
        assert!(
            !text.contains("Change Embedder"),
            "args {args:?} opened the menu:\n{text}"
        );
    }
}

#[test]
fn config_without_subcommand_fails_with_usage() {
    let out = bin().arg("config").output().expect("spawn binary");
    assert!(
        out.status.code().unwrap_or(0) != 0,
        "`config` bare must exit non-zero"
    );
    let combined = stdout_text(&out) + &stderr_text(&out);
    assert!(
        combined.to_lowercase().contains("usage"),
        "`config` bare must print usage, got:\n{combined}"
    );
}

#[test]
fn remove_without_confirm_is_usage_error_not_stub() {
    // L4-3: bare `remove` is a usage error (exit 2) — the `--confirm` gate
    // runs before the TTY check and `Stdio::null` keeps
    // the result deterministic.
    let out = bin()
        .arg("remove")
        .stdin(Stdio::null())
        .output()
        .expect("spawn binary");
    assert_eq!(out.status.code(), Some(2));
    assert!(
        stderr_text(&out).contains("--confirm"),
        "bare `remove` must explain the flag, got:\n{}",
        stderr_text(&out)
    );
    assert!(
        !stderr_text(&out).contains("not yet implemented"),
        "the T7 stub is gone; T17 owns this subcommand"
    );

    // With `--confirm` and no TTY, the usual typed abort (41) returns.
    let out = bin()
        .args(["remove", "--confirm"])
        .stdin(Stdio::null())
        .output()
        .expect("spawn binary");
    assert_eq!(out.status.code(), Some(41));
}

#[test]
fn empty_payload_override_values_are_a_usage_error_not_a_network_install() {
    // GAP 7: `--payload-url "$URL"` with an empty `$URL` (or `--payload ""`)
    // used to be filtered out as "flag absent", so the install silently fell
    // through to the versioned release asset — a network install born of a
    // shell typo. Empty must be a usage error (exit 2) instead.
    //
    // Mechanism proving "no HTTP client was ever constructed": the release
    // base points at a dead loopback port, so any fall-through can only end in
    // a network exit (20) or a typed failure — never 2 with this message. The
    // client is built later, inside `run_phases`, after F1/F2.
    let dir = tempfile::tempdir().expect("tempdir");
    let vault = dir.path().join("v");
    let vault = vault.to_str().expect("utf8 tmp");
    for (flag, args) in [
        ("--payload-url", vec!["--payload-url="]),
        ("--payload-url", vec!["--payload-url", ""]),
        ("--payload-sha256", vec!["--payload-sha256="]),
        ("--payload-sha256", vec!["--payload-sha256", ""]),
        ("--payload", vec!["--payload="]),
        ("--payload", vec!["--payload", ""]),
    ] {
        let out = bin()
            .args(["install", "--non-interactive", "--vault", vault])
            .args(&args)
            .env("TEPOCHCALLI_RELEASE_BASE_URL", "http://127.0.0.1:9")
            .output()
            .expect("spawn install");
        let err = stderr_text(&out);
        assert_eq!(
            out.status.code(),
            Some(2),
            "args {args:?} must be a usage error, stderr:\n{err}"
        );
        assert!(
            err.contains(flag),
            "the failure must name `{flag}` for {args:?}, got:\n{err}"
        );
        assert!(
            err.contains("empty"),
            "the failure must say the value is empty for {args:?}, got:\n{err}"
        );
    }
}

#[test]
fn config_embedder_is_implemented_not_a_stub() {
    // S5: `--help` documents the real change/delete flags (no auto-GC flag).
    let out = bin()
        .args(["config", "embedder", "--help"])
        .output()
        .expect("spawn binary");
    assert_eq!(out.status.code(), Some(0));
    let text = stdout_text(&out);
    for flag in ["--vault", "--non-interactive", "--confirm"] {
        assert!(text.contains(flag), "help must document `{flag}`:\n{text}");
    }
    assert!(
        !text.contains("--keep-previous"),
        "the auto-GC died with the swap: there is no flag to inherit:\n{text}"
    );
    // No TTY + no `--non-interactive` ⇒ typed abort (41), never a hang and
    // never the old stub. `Stdio::null` keeps this deterministic with or
    // without a terminal attached.
    let out = bin()
        .args(["config", "embedder"])
        .stdin(Stdio::null())
        .output()
        .expect("spawn binary");
    assert_eq!(out.status.code(), Some(41));
    assert!(
        !stderr_text(&out).contains("not yet implemented"),
        "the stub is gone; T16 owns this subcommand"
    );
    // `--non-interactive` without `--vault` ⇒ the cwd is the target: the
    // swap's dead-proxy preflight fails typed (never a vault prompt, never a
    // hang).
    let cwd = tempfile::tempdir().expect("cwd fixture");
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let out = bin()
            .args(["config", "embedder", "--non-interactive", "--confirm"])
            .current_dir(cwd.path())
            .env("ALL_PROXY", "http://127.0.0.1:9")
            .env("HTTPS_PROXY", "http://127.0.0.1:9")
            .env_remove("NO_PROXY")
            .env_remove("no_proxy")
            .stdin(Stdio::null())
            .output()
            .expect("spawn binary");
        let _ = tx.send(out);
    });
    let out = rx
        .recv_timeout(std::time::Duration::from_secs(15))
        .expect("`config embedder --non-interactive` must not hang on a vault prompt");
    assert!(
        out.status.code().unwrap_or(0) != 0,
        "the dead proxy must fail the preflight:\n{}",
        stderr_text(&out)
    );
    assert!(
        !stderr_text(&out).contains("vault selection failed"),
        "the cwd must resolve the vault without asking:\n{}",
        stderr_text(&out)
    );
}
