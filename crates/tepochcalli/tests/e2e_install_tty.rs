//! T5 — evidencia de la ruta TTY: con un PTY real el menú entra en full-screen
//! (`ratatui::try_init`); con pipes el binario aborta tipado y nunca dibuja.
//! El PTY lo provee `script(1)` de util-linux — sin dependencias Rust nuevas.

mod common;

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use tepochcalli::WizardError;

/// Texto de la franja inferior que el frame full-screen dibuja: la ruta resuelta.
const SCREEN_MARKER: &str = "📂";

/// Corre el menú bajo `script(1)`: la tecla de salida se envía cuando el frame
/// aparece, no tras un sleep. Sin frame, se mata el hijo y falla — nunca queda
/// un proceso huérfano esperando una tecla.
fn run_menu_in_pty(vault: &Path) -> (Option<i32>, String) {
    run_menu_in_pty_with_cols(vault, 80)
}

/// Igual que `run_menu_in_pty`, con ancho configurable: el header con
/// `embedder: local (.tepochcalli/models/)` no cabe en 80 columnas.
fn run_menu_in_pty_with_cols(vault: &Path, cols: u16) -> (Option<i32>, String) {
    let setup = format!("stty rows 24 cols {cols}; exec \"$T5_BIN\" --vault \"$T5_VAULT\"");
    let mut child = Command::new("script")
        .args(["-qec", &setup, "/dev/null"])
        .env("T5_BIN", env!("CARGO_BIN_EXE_tepochcalli"))
        .env("T5_VAULT", vault)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn script(1) PTY");

    let mut stdout = child.stdout.take().expect("stdout pipe");
    let (tx, rx) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let mut buf = [0u8; 4096];
        let mut announced = false;
        loop {
            match stdout.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    bytes.extend_from_slice(&buf[..n]);
                    if !announced && String::from_utf8_lossy(&bytes).contains(SCREEN_MARKER) {
                        announced = true;
                        let _ = tx.send(bytes.clone());
                    }
                }
            }
        }
        bytes
    });

    let mut stdin = child.stdin.take().expect("stdin pipe");
    let rendered = rx.recv_timeout(Duration::from_secs(15)).is_ok();
    if rendered {
        let _ = stdin.write_all(b"q");
    }
    drop(stdin);

    let deadline = Instant::now() + Duration::from_secs(10);
    let status = loop {
        match child.try_wait().expect("poll script") {
            Some(status) => break status.code(),
            None if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            None => {
                let _ = child.kill();
                let _ = child.wait();
                panic!("script(1) no terminó tras la tecla de salida");
            }
        }
    };
    let bytes = reader.join().expect("reader thread");
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

#[test]
fn tty_menu_renders_full_screen_under_a_real_pty() {
    let vault = tempfile::tempdir().expect("vault fixture");
    let (status, output) = run_menu_in_pty(vault.path());

    assert!(
        output.contains(SCREEN_MARKER)
            && output.contains(vault.path().to_str().expect("utf8 vault")),
        "el frame full-screen debe dibujar la ruta resuelta con 📂; salida: {output:?}"
    );
    assert!(
        output.contains("\u{1b}[?1049h"),
        "ratatui debe entrar en alternate screen (try_init); salida: {output:?}"
    );
    assert!(
        output.contains("Install") && output.contains("Exit"),
        "el menú H5 debe ofrecer Install y Exit; salida: {output:?}"
    );
    assert!(
        !output.contains("no TTY detected"),
        "la ruta PTY no debe caer en el fallback; salida: {output:?}"
    );
    assert_eq!(status, Some(0), "salir con `q` debe cerrar limpio");
}

#[test]
fn tty_menu_muestra_la_ruta_models_del_embedder_local() {
    let vault = tempfile::tempdir().expect("vault fixture");
    let models = vault.path().join(".tepochcalli").join("models");
    std::fs::create_dir_all(&models).expect("fixture models/");
    std::fs::write(models.join("MiniLM@fixture"), "snapshot").expect("entrada del modelo");

    let (status, output) = run_menu_in_pty_with_cols(vault.path(), 120);
    assert!(
        output.contains("models/"),
        "el header del menú PTY debe mostrar la ruta del modelo: {output:?}"
    );
    assert_eq!(status, Some(0), "salir con `q` debe cerrar limpio");
}

/// B2 (H11): un fallo de `install` bajo TTY debe cerrar sin esperar una tecla.
/// Se elige `Install` (primer botón habilitado) con Enter y NO se envía más
/// entrada: antes del fix el `wait_key()` de H11 colgaba tras el panel.
#[test]
fn tty_un_fallo_cierra_sin_esperar_una_tecla() {
    let vault = tempfile::tempdir().expect("vault fixture");
    let port = TcpListener::bind("127.0.0.1:0")
        .expect("bind puerto muerto")
        .local_addr()
        .expect("addr")
        .port();
    // El default ya no descarga el payload: se fuerza un override con URL
    // muerta para que el fallo siga siendo determinista y ocurra en preflight.
    let setup = "stty rows 24 cols 80; exec \"$T5_BIN\" --vault \"$T5_VAULT\" \
                 --payload-url \"$T5_URL\" --payload-sha256 \"$T5_SHA\"";
    let mut child = Command::new("script")
        .args(["-qec", setup, "/dev/null"])
        .env("T5_BIN", env!("CARGO_BIN_EXE_tepochcalli"))
        .env("T5_VAULT", vault.path())
        .env("T5_URL", format!("http://127.0.0.1:{port}/p.tar.gz"))
        .env("T5_SHA", "0".repeat(64))
        .env("NO_PROXY", "*")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn script(1) PTY");

    let mut stdout = child.stdout.take().expect("stdout pipe");
    let (tx, rx) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let mut buf = [0u8; 4096];
        let mut announced = false;
        loop {
            match stdout.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    bytes.extend_from_slice(&buf[..n]);
                    if !announced && String::from_utf8_lossy(&bytes).contains(SCREEN_MARKER) {
                        announced = true;
                        let _ = tx.send(());
                    }
                }
            }
        }
        bytes
    });

    assert!(
        rx.recv_timeout(Duration::from_secs(15)).is_ok(),
        "sin frame no se podría probar el cierre"
    );
    let mut stdin = child.stdin.take().expect("stdin pipe");
    let _ = stdin.write_all(b"\r");
    let start = Instant::now();
    let deadline = start + Duration::from_secs(20);
    let status = loop {
        match child.try_wait().expect("poll script") {
            Some(status) => break status.code(),
            None if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            None => {
                let _ = child.kill();
                let _ = child.wait();
                panic!("H11 sigue esperando una tecla tras el fallo");
            }
        }
    };
    let elapsed = start.elapsed();
    drop(stdin);
    let bytes = reader.join().expect("reader thread");
    let output = String::from_utf8_lossy(&bytes);
    assert_eq!(
        status,
        Some(i32::from(WizardError::NetDownload.exit_code())),
        "salida: {output}"
    );
    assert!(
        output.contains("Gracias por usar Tepochcalli"),
        "el resumen debe quedar en scrollback: {output}"
    );
    eprintln!("T5 B2: proceso cerrado tras {elapsed:?} sin otra tecla");
}
