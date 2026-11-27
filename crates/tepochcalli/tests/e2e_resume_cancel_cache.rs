//! I-2: `--resume` con descarga cancelada conserva `.cache/` SIN que el
//! rollback lo cuente como resto: salida 41 y cero `leftovers`.
//!
//! El gate es un `python` falso que crea la caché HF y cuelga; el SIGINT
//! cancela el token compartido, la purga conserva `.cache/` y el rollback
//! mide el vault contra el snapshot tomado antes del primer write.

use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// Si el test falla antes del SIGINT, el hijo y su `sleep` no quedan huérfanos.
struct SignalOnDrop(Option<u32>);

impl Drop for SignalOnDrop {
    fn drop(&mut self) {
        if let Some(pid) = self.0.take() {
            // SAFETY: `kill` no es memory-unsafe; ESRCH se ignora si ya terminó.
            unsafe {
                libc::kill(pid as libc::pid_t, libc::SIGINT);
            }
        }
    }
}

fn fixture(root: &Path) -> (PathBuf, PathBuf) {
    let payload = root.join("payload");
    let vault = root.join("vault");
    let runtime = vault.join(".tepochcalli");
    for dir in [
        payload.clone(),
        runtime.join("bin"),
        runtime.join("venv").join("bin"),
    ] {
        std::fs::create_dir_all(dir).expect("fixture dir");
    }
    std::fs::write(payload.join("keep.md"), "# payload\n").expect("payload fixture");
    std::fs::write(runtime.join(".install-intent"), "keep.md\n").expect("F3 fixture");
    std::fs::write(runtime.join(".install-state"), "F1\nF2\nF3\nF4\nF5\n").expect("F1..F5 fixture");
    std::fs::write(runtime.join("bin").join("uv"), b"fake-uv").expect("F4 fixture");
    let python = runtime.join("venv").join("bin").join("python");
    std::fs::write(
        &python,
        b"#!/bin/sh\nmkdir -p \"$HF_HOME/.cache\"\n\
          printf parcial > \"$HF_HOME/.cache/partial.incomplete\"\n\
          sleep 30\n",
    )
    .expect("gate falso");
    std::fs::set_permissions(&python, std::fs::Permissions::from_mode(0o755))
        .expect("gate ejecutable");
    (vault, payload)
}

/// Espera a que el gate falso cree la caché: es la señal de que la descarga
/// (cancelable) está en curso y de que `.cache/` nació DURANTE la corrida.
fn wait_for_cache(vault: &Path) {
    let partial = vault.join(".tepochcalli/models/.cache/partial.incomplete");
    let deadline = Instant::now() + Duration::from_secs(20);
    while !partial.exists() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(20));
    }
    assert!(
        partial.exists(),
        "el gate falso debió crear la caché antes del SIGINT"
    );
}

#[cfg(unix)]
#[test]
fn e2e_resume_cancel_con_cache_devuelve_41_sin_restos() {
    let dir = tempfile::tempdir().expect("tempdir del vault");
    let (vault, payload) = fixture(dir.path());
    let mut child = Command::new(env!("CARGO_BIN_EXE_tepochcalli"))
        .args([
            "install",
            "--non-interactive",
            "--resume",
            "--vault",
            vault.to_str().expect("utf-8"),
            "--payload",
            payload.to_str().expect("utf-8"),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn install --resume");
    let mut signal = SignalOnDrop(Some(child.id()));
    wait_for_cache(&vault);
    // SAFETY: SIGINT al wizard activa su `SigintGuard`; el watcher del gate
    // mata después al grupo del hijo, así que no queda `sleep` huérfano.
    unsafe {
        libc::kill(child.id() as libc::pid_t, libc::SIGINT);
    }
    let out = child.wait_with_output().expect("wait install --resume");
    signal.0 = None;
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(41),
        "una cancelación con `.cache/` no es rollback incompleto (42):\n{stderr}"
    );
    assert!(
        stderr.contains("revertida tras cancelar"),
        "el motivo de la salida es la cancelación:\n{stderr}"
    );
    assert!(
        !stderr.contains("rollback INCOMPLETO"),
        "`.cache/` se conserva y NO cuenta como resto:\n{stderr}"
    );
    assert!(
        stderr.contains("rollback aplicado"),
        "rollback verificado:\n{stderr}"
    );
    assert!(
        vault
            .join(".tepochcalli/models/.cache/partial.incomplete")
            .is_file(),
        "la caché HF reanudable sobrevive a la cancelación"
    );
}
