//! S1 — console menu and farewell under a real PTY (`script(1)`): no alternate
//! screen, with natural scroll and no closing key. The PTY is provided by
//! util-linux `script(1)` — no new Rust dependencies.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tepochcalli::WizardError;

/// Menu header text (correction 2026-12-10: without the
/// `== Tepochcalli ==` wrapper, the menu is one more Screen).
const MENU_MARKER: &str = "· embedder:";
/// V-05 prompt text and the remove panel and the V-17 farewell.
const CONFIRM_MARKER: &str = "Do you want to ";
/// V-14 (files + hardware) and V-17 (`Exit`/`Go to menu`).
const MODE_MARKER: &str = "How do you want to run the embedder model?";
const SUMMARY_MARKER: &str = "What do you want to do?";
/// F8: with no internal "Remove complete" panel, the visible closing of the
/// subcommand is its stdout line (V-17 comes after).
const COMPLETE_MARKER: &str = "remove: removed .opencode/";
const FAREWELL_MARKER: &str = "Thank you for using Tepochcalli";
/// V-11: HuggingFace id text box.
const EMBEDDER_ID_MARKER: &str = "Enter the HuggingFace embedder model ID";

/// Kills the wizard first (PID noted by `sh -c` itself) and then
/// `script(1)`: a timeout must not leave a key-waiting process orphaned.
fn kill_pty_tree(child: &mut Child, pidfile: &Path) {
    if let Ok(pid) = std::fs::read_to_string(pidfile) {
        let _ = Command::new("kill").args(["-9", pid.trim()]).status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Byte-by-byte copy of the vault (relative paths + content) to prove that
/// Esc and the "No" of V-05 write nothing.
fn snapshot(root: &Path) -> Vec<(String, Vec<u8>)> {
    fn walk(dir: &Path, prefix: &str, out: &mut Vec<(String, Vec<u8>)>) {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .expect("leer directorio")
            .filter_map(Result::ok)
            .collect();
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for entry in entries {
            let name = entry.file_name().to_string_lossy().into_owned();
            let rel = format!("{prefix}{name}");
            let kind = entry.file_type().expect("file type");
            if kind.is_dir() {
                walk(&entry.path(), &format!("{rel}/"), out);
            } else if kind.is_file() {
                out.push((rel, std::fs::read(entry.path()).expect("read file")));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, "", &mut out);
    out
}

/// A PTY session with markers observed while the process runs: if a
/// marker or the output does not arrive, the child is killed before failing.
struct PtySession {
    child: Child,
    pidfile: PathBuf,
    stdin: ChildStdin,
    markers: Receiver<usize>,
    reader: Option<JoinHandle<Vec<u8>>>,
}

impl PtySession {
    fn spawn(vault: &Path, cols: u16, extra: &str, wanted: &'static [&'static str]) -> Self {
        let setup = format!(
            "stty rows 24 cols {cols}; echo $$ > \"$T5_PID\"; \
             exec \"$T5_BIN\" --vault \"$T5_VAULT\"{extra}"
        );
        // The PID is noted OUTSIDE the vault: the test compares the vault byte-by-byte.
        let name = vault
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let pidfile = vault.with_file_name(format!("{name}.wizard.pid"));
        let mut child = Command::new("script")
            .args(["-qec", &setup, "/dev/null"])
            .env("T5_BIN", env!("CARGO_BIN_EXE_tepochcalli"))
            .env("T5_VAULT", vault)
            .env("T5_PID", &pidfile)
            .env("NO_PROXY", "*")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn script(1) PTY");
        let mut stdout = child.stdout.take().expect("stdout pipe");
        let stdin = child.stdin.take().expect("stdin pipe");
        let (tx, rx) = mpsc::channel();
        let reader = std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let mut buf = [0u8; 4096];
            let mut seen = 0;
            let mut searched = 0;
            loop {
                match stdout.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        bytes.extend_from_slice(&buf[..n]);
                        // The same marker may repeat: "No" returns to the menu.
                        while seen < wanted.len() {
                            let tail = String::from_utf8_lossy(&bytes[searched..]);
                            let Some(pos) = tail.find(wanted[seen]) else {
                                break;
                            };
                            searched += pos + wanted[seen].len();
                            let _ = tx.send(seen);
                            seen += 1;
                        }
                    }
                }
            }
            bytes
        });
        Self {
            child,
            pidfile,
            stdin,
            markers: rx,
            reader: Some(reader),
        }
    }

    fn wait_marker(&mut self, index: usize) {
        match self.markers.recv_timeout(Duration::from_secs(15)) {
            Ok(got) if got == index => {}
            other => self.abort(&format!("marker {index} did not appear ({other:?})")),
        }
    }

    fn send(&mut self, keys: &[u8]) {
        let _ = self.stdin.write_all(keys);
        let _ = self.stdin.flush();
    }

    fn abort(&mut self, why: &str) -> ! {
        kill_pty_tree(&mut self.child, &self.pidfile);
        let bytes = self
            .reader
            .take()
            .expect("reader thread")
            .join()
            .expect("join");
        panic!("{why}; salida: {}", String::from_utf8_lossy(&bytes))
    }

    /// Waits for the output WITHOUT sending more keys; if it does not arrive, kills the child.
    fn finish(mut self) -> (Option<i32>, String) {
        let deadline = Instant::now() + Duration::from_secs(12);
        let status = loop {
            match self.child.try_wait().expect("poll script") {
                Some(status) => break status.code(),
                None if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
                None => self.abort("the wizard is still alive after the farewell"),
            }
        };
        let bytes = self
            .reader
            .take()
            .expect("reader thread")
            .join()
            .expect("join");
        (status, String::from_utf8_lossy(&bytes).into_owned())
    }
}

#[test]
fn e2e_install_tty_menu_consola_muestra_filas_y_razones_y_navega_con_flecha() {
    let vault = tempfile::tempdir().expect("vault fixture");
    let mut pty = PtySession::spawn(vault.path(), 80, "", &[MENU_MARKER]);
    pty.wait_marker(0);
    pty.send(b"\x1b[B\r"); // ↓ + Enter: segunda fila ofrecida (`Exit`).
    let (status, output) = pty.finish();

    assert!(
        !output.contains("\u{1b}[?1049h"),
        "no alternate screen: {output:?}"
    );
    assert!(
        output.contains("What do you want to do?"),
        "dialoguer's `Select` must ask on the console: {output:?}"
    );
    assert!(
        output.contains("nothing installed yet") && output.contains("Directory ready to install"),
        "the V-05 reasons and the notice go in plain text: {output:?}"
    );
    assert!(
        output.contains("Install") && output.contains("Exit"),
        "the menu must offer Install and Exit: {output:?}"
    );
    assert_eq!(status, Some(0), "choosing Exit must close cleanly");
}

/// RED V-01 (owner's visual guide): full block and initial row marked
/// BEFORE the user presses anything. `dialoguer 0.12` imposes `>` as
/// prefix; the cleanup between screens uses the same terminal's `clear`.
#[test]
fn e2e_install_tty_v01_bloque_comun_y_selector_marcado_sin_tecla() {
    let vault = tempfile::tempdir().expect("vault fixture");
    let mut pty = PtySession::spawn(vault.path(), 100, "", &[MENU_MARKER]);
    pty.wait_marker(0);
    pty.send(b"\x1b"); // Esc: exit without writing anything.
    let (status, output) = pty.finish();

    for expected in [
        "────────────────────────────────────",
        "↑/↓/Tab = move · Enter = select · Esc = exit",
        "📂 ",
        "✅ Directory ready to install",
        "⭐ https://github.com/Fisherk2/tepochcalli-opencode",
        "✉️ dev@fisherk2.com",
        "> 🔵 Install",
    ] {
        assert!(
            output.contains(expected),
            "V-01 must show `{expected}` before any key press:\n{output:?}"
        );
    }
    assert!(
        output.contains("\x1b[H\x1b[2J\x1b[3J"),
        "screen cleanup on TTY: {output:?}"
    );
    assert!(
        !output.contains("\x1b[?1049"),
        "no alternate-screen: {output:?}"
    );
    assert_eq!(status, Some(0), "Esc exits cleanly: {output}");
}

#[test]
fn e2e_install_tty_menu_shows_the_installed_embedder_model_and_device() {
    let vault = tempfile::tempdir().expect("vault fixture");
    let models = vault.path().join(".tepochcalli").join("models");
    std::fs::create_dir_all(&models).expect("fixture models/");
    std::fs::write(models.join("MiniLM@fixture"), "snapshot").expect("model entry");
    std::fs::write(
        vault.path().join(".tepochcalli/tepochcalli.toml"),
        "[embedding]\nprovider = \"local\"\nmodel = \"BAAI/bge-m3\"\ndevice = \"cpu\"\n",
    )
    .expect("config fixture");

    let mut pty = PtySession::spawn(vault.path(), 120, "", &[MENU_MARKER]);
    pty.wait_marker(0);
    pty.send(b"\x1b[B\r");
    let (status, output) = pty.finish();

    assert!(
        output.contains("embedder: BAAI/bge-m3 (cpu)"),
        "the PTY menu header must show the model and its device: {output:?}"
    );
    assert_eq!(status, Some(0), "choosing Exit must close cleanly");
}

/// B2 (H11, updated V‑18/D‑B): an `install` failure under TTY does NOT paint the
/// success summary and returns to the main menu (V‑18 guide); the failure
/// code stays pending and is delivered upon choosing `Exit` in that menu. `Install`
/// is chosen (first row), V‑05 is accepted and, after the failure, ↓+Enter chooses
/// `Exit`: the process must close with the network code (20), not 0.
#[test]
fn e2e_install_tty_un_fallo_vuelve_al_menu_y_exit_entrega_el_codigo() {
    let vault = tempfile::tempdir().expect("vault fixture");
    let port = TcpListener::bind("127.0.0.1:0")
        .expect("bind puerto muerto")
        .local_addr()
        .expect("addr")
        .port();
    // The default no longer downloads the payload: an override with a dead URL
    // is forced so the failure happens in preflight, with no real network.
    let extra = format!(
        " --payload-url http://127.0.0.1:{port}/p.tar.gz --payload-sha256 {}",
        "0".repeat(64)
    );
    let mut pty = PtySession::spawn(
        vault.path(),
        80,
        &extra,
        &[MENU_MARKER, MODE_MARKER, CONFIRM_MARKER, MENU_MARKER],
    );
    pty.wait_marker(0);
    pty.send(b"\r"); // menu: Install.
    pty.wait_marker(1); // V-14: files + hardware, no bar.
    pty.send(b"\r"); // CPU in V-14.
    pty.send(b"org/embed\r\r"); // V-11: HF ID + "Accept".
    pty.wait_marker(2); // V-05.
    pty.send(b"\r"); // Yes in V-05: row 0 marked from the first render.
    pty.wait_marker(3); // Menu again: the failure does not close the process (V-18/D-B).
    pty.send(b"\x1b[B\r"); // ↓ + Enter: Exit (segunda fila habilitada).
    let start = Instant::now();
    let (status, output) = pty.finish();

    assert_eq!(
        status,
        Some(i32::from(WizardError::NetDownload.exit_code())),
        "Exit delivers the pending failure code: {output}"
    );
    // Regression: after a failure there is no success screen nor exit selector.
    assert!(
        !output.contains("completed the Install successfully"),
        "the summary must not claim success after the failure: {output}"
    );
    assert!(
        !output.contains("The following files/directories were modified:"),
        "the V-17 summary is not painted when the operation failed: {output}"
    );
    eprintln!(
        "T5 B2: returned to the menu and closed after {:?}",
        start.elapsed()
    );
}

/// V-17: with an installed vault, the initial cursor is already on `Remove`
/// and the process must finish without anyone answering the farewell. After
/// "Desinstall complete" no key is sent: the `finish()` timeout is
/// the only guard.
#[test]
fn e2e_install_tty_la_despedida_cierra_sin_esperar_una_tecla() {
    let vault = tempfile::tempdir().expect("vault fixture");
    let runtime = vault.path().join(".tepochcalli");
    std::fs::create_dir_all(&runtime).expect("runtime fixture");
    std::fs::write(
        runtime.join("pyproject.toml"),
        format!(
            "[project]\nname = \"tepochcalli-flow\"\nversion = \"{}\"\n",
            env!("CARGO_PKG_VERSION")
        ),
    )
    .expect("fixture pyproject");

    let mut pty = PtySession::spawn(
        vault.path(),
        120,
        "",
        &[
            MENU_MARKER,
            CONFIRM_MARKER,
            COMPLETE_MARKER,
            SUMMARY_MARKER,
            FAREWELL_MARKER,
        ],
    );
    pty.wait_marker(0);
    pty.send(b"\r"); // Enter: the initial cursor is already on Remove (V-03).
    pty.wait_marker(1);
    pty.send(b"\r"); // Yes in V-05: row 0 marked from the first render.
    pty.wait_marker(2); // Remove completo.
    pty.wait_marker(3); // V-17: Exit / Go to menu selector.
    pty.send(b"\r"); // Exit; afterwards no key is sent.
    pty.wait_marker(4);
    let start = Instant::now();
    let (status, output) = pty.finish();

    assert!(
        !output.contains("\u{1b}[?1049h"),
        "no alternate screen: {output:?}"
    );
    assert!(
        output.contains(FAREWELL_MARKER),
        "the farewell must be printed: {output:?}"
    );
    assert!(
        !output.contains("Pulsa cualquier tecla"),
        "V-17 must not invite pressing a key: {output:?}"
    );
    assert!(
        output.contains("> Exit") && output.contains("Go to menu"),
        "V-17 offers the two rows of the graph: {output:?}"
    );
    assert_eq!(status, Some(0), "the farewell must close cleanly");
    eprintln!(
        "V-17: finished after {:?} with no closing key",
        start.elapsed()
    );
}

/// RED V-05: Esc in the confirmation exits 41 with no rollback and no changes
/// (ADR-019 §Amendment 2026-12-02), even if the vault was already installed.
#[test]
fn e2e_install_tty_esc_en_v05_sale_41_sin_tocar_el_vault() {
    let vault = tempfile::tempdir().expect("vault fixture");
    let runtime = vault.path().join(".tepochcalli");
    std::fs::create_dir_all(&runtime).expect("runtime fixture");
    std::fs::write(
        runtime.join("pyproject.toml"),
        format!(
            "[project]\nname = \"tepochcalli-flow\"\nversion = \"{}\"\n",
            env!("CARGO_PKG_VERSION")
        ),
    )
    .expect("fixture pyproject");
    let before = snapshot(vault.path());

    let mut pty = PtySession::spawn(vault.path(), 120, "", &[MENU_MARKER, CONFIRM_MARKER]);
    pty.wait_marker(0);
    pty.send(b"\r"); // Enter: initial cursor on Remove (V-03).
    pty.wait_marker(1); // V-05.
    pty.send(b"\x1b"); // Esc: 41 with no rollback.
    let (status, output) = pty.finish();

    assert_eq!(status, Some(41), "Esc in V-05 aborts: {output}");
    assert_eq!(snapshot(vault.path()), before, "no rollback nor writes");
    assert!(
        !output.contains(COMPLETE_MARKER),
        "remove was not dispatched"
    );
}

/// RED V-01: Esc in the menu must exit with `MenuAction::Exit`, without creating nor
/// borrar nada.
#[test]
fn e2e_install_tty_esc_sale_sin_escribir() {
    let vault = tempfile::tempdir().expect("vault fixture");
    std::fs::create_dir_all(vault.path().join("00-resources")).expect("fixture recursos");
    std::fs::write(
        vault.path().join("00-resources/nota.md"),
        "user note intact",
    )
    .expect("note fixture");
    let before = snapshot(vault.path());

    let mut pty = PtySession::spawn(vault.path(), 100, "", &[MENU_MARKER]);
    pty.wait_marker(0);
    pty.send(b"\x1b");
    let (status, output) = pty.finish();

    assert_eq!(status, Some(0), "Esc must exit cleanly: {output:?}");
    assert_eq!(
        snapshot(vault.path()),
        before,
        "Esc must not write to the vault: {output:?}"
    );
    assert!(
        !output.contains(FAREWELL_MARKER),
        "Exit prints no farewell: {output:?}"
    );

    // The other legacy exit key (`q`) must behave the same.
    let mut pty = PtySession::spawn(vault.path(), 100, "", &[MENU_MARKER]);
    pty.wait_marker(0);
    pty.send(b"q");
    let (status, output) = pty.finish();
    assert_eq!(status, Some(0), "`q` must exit cleanly: {output:?}");
    assert_eq!(snapshot(vault.path()), before, "`q` must not write");
}

/// RED V-05: "No" must return to the menu without dispatching `remove` nor touching the
/// vault; the prompt must expose the summary and the backup notice.
#[test]
fn e2e_install_tty_no_de_v05_no_toca_el_vault() {
    let vault = tempfile::tempdir().expect("vault fixture");
    let runtime = vault.path().join(".tepochcalli");
    std::fs::create_dir_all(&runtime).expect("runtime fixture");
    std::fs::write(
        runtime.join("pyproject.toml"),
        format!(
            "[project]\nname = \"tepochcalli-flow\"\nversion = \"{}\"\n",
            env!("CARGO_PKG_VERSION")
        ),
    )
    .expect("fixture pyproject");
    std::fs::create_dir_all(vault.path().join("00-resources")).expect("fixture recursos");
    std::fs::write(
        vault.path().join("00-resources/nota.md"),
        "user note intact",
    )
    .expect("note fixture");
    let before = snapshot(vault.path());

    let mut pty = PtySession::spawn(
        vault.path(),
        120,
        "",
        &[MENU_MARKER, CONFIRM_MARKER, MENU_MARKER],
    );
    pty.wait_marker(0); // main menu
    pty.send(b"\r"); // Enter: initial cursor on Remove (V-03)
    pty.wait_marker(1); // V-05
    pty.send(b"\x1b[B\r"); // ↓ + Enter: "No" row of V-05.
    pty.wait_marker(2); // returns to the main menu
    pty.send(b"\x1b"); // Esc from the menu
    let (status, output) = pty.finish();

    assert_eq!(status, Some(0), "`No` + Esc must close cleanly: {output:?}");
    assert_eq!(
        snapshot(vault.path()),
        before,
        "'No' must not write nor delete anything: {output:?}"
    );
    assert!(
        output.contains("Do you want to uninstall Tepochcalli?"),
        "the prompt names the action: {output:?}"
    );
    assert!(
        output.contains("⚠️ Back up your vault in case of file corruption"),
        "the backup notice must be visible: {output:?}"
    );
    assert!(
        output.contains("> Yes") && output.contains("No"),
        "V-05 must show the marked Yes/No rows, with no `[Y/n]`: {output:?}"
    );
    assert!(!output.contains("[Y/n]"), "no hidden confirm: {output:?}");
    assert!(
        output.matches("\x1b[H\x1b[2J\x1b[3J").count() >= 2,
        "each V-* transition clears the screen: {output:?}"
    );
    assert!(
        output.matches(MENU_MARKER).count() >= 2,
        "'No' must return to the main menu: {output:?}"
    );
    assert!(
        !output.contains(COMPLETE_MARKER),
        "'No' must not dispatch `remove`: {output:?}"
    );
}

/// Esc in the V-11 text box returns to the main menu (writing nor
/// downloading nothing); from the menu, Esc closes with 0.
#[test]
fn e2e_install_tty_esc_en_v11_vuelve_al_menu() {
    let vault = tempfile::tempdir().expect("vault fixture");
    let before = snapshot(vault.path());

    let mut pty = PtySession::spawn(
        vault.path(),
        120,
        "",
        &[MENU_MARKER, MODE_MARKER, EMBEDDER_ID_MARKER, MENU_MARKER],
    );
    pty.wait_marker(0); // main menu
    pty.send(b"\r"); // Install
    pty.wait_marker(1); // V-14
    pty.send(b"\r"); // CPU
    pty.wait_marker(2); // V-11 input
    pty.send(b"\x1b"); // Esc: back to the menu, no probe nor writes
    pty.wait_marker(3); // main menu again
    pty.send(b"\x1b"); // Exit
    let (status, output) = pty.finish();

    assert_eq!(
        status,
        Some(0),
        "Esc returns and then exits cleanly: {output:?}"
    );
    assert_eq!(snapshot(vault.path()), before, "no writes: {output:?}");
    assert!(
        output.matches(MENU_MARKER).count() >= 2,
        "V-11 Esc must return to the menu: {output:?}"
    );
}

/// Ctrl+C in the V-11 text box keeps the global cancellation (41),
/// without creating nor deleting anything.
#[test]
fn e2e_install_tty_ctrl_c_en_v11_sale_41() {
    let vault = tempfile::tempdir().expect("vault fixture");
    let before = snapshot(vault.path());

    let mut pty = PtySession::spawn(
        vault.path(),
        120,
        "",
        &[MENU_MARKER, MODE_MARKER, EMBEDDER_ID_MARKER],
    );
    pty.wait_marker(0);
    pty.send(b"\r");
    pty.wait_marker(1);
    pty.send(b"\r");
    pty.wait_marker(2);
    pty.send(b"\x03"); // Ctrl+C
    let (status, output) = pty.finish();

    assert_eq!(status, Some(41), "Ctrl+C cancels with 41: {output:?}");
    assert_eq!(snapshot(vault.path()), before, "no writes: {output:?}");
}
