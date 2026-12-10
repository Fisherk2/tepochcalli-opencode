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
            header: Some(tepochcalli::ports::progress_header(
                "/vault-pty-xyz",
                &[".tepochcalli/"],
                tepochcalli::ports::ESC_ROLLBACK_WARNING,
            )),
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

    let setup = format!("stty rows 24 cols 100; exec \"$T6_BIN\" {FILTER} --exact --nocapture");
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
    let reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        let mut buf = [0u8; 4096];
        let mut notified = false;
        loop {
            match stdout.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    bytes.extend_from_slice(&buf[..n]);
                    if !notified && bytes.windows(PROMPT.len()).any(|w| w == PROMPT.as_bytes()) {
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
    let _ = stdin.write_all(b"\r");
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
    let out = String::from_utf8_lossy(&bytes);

    assert!(status.success(), "el hijo debe cerrar limpio: {out}");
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
}
