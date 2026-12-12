//! CLI surface tests (T3): `--help`/`--version` per subcommand,
//! usage errors, and the T17 ownership of `reindex`/`uninstall`
//! (the old T7+ stubs are gone: each explains its own usage now).

mod common;

use std::process::Stdio;

use common::helpers::bin;
use common::helpers::{stderr_text, stdout_text};

#[test]
fn top_level_help_mentions_all_subcommands() {
    let out = bin().arg("--help").output().expect("spawn binary");
    assert_eq!(out.status.code(), Some(0));
    let text = stdout_text(&out);
    for sub in ["install", "update", "config", "reindex", "remove"] {
        assert!(text.contains(sub), "help must mention `{sub}`:\n{text}");
    }
}

/// `remove` es la entrada canónica: el help de primer nivel la anuncia y
/// `remove --help` documenta sus flags bajo ese nombre.
#[test]
fn remove_is_the_canonical_help_and_dispatch_entry() {
    let out = bin()
        .args(["remove", "--help"])
        .output()
        .expect("spawn binary");
    assert_eq!(out.status.code(), Some(0));
    let text = stdout_text(&out);
    assert!(
        text.starts_with("Usage: tepochcalli remove"),
        "remove --help debe ser la entrada canónica:\n{text}"
    );
    for flag in ["--confirm", "--vault", "--non-interactive"] {
        assert!(
            text.contains(flag),
            "remove --help debe documentar `{flag}`:\n{text}"
        );
    }

    // Sin `--confirm` sigue siendo error de uso (mismo gate que reindex).
    let out = bin()
        .arg("remove")
        .stdin(Stdio::null())
        .output()
        .expect("spawn binary");
    assert_eq!(out.status.code(), Some(2));
    assert!(
        stderr_text(&out).contains("--confirm"),
        "bare `remove` debe explicar el flag: {}",
        stderr_text(&out)
    );
}

/// Los alias `uninstall`/`desinstall` siguen despachando, pero avisan en
/// stderr: nombran `remove` y la versión estable 0.1.0 en que expiran.
#[test]
fn deprecated_uninstall_and_desinstall_aliases_warn_and_still_work() {
    for alias in ["uninstall", "desinstall"] {
        let out = bin()
            .args([alias, "--help"])
            .output()
            .expect("spawn binary");
        assert_eq!(out.status.code(), Some(0), "{alias} --help must exit 0");
        let warning = stderr_text(&out).to_lowercase();
        assert!(
            warning.contains("deprecat"),
            "{alias} debe avisar de la deprecación: {warning}"
        );
        assert!(
            warning.contains("remove"),
            "{alias} debe nombrar `remove`: {warning}"
        );
        assert!(
            warning.contains("0.1.0"),
            "{alias} debe fechar el retiro en 0.1.0: {warning}"
        );
        assert!(
            stdout_text(&out).starts_with("Usage: tepochcalli remove"),
            "el alias debe enrutar al help canónico:\n{}",
            stdout_text(&out)
        );

        // El alias todavía despacha: --confirm sin TTY da el abort tipado (41).
        let out = bin()
            .args([alias, "--confirm"])
            .stdin(Stdio::null())
            .output()
            .expect("spawn binary");
        assert_eq!(out.status.code(), Some(41), "{alias} ya no despacha");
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
        vec!["reindex", "--help"],
        vec!["uninstall", "--help"],
        vec!["install", "--version"],
        vec!["update", "--version"],
        vec!["config", "--version"],
        vec!["reindex", "--version"],
        vec!["uninstall", "--version"],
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
    // Checklist T9: `--non-interactive` sin guion ⇒ `UserAborted` tipado,
    // nunca un cuelgue. El cwd resuelve el vault; lo que falta es el botón.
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
        vec!["reindex", "--help"],
        vec!["uninstall", "--help"],
    ] {
        let out = bin().args(&args).output().expect("spawn binary");
        assert_eq!(out.status.code(), Some(0), "args {args:?} must exit 0");
        let text = stdout_text(&out);
        assert!(
            text.starts_with("Usage: tepochcalli"),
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
fn reindex_without_confirm_is_usage_error_not_stub() {
    // T17: bare `reindex` is a usage error (exit 2), never the old stub.
    // The `--confirm` gate runs before any TTY check, so no stdin setup is
    // needed for a deterministic result.
    let out = bin().arg("reindex").output().expect("spawn binary");
    assert_eq!(
        out.status.code(),
        Some(2),
        "bare `reindex` must exit 2 (needs --confirm)"
    );
    let err = stderr_text(&out);
    assert!(
        err.contains("--confirm"),
        "bare `reindex` must explain the missing flag, got:\n{err}"
    );
    assert!(
        !err.contains("not yet implemented"),
        "the T7 stub is gone; T17 owns this subcommand"
    );
}

#[test]
fn remove_without_confirm_is_usage_error_not_stub() {
    // L4-3: bare `remove` es usage error (exit 2) — el gate `--confirm`
    // corre antes del check TTY (patrón reindex) y `Stdio::null` mantiene
    // el resultado determinista.
    let out = bin()
        .arg("remove")
        .stdin(Stdio::null())
        .output()
        .expect("spawn binary");
    assert_eq!(out.status.code(), Some(2));
    assert!(
        stderr_text(&out).contains("--confirm"),
        "bare `remove` debe explicar el flag, got:\n{}",
        stderr_text(&out)
    );
    assert!(
        !stderr_text(&out).contains("not yet implemented"),
        "the T7 stub is gone; T17 owns this subcommand"
    );

    // Con `--confirm` y sin TTY vuelve el abort tipado de siempre (41).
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
        "el auto-GC murió con el swap: no hay flag que herede:\n{text}"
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
