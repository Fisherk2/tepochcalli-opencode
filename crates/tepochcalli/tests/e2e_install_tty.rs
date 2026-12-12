//! S1 — menú y despedida en consola bajo PTY real (`script(1)`): sin pantalla
//! alternativa, con scroll natural y sin tecla de cierre. El PTY lo provee
//! `script(1)` de util-linux — sin dependencias Rust nuevas.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tepochcalli::WizardError;

/// Texto de la cabecera del menú (corrector 2026-12-10: sin envoltura
/// `== Tepochcalli ==`, el menú es una Screen más).
const MENU_MARKER: &str = "· embedder:";
/// Texto del prompt V-05 y del panel de remove y de la despedida V-17.
const CONFIRM_MARKER: &str = "Do you want to ";
/// V-14 (ficheros + hardware) y V-17 (`Exit`/`Go to menu`).
const MODE_MARKER: &str = "How do you want to run the embedder model?";
const SUMMARY_MARKER: &str = "What do you want to do?";
/// F8: sin panel «Remove complete» interno, el cierre visible del
/// subcomando es su línea stdout (después llega V-17).
const COMPLETE_MARKER: &str = "remove: removed .opencode/";
const FAREWELL_MARKER: &str = "Thank you for using Tepochcalli";
/// V-11: caja de texto del id de HuggingFace.
const EMBEDDER_ID_MARKER: &str = "Enter the HuggingFace embedder model ID";

/// Mata primero al wizard (PID anotado por el propio `sh -c`) y después a
/// `script(1)`: un timeout no debe dejar un proceso esperando tecla huérfano.
fn kill_pty_tree(child: &mut Child, pidfile: &Path) {
    if let Ok(pid) = std::fs::read_to_string(pidfile) {
        let _ = Command::new("kill").args(["-9", pid.trim()]).status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Copia byte-a-byte del vault (rutas relativas + contenido) para probar que
/// Esc y el «No» de V-05 no escriben nada.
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
            let kind = entry.file_type().expect("tipo de fichero");
            if kind.is_dir() {
                walk(&entry.path(), &format!("{rel}/"), out);
            } else if kind.is_file() {
                out.push((rel, std::fs::read(entry.path()).expect("leer fichero")));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, "", &mut out);
    out
}

/// Una sesión PTY con marcadores observados mientras el proceso corre: si un
/// marcador o la salida no llegan, se mata al hijo antes de fallar.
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
        // El PID se anota FUERA del vault: el test compara el vault byte-a-byte.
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
                        // Un mismo marcador puede repetirse: «No» vuelve al menú.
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
            other => self.abort(&format!("marcador {index} no apareció ({other:?})")),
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

    /// Espera la salida SIN enviar más teclas; si no llega, mata al hijo.
    fn finish(mut self) -> (Option<i32>, String) {
        let deadline = Instant::now() + Duration::from_secs(12);
        let status = loop {
            match self.child.try_wait().expect("poll script") {
                Some(status) => break status.code(),
                None if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
                None => self.abort("el wizard sigue vivo tras la despedida"),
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
        "sin alternate screen: {output:?}"
    );
    assert!(
        output.contains("What do you want to do?"),
        "el `Select` de dialoguer debe preguntar en consola: {output:?}"
    );
    assert!(
        output.contains("nothing installed yet") && output.contains("Directory ready to install"),
        "las razones de V-05 y el aviso van en texto plano: {output:?}"
    );
    assert!(
        output.contains("Install") && output.contains("Exit"),
        "el menú debe ofrecer Install y Exit: {output:?}"
    );
    assert_eq!(status, Some(0), "elegir Exit debe cerrar limpio");
}

/// RED V-01 (guía visual del dueño): bloque completo y fila inicial marcada
/// ANTES de que el usuario pulse nada. `dialoguer 0.12` impone `>` como
/// prefijo; la limpieza entre pantallas usa `clear` de la misma terminal.
#[test]
fn e2e_install_tty_v01_bloque_comun_y_selector_marcado_sin_tecla() {
    let vault = tempfile::tempdir().expect("vault fixture");
    let mut pty = PtySession::spawn(vault.path(), 100, "", &[MENU_MARKER]);
    pty.wait_marker(0);
    pty.send(b"\x1b"); // Esc: salir sin escribir nada.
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
            "V-01 debe mostrar `{expected}` antes de pulsar tecla:\n{output:?}"
        );
    }
    assert!(
        output.contains("\x1b[H\x1b[2J\x1b[3J"),
        "limpieza de pantalla en TTY: {output:?}"
    );
    assert!(
        !output.contains("\x1b[?1049"),
        "sin alternate-screen: {output:?}"
    );
    assert_eq!(status, Some(0), "Esc sale limpio: {output}");
}

#[test]
fn e2e_install_tty_menu_shows_the_installed_embedder_model_and_device() {
    let vault = tempfile::tempdir().expect("vault fixture");
    let models = vault.path().join(".tepochcalli").join("models");
    std::fs::create_dir_all(&models).expect("fixture models/");
    std::fs::write(models.join("MiniLM@fixture"), "snapshot").expect("entrada del modelo");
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
        "el header del menú PTY debe mostrar el modelo y su device: {output:?}"
    );
    assert_eq!(status, Some(0), "elegir Exit debe cerrar limpio");
}

/// B2 (H11, actualizado V‑18/D‑B): un fallo de `install` bajo TTY NO pinta el
/// resumen de éxito y vuelve al menú principal (guía V‑18); el código del
/// fallo queda pendiente y se entrega al elegir `Exit` en ese menú. Se elige
/// `Install` (primera fila), se acepta V‑05 y, tras el fallo, ↓+Enter elige
/// `Exit`: el proceso debe cerrar con el código de red (20), no con 0.
#[test]
fn e2e_install_tty_un_fallo_vuelve_al_menu_y_exit_entrega_el_codigo() {
    let vault = tempfile::tempdir().expect("vault fixture");
    let port = TcpListener::bind("127.0.0.1:0")
        .expect("bind puerto muerto")
        .local_addr()
        .expect("addr")
        .port();
    // El default ya no descarga el payload: se fuerza un override con URL
    // muerta para que el fallo ocurra en preflight, sin red real.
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
    pty.send(b"\r"); // menú: Install.
    pty.wait_marker(1); // V-14: ficheros + hardware, sin barra.
    pty.send(b"\r"); // CPU en V-14.
    pty.send(b"org/embed\r\r"); // V-11: ID de HF + «Aceptar».
    pty.wait_marker(2); // V-05.
    pty.send(b"\r"); // Sí en V-05: fila 0 marcada desde el primer render.
    pty.wait_marker(3); // Menú otra vez: el fallo no cierra el proceso (V-18/D-B).
    pty.send(b"\x1b[B\r"); // ↓ + Enter: Exit (segunda fila habilitada).
    let start = Instant::now();
    let (status, output) = pty.finish();

    assert_eq!(
        status,
        Some(i32::from(WizardError::NetDownload.exit_code())),
        "Exit entrega el código pendiente del fallo: {output}"
    );
    // Regresión: tras un fallo no hay pantalla de éxito ni selector de salida.
    assert!(
        !output.contains("completed the Install successfully"),
        "el resumen no puede afirmar un éxito tras el fallo: {output}"
    );
    assert!(
        !output.contains("The following files/directories were modified:"),
        "el resumen de V-17 no se pinta cuando la operación falló: {output}"
    );
    eprintln!("T5 B2: volvió al menú y cerró tras {:?}", start.elapsed());
}

/// V-17: con un vault instalado, el cursor inicial ya está sobre `Remove`
/// y el proceso debe terminar sin que nadie responda a la despedida. Después
/// de «Desinstall completo» no se envía ninguna tecla: el timeout de
/// `finish()` es el único guard.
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
    pty.send(b"\r"); // Enter: el cursor inicial ya está sobre Remove (V-03).
    pty.wait_marker(1);
    pty.send(b"\r"); // Sí en V-05: fila 0 marcada desde el primer render.
    pty.wait_marker(2); // Remove completo.
    pty.wait_marker(3); // V-17: selector Salir / Ir al menú.
    pty.send(b"\r"); // Salir; después no se envía ninguna tecla.
    pty.wait_marker(4);
    let start = Instant::now();
    let (status, output) = pty.finish();

    assert!(
        !output.contains("\u{1b}[?1049h"),
        "sin alternate screen: {output:?}"
    );
    assert!(
        output.contains(FAREWELL_MARKER),
        "la despedida debe imprimirse: {output:?}"
    );
    assert!(
        !output.contains("Pulsa cualquier tecla"),
        "V-17 no debe invitar a pulsar tecla: {output:?}"
    );
    assert!(
        output.contains("> Exit") && output.contains("Go to menu"),
        "V-17 ofrece las dos filas del grafo: {output:?}"
    );
    assert_eq!(status, Some(0), "la despedida debe cerrar limpio");
    eprintln!(
        "V-17: terminó tras {:?} sin tecla de cierre",
        start.elapsed()
    );
}

/// RED V-05: Esc en la confirmación sale 41 sin rollback y sin tocar nada
/// (ADR-019 §Enmienda 2026-12-02), aunque el vault ya estuviera instalado.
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
    pty.send(b"\r"); // Enter: cursor inicial sobre Remove (V-03).
    pty.wait_marker(1); // V-05.
    pty.send(b"\x1b"); // Esc: 41 sin rollback.
    let (status, output) = pty.finish();

    assert_eq!(status, Some(41), "Esc en V-05 aborta: {output}");
    assert_eq!(snapshot(vault.path()), before, "sin rollback ni escrituras");
    assert!(!output.contains(COMPLETE_MARKER), "no se despachó remove");
}

/// RED V-01: Esc en el menú debe salir con `MenuAction::Exit`, sin crear ni
/// borrar nada.
#[test]
fn e2e_install_tty_esc_sale_sin_escribir() {
    let vault = tempfile::tempdir().expect("vault fixture");
    std::fs::create_dir_all(vault.path().join("00-resources")).expect("fixture recursos");
    std::fs::write(
        vault.path().join("00-resources/nota.md"),
        "nota del usuario intacta",
    )
    .expect("fixture nota");
    let before = snapshot(vault.path());

    let mut pty = PtySession::spawn(vault.path(), 100, "", &[MENU_MARKER]);
    pty.wait_marker(0);
    pty.send(b"\x1b");
    let (status, output) = pty.finish();

    assert_eq!(status, Some(0), "Esc debe salir limpio: {output:?}");
    assert_eq!(
        snapshot(vault.path()),
        before,
        "Esc no debe escribir en el vault: {output:?}"
    );
    assert!(
        !output.contains(FAREWELL_MARKER),
        "Exit no imprime despedida: {output:?}"
    );

    // La otra tecla de salida heredada (`q`) debe comportarse igual.
    let mut pty = PtySession::spawn(vault.path(), 100, "", &[MENU_MARKER]);
    pty.wait_marker(0);
    pty.send(b"q");
    let (status, output) = pty.finish();
    assert_eq!(status, Some(0), "`q` debe salir limpio: {output:?}");
    assert_eq!(snapshot(vault.path()), before, "`q` no debe escribir");
}

/// RED V-05: «No» debe volver al menú sin despachar `remove` ni tocar el
/// vault; el prompt debe exponer el resumen y el aviso de backup.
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
        "nota del usuario intacta",
    )
    .expect("fixture nota");
    let before = snapshot(vault.path());

    let mut pty = PtySession::spawn(
        vault.path(),
        120,
        "",
        &[MENU_MARKER, CONFIRM_MARKER, MENU_MARKER],
    );
    pty.wait_marker(0); // menú principal
    pty.send(b"\r"); // Enter: cursor inicial sobre Remove (V-03)
    pty.wait_marker(1); // V-05
    pty.send(b"\x1b[B\r"); // ↓ + Enter: fila «No» de V-05.
    pty.wait_marker(2); // vuelve al menú principal
    pty.send(b"\x1b"); // Esc desde el menú
    let (status, output) = pty.finish();

    assert_eq!(status, Some(0), "`No` + Esc debe cerrar limpio: {output:?}");
    assert_eq!(
        snapshot(vault.path()),
        before,
        "«No» no debe escribir ni borrar nada: {output:?}"
    );
    assert!(
        output.contains("Do you want to uninstall Tepochcalli?"),
        "el prompt nombra la acción: {output:?}"
    );
    assert!(
        output.contains("⚠️ Back up your vault in case of file corruption"),
        "el aviso de backup debe ser visible: {output:?}"
    );
    assert!(
        output.contains("> Yes") && output.contains("No"),
        "V-05 debe mostrar las filas Si/No marcadas, sin `[Y/n]`: {output:?}"
    );
    assert!(!output.contains("[Y/n]"), "sin confirm oculto: {output:?}");
    assert!(
        output.matches("\x1b[H\x1b[2J\x1b[3J").count() >= 2,
        "cada transición V-* limpia la pantalla: {output:?}"
    );
    assert!(
        output.matches(MENU_MARKER).count() >= 2,
        "«No» debe volver al menú principal: {output:?}"
    );
    assert!(
        !output.contains(COMPLETE_MARKER),
        "«No» no debe despachar `remove`: {output:?}"
    );
}

/// Esc en la caja de texto de V-11 vuelve al menú principal (sin escribir ni
/// descargar nada); desde el menú, Esc cierra con 0.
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
    pty.wait_marker(0); // menú principal
    pty.send(b"\r"); // Install
    pty.wait_marker(1); // V-14
    pty.send(b"\r"); // CPU
    pty.wait_marker(2); // V-11 input
    pty.send(b"\x1b"); // Esc: volver al menú, sin probe ni escrituras
    pty.wait_marker(3); // menú principal otra vez
    pty.send(b"\x1b"); // Exit
    let (status, output) = pty.finish();

    assert_eq!(
        status,
        Some(0),
        "Esc vuelve y luego sale limpio: {output:?}"
    );
    assert_eq!(snapshot(vault.path()), before, "sin escrituras: {output:?}");
    assert!(
        output.matches(MENU_MARKER).count() >= 2,
        "V-11 Esc debe volver al menú: {output:?}"
    );
}

/// Ctrl+C en la caja de texto de V-11 mantiene la cancelación global (41),
/// sin crear ni borrar nada.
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

    assert_eq!(status, Some(41), "Ctrl+C cancela con 41: {output:?}");
    assert_eq!(snapshot(vault.path()), before, "sin escrituras: {output:?}");
}
