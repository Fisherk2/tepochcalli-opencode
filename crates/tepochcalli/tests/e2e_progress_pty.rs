#![cfg(target_os = "linux")]
//! Evidencia en PTY real (`script(1)` de util-linux): la barra redibuja con
//! ANSI, los hitos crecen sin porcentaje y un `dialoguer::Select` sigue siendo
//! legible mientras la barra está activa (patrón de `cli/install_phases.rs`).

use std::io::{Read, Write};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const CHILD: &str = "TEPOCHCALLI_PROGRESS_PTY_CHILD";
const FILTER: &str = "progress_pty_la_barra_redibuja_y_deja_prompt_legible";
const PROMPT: &str = "PROMPT_DURING_PROGRESS";

/// Mata el grupo completo: `process_group(0)` lo crea para `script` y su hijo.
fn kill_pty_tree(child: &mut Child) {
    let pid = i32::try_from(child.id()).unwrap_or(i32::MAX);
    // SAFETY: `pid` viene del `Child` vivo y el grupo se creó con
    // `process_group(0)`; `-pid` señala ese grupo, nunca el del test.
    unsafe {
        libc::kill(-pid, libc::SIGKILL);
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn progress_pty_la_barra_redibuja_y_deja_prompt_legible() {
    if std::env::var_os(CHILD).is_some() {
        use tepochcalli::ports::Ui;

        let spec = tepochcalli::ports::ProgressSpec {
            title: "Barra PTY".to_string(),
            steps: 3,
            eta: None,
            stage: None,
            header: Some(
                tepochcalli::ports::operation_screen(
                    env!("CARGO_PKG_VERSION"),
                    None,
                    "not configured",
                    "/vault-pty-xyz",
                    "🔵 Install 🔵",
                    "The following files/directories will be installed in your vault:",
                    &[".tepochcalli/"],
                    &tepochcalli::ports::esc_rollback_warning(env!("CARGO_PKG_VERSION")),
                )
                .render(),
            ),
            banner: "Installing",
        };
        let cancel = tepochcalli::domain::CancelToken::new();
        tepochcalli::adapters::TtyUi.run_stages(&spec, &cancel, &mut |progress| {
            progress.advance();
            progress.set_stage(Some("I2 Downloading embedding model…"));
            // Misma costura que la selección del embedder dentro de `run_stages`: el prompt convive
            // con la barra en lugar de esperar a que termine.
            let answer = tepochcalli::adapters::TtyUi
                .select(PROMPT, &["alpha", "beta"], 0)
                .expect("prompt bajo la barra");
            println!("PROMPT_ANSWER={answer}");
            thread::sleep(Duration::from_millis(350));
            progress.advance();
            thread::sleep(Duration::from_millis(350));
            progress.advance();
        });
        println!("FINAL=3/3");
        return;
    }

    // 700 ms de espera tras ver el prompt: ventana para que un watcher
    // sin pausa (F3) redibujara la barra antes de responder.
    let (success, out) = run_pty(FILTER, PROMPT, b"\r", Duration::from_millis(700));
    assert!(success, "el hijo debe cerrar limpio: {out}");

    assert!(out.contains("\u{1b}["), "sin redibujo ANSI en PTY: {out:?}");

    let first = out.find("1/3");
    let second = out.find("2/3");
    let last = out.find("3/3");
    assert!(
        first.is_some() && second.is_some() && last.is_some() && first < second && second < last,
        "los hitos deben crecer: {first:?} {second:?} {last:?}\n{out:?}"
    );
    assert!(
        out.find("/vault-pty-xyz")
            .is_some_and(|at| first.is_some_and(|f| at < f)),
        "la cabecera (vault) precede a la barra: {out:?}"
    );
    assert!(
        out.contains("I2 Downloading embedding model…"),
        "la nomenclatura de la etapa se lee en la barra: {out:?}"
    );
    assert!(!out.contains('%'), "sin porcentaje inventado: {out:?}");
    assert!(!out.contains("100%"), "sin 100 % falso: {out:?}");
    assert!(
        out.contains("FINAL=3/3"),
        "falta el estado final real: {out:?}"
    );
    // Corrector 2026-12-10: Screen de operación con marco y banner de
    // verbo, sin la envoltura `== … ==` de los paneles antiguos.
    assert!(
        out.contains("⎡ 🔵 Install 🔵 ⎦"),
        "marco de operación presente: {out:?}"
    );
    assert!(
        out.contains("▏▎▍▌▋▊▉▉▉▉▉▉▉▉ Installing ▉"),
        "banner de verbo presente: {out:?}"
    );
    assert!(
        !out.contains("== Barra PTY ==") && !out.contains("== 🔵 Install 🔵 =="),
        "sin envoltura == de panel: {out:?}"
    );

    assert!(
        out.contains(PROMPT),
        "el Select debe quedar en scrollback: {out:?}"
    );
    assert!(
        out.contains("PROMPT_ANSWER=0"),
        "el prompt debe responderse bajo la barra: {out:?}"
    );
    assert!(
        out.rfind("3/3 ·")
            .is_some_and(|redraw| redraw > out.find(PROMPT).unwrap_or(usize::MAX)),
        "el prompt debe seguir legible tras el último redibujo: {out:?}"
    );
    // F3: durante los 700 ms de espera con el prompt abierto, el watcher
    // está en pausa: entre el prompt y la respuesta impresa solo cabe el
    // único tick de reanudación al salir del select (sin pausa, el
    // steady-tick de 100 ms dibujaría ~7 veces en esa ventana).
    let prompt_at = out.find(PROMPT).expect("prompt");
    let answer_at = out.find("PROMPT_ANSWER=0").expect("respuesta");
    let until_next = &out[prompt_at..answer_at];
    let redraws = until_next.matches("1/3").count();
    assert!(
        redraws <= 1,
        "barra pausada durante el prompt: {redraws} redibujos 1/3 antes de responder\n{out:?}"
    );
}

/// Arnés PTY compartido: spawnea el hijo `filter` bajo `script(1)`, espera
/// a ver `marker`, aguarda `delay`, envía `answer` y devuelve
/// `(éxito, salida completa)`.
fn run_pty(filter: &str, marker: &str, answer: &[u8], delay: Duration) -> (bool, String) {
    let setup = format!("stty rows 24 cols 100; exec \"$T6_BIN\" {filter} --exact --nocapture");
    let mut child = Command::new("script")
        .args(["-qec", &setup, "/dev/null"])
        .env("T6_BIN", std::env::current_exe().expect("binario de tests"))
        .env(CHILD, "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .expect("spawn script(1) PTY");

    let mut stdout = child.stdout.take().expect("stdout pipe");
    let mut stdin = child.stdin.take().expect("stdin pipe");
    let (tx, rx) = mpsc::channel::<()>();
    let marker = marker.to_string();
    let reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        let mut buf = [0u8; 4096];
        let mut notified = false;
        loop {
            match stdout.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    bytes.extend_from_slice(&buf[..n]);
                    if !notified && bytes.windows(marker.len()).any(|w| w == marker.as_bytes()) {
                        notified = true;
                        let _ = tx.send(());
                    }
                }
            }
        }
        bytes
    });

    if rx.recv_timeout(Duration::from_secs(10)).is_err() {
        kill_pty_tree(&mut child);
        let bytes = reader.join().expect("join reader");
        panic!(
            "el prompt no apareció:\n{}",
            String::from_utf8_lossy(&bytes)
        );
    }
    thread::sleep(delay);
    let _ = stdin.write_all(answer);
    let _ = stdin.flush();
    drop(stdin);

    let deadline = Instant::now() + Duration::from_secs(10);
    let status = loop {
        match child.try_wait().expect("poll script") {
            Some(status) => break status,
            None if Instant::now() < deadline => thread::sleep(Duration::from_millis(50)),
            None => {
                kill_pty_tree(&mut child);
                let bytes = reader.join().expect("join reader");
                panic!("timeout sin salir:\n{}", String::from_utf8_lossy(&bytes));
            }
        }
    };
    let bytes = reader.join().expect("join reader");
    (
        status.success(),
        String::from_utf8_lossy(&bytes).into_owned(),
    )
}

const GATE_FILTER: &str = "progress_pty_gate_v20_limpia_y_repinta_sin_fetching";
const GATE_PROMPT: &str = "Do you want to run these tests?";

/// F9/F1 en PTY real: escenario C2→V-20→test del dueño. La descarga deja
/// su línea tqdm en la barra; al entrar la gate hay clear y la barra se
/// pausa (sin «Fetching» ni contador durante el prompt); al responder,
/// clear + repintado de cabecera y la barra sigue con la etapa del test.
#[test]
fn progress_pty_gate_v20_limpia_y_repinta_sin_fetching() {
    if std::env::var_os(CHILD).is_some() {
        use tepochcalli::ports::{current_live_output, Ui};

        let spec = tepochcalli::ports::ProgressSpec {
            title: "Changing embedder".to_string(),
            steps: 3,
            eta: None,
            stage: Some("C"),
            header: Some(
                tepochcalli::ports::operation_screen(
                    "0.1.0-beta.15",
                    Some("0.1.0-beta.15"),
                    "BAAI/bge-m3 (cpu)",
                    "/vault-pty-xyz",
                    "🟣 Change Embedder 🟣",
                    "The following files/directories will be replaced and updated:",
                    &[".tepochcalli/models/"],
                    &tepochcalli::ports::esc_rollback_warning("0.1.0-beta.15"),
                )
                .render(),
            ),
            banner: "Downloading",
        };
        let cancel = tepochcalli::domain::CancelToken::new();
        let view = tepochcalli::application::HomeView {
            spec: tepochcalli::domain::menu_spec(tepochcalli::domain::InstalledState::UpToDate),
            wizard: "0.1.0-beta.15".to_string(),
            installed: Some("0.1.0-beta.15".to_string()),
            embedder: tepochcalli::application::EmbedderPresence::LocalModel,
            embedder_detail: "BAAI/bge-m3 (cpu)".to_string(),
            vault: "/vault-pty-xyz".to_string(),
        };
        tepochcalli::adapters::TtyUi.run_stages(&spec, &cancel, &mut |progress| {
            progress.set_stage(Some("C1 Scanning installed models…"));
            progress.advance();
            progress.set_stage(Some("C2 Downloading embedding model…"));
            if let Some(live) = current_live_output() {
                live.progress("Fetching 20 files: 100% 20/20");
            }
            thread::sleep(Duration::from_millis(400));
            progress.advance(); // F1: el tqdm de C2 deja la barra aquí
            let run = tepochcalli::application::v20_gate(
                &tepochcalli::adapters::TtyUi,
                false,
                "C2",
                &view,
                "BAAI/bge-m3",
            )
            .expect("gate V-20");
            println!("GATE_RUN={run}");
            progress.set_stage(Some("Testing embedding model…"));
            thread::sleep(Duration::from_millis(700));
            progress.advance();
        });
        println!("FINAL=3/3");
        return;
    }

    // ↓ + Enter: «Probar Modelo Embebido»; 800 ms de espera con el prompt
    // abierto para dar ventana a cualquier redibujo indebido.
    let (success, out) = run_pty(
        GATE_FILTER,
        GATE_PROMPT,
        b"\x1b[B\r",
        Duration::from_millis(800),
    );
    assert!(success, "el hijo debe cerrar limpio: {out}");
    assert!(out.contains("GATE_RUN=true"), "se eligió probar: {out:?}");
    assert!(out.contains("FINAL=3/3"), "la operación termina: {out:?}");

    let clear = "\x1b[H\x1b[2J\x1b[3J";
    let clears: Vec<usize> = out.match_indices(clear).map(|(at, _)| at).collect();
    assert!(
        clears.len() >= 3,
        "clear al entrar en la operación y a ambos lados de la gate: {clears:?}\n{out:?}"
    );
    let gate_in = clears[1];
    let gate_out = clears[2];
    let v20_at = out.find("Test Model Embedder").expect("pantalla V-20");
    assert!(
        gate_in < v20_at,
        "el clear de entrada precede al texto de la gate"
    );

    // La descarga sí dibujó su tqdm antes de la gate (setup válido)…
    let fetch_at = out.find("Fetching").expect("el tqdm de C2 se dibujó");
    assert!(fetch_at < gate_in, "«Fetching» solo antes de la gate");
    // …y desde el clear de la gate no vuelve jamás (F1 + pausa F3).
    assert!(
        !out[gate_in..].contains("Fetching"),
        "sin «Fetching» tras entrar en la gate:\n{out:?}"
    );
    // Durante panel+select no hay contador ni etapa de barra en pantalla.
    let during = &out[v20_at..gate_out];
    assert!(
        !during.contains("2/3") && !during.contains("C2 Downloading"),
        "sin barra durante la gate:\n{during:?}"
    );
    // Al volver: cabecera repintada tras el segundo clear y etapa de test.
    let back = &out[gate_out..];
    assert!(
        back.contains("/vault-pty-xyz"),
        "cabecera de operación repintada tras la gate:\n{back:?}"
    );
    let tested_at = out
        .find("Testing embedding model…")
        .expect("etapa del test");
    assert!(
        tested_at > gate_out,
        "la etapa del test va tras el repintado"
    );
    // Corrector 2026-12-10: marco de operación y banner presentes, sin
    // envoltura `== … ==`; el banner se repinta tras la gate con la
    // cabecera (al menos dos apariciones: entrada y vuelta).
    assert!(
        out.contains("⎡ 🟣 Change Embedder 🟣 ⎦"),
        "marco de Change Embedder presente: {out:?}"
    );
    assert!(
        !out.contains("== Changing embedder ==") && !out.contains("== 🧪"),
        "sin envoltura == de panel: {out:?}"
    );
    let banner = "▏▎▍▌▋▊▉▉▉▉▉▉▉▉ Downloading ▉";
    assert!(
        out.matches(banner).count() >= 2,
        "banner al entrar y repintado tras la gate: {out:?}"
    );
    assert!(
        back.contains(banner),
        "el repintado tras la gate incluye el banner:\n{back:?}"
    );
}
