//! Real SIGINT (`kill -INT`) over the maintenance commands: each one
//! must translate the signal to its OWN token (41 + discarded staging or left
//! for the next run), not die with 130 mid-copy.
//!
//! `remove` and `update` are taken to a long, observable window
//! (thousands of entries / a sleeping `python`) before the signal; thus the
//! test is deterministic without depending on wall times. `config embedder`
//! cannot reach a cancellable phase without network/model (the id is typed and the
//! gate downloads ~470 MB): the limit is declared and its wiring is pinned by
//! `int_cancel_scopes.rs`.

#![cfg(unix)]

mod common;

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use common::helpers::{bin, stderr_text};

/// Enough entries for copying/overwriting to take seconds: the
/// signal arrives with guaranteed pending work.
const MANY: usize = 20_000;

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().expect("fixture tempdir")
}

fn write(path: &Path, body: &[u8]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("fixture dir");
    }
    std::fs::write(path, body).expect("fixture file");
}

/// `true` if the vault already has the ADR-022 staging.
fn staging_dir(vault: &Path) -> Option<PathBuf> {
    std::fs::read_dir(vault)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .find(|path| {
            path.file_name().is_some_and(|name| {
                let name = name.to_string_lossy();
                name == tepochcalli::STAGING_DIR
                    || name
                        .strip_prefix(tepochcalli::STAGING_DIR)
                        .is_some_and(|rest| rest.starts_with('-'))
            })
        })
}

fn spawn(args: &[&str]) -> Child {
    bin()
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("binary spawn")
}

/// `kill -INT <pid>` without `libc`: only to the child, never to the test's group.
fn sigint(child: &Child) {
    let status = Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .expect("kill disponible");
    assert!(status.success(), "kill -INT failed: {status:?}");
}

/// Waits for the condition up to 10 s (1 ms spin): the fixture guarantees it
/// arrives. `false` = it never happened (the test must fail with its message).
fn wait_until(mut ready: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if ready() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    false
}

fn finish(child: Child) -> (i32, String) {
    let out = child.wait_with_output().expect("child wait");
    (out.status.code().unwrap_or(-1), stderr_text(&out))
}

/// Vault with the three H8 scopes, a blocking entry (thousands of
/// files: staging deletion takes long) and a user note.
fn remove_fixture() -> tempfile::TempDir {
    let vault = tmp();
    for index in 0..MANY {
        write(
            &vault.path().join(format!(".opencode/bulk/f{index}.md")),
            b"x",
        );
    }
    write(&vault.path().join(".opencode/agents/x.md"), b"# agente\n");
    write(
        &vault.path().join(".tepochcalli/tepochcalli.toml"),
        b"[embedding]\nprovider = \"none\"\n",
    );
    write(
        &vault.path().join(".tepochcalli/pyproject.toml"),
        b"[project]\nversion = \"0.1.0\"\n",
    );
    write(&vault.path().join("opencode.json"), b"{}\n");
    write(&vault.path().join("00-resources/nota.md"), b"# nota\n");
    vault
}

/// `remove` mid-deletion: SIGINT exits 41 and does NOT leave a named backup.
/// The next run cleans the pending staging (ADR-022 §2).
#[test]
fn remove_con_sigint_sale_41_sin_backup_y_la_siguiente_corrida_termina() {
    let vault = remove_fixture();
    let path = vault.path().to_str().expect("utf8");
    let child = spawn(&["remove", "--vault", path, "--confirm", "--non-interactive"]);
    assert!(
        wait_until(|| staging_dir(vault.path()).is_some()),
        "the staging appears before the signal (fixture too small)"
    );

    sigint(&child);
    let (code, stderr) = finish(child);

    assert!(
        code == 41 || code == 0,
        "SIGINT in remove exits 41 (or 0 if it finished): {code}\n{stderr}"
    );
    assert!(
        !std::fs::read_dir(vault.path())
            .expect("vault readable")
            .flatten()
            .any(|entry| entry
                .file_name()
                .to_string_lossy()
                .starts_with(".tepochcalli-backup-")),
        "remove creates no named backups"
    );
    assert_eq!(
        std::fs::read(vault.path().join("00-resources/nota.md")).expect("nota"),
        b"# nota\n",
        "the user's notes are never touched"
    );

    // Next run finishes whatever the signal left (staging included).
    let child = spawn(&["remove", "--vault", path, "--confirm", "--non-interactive"]);
    let (code, stderr) = finish(child);
    assert_eq!(code, 0, "the next run finishes the remove\n{stderr}");
    for scope in [".opencode", ".tepochcalli", "opencode.json"] {
        assert!(
            !vault.path().join(scope).exists(),
            "{scope} disappears at the end"
        );
    }
    assert_eq!(
        std::fs::read(vault.path().join("00-resources/nota.md")).expect("nota"),
        b"# nota\n"
    );
}

/// Payload with thousands of entries and an `AGENTS.md` the vault already has.
fn update_fixture() -> (tempfile::TempDir, tempfile::TempDir) {
    let vault = tmp();
    write(&vault.path().join("AGENTS.md"), "# mío\n".as_bytes());
    write(
        &vault.path().join(".tepochcalli/pyproject.toml"),
        b"[project]\nversion = \"0.1.0\"\n",
    );
    let payload = tmp();
    write(&payload.path().join("AGENTS.md"), b"# nuevo\n");
    for index in 0..MANY {
        write(
            &payload.path().join(format!(".opencode/bulk/f{index}.md")),
            b"y",
        );
    }
    (vault, payload)
}

/// `update` mid-staging (thousands of copies): SIGINT discards the staging,
/// publishes nothing, leaves no `.bak` and exits 41.
#[test]
fn update_con_sigint_sale_41_y_descarta_el_staging() {
    let (vault, payload) = update_fixture();
    let path = vault.path().to_str().expect("utf8");
    let source = payload.path().to_str().expect("utf8");
    let child = spawn(&[
        "update",
        "--vault",
        path,
        "--payload",
        source,
        "--non-interactive",
    ]);
    assert!(
        wait_until(|| {
            staging_dir(vault.path()).is_some_and(|staging| {
                std::fs::read_dir(staging.join(".opencode/bulk"))
                    .is_ok_and(|mut entries| entries.next().is_some())
            })
        }),
        "the staging starts before the signal"
    );

    sigint(&child);
    let (code, stderr) = finish(child);

    assert_eq!(code, 41, "SIGINT in update exits 41, not 130\n{stderr}");
    assert_eq!(
        std::fs::read(vault.path().join("AGENTS.md")).expect("AGENTS.md"),
        "# mío\n".as_bytes(),
        "nothing is published while the staging is half-way"
    );
    assert!(
        !vault.path().join(".opencode/bulk").exists(),
        "no staging file is published"
    );
    assert!(
        staging_dir(vault.path()).is_none(),
        "cancelling discards the staging (ADR-022)"
    );
    assert_eq!(count_baks(vault.path()), 0, "no .bak anywhere");
}

fn count_baks(dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| {
            let path = entry.path();
            if path.is_dir() {
                count_baks(&path)
            } else {
                usize::from(path.to_string_lossy().ends_with(".bak"))
            }
        })
        .sum()
}
