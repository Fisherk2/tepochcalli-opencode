//! SIGINT real (`kill -INT`) sobre los comandos de mantenimiento: cada uno
//! debe traducir la señal a su PROPIO token (41 + staging descartado o dejado
//! para la corrida siguiente), no morir con 130 a mitad de copia.
//!
//! `remove`, `update` y `reindex` se llevan a una ventana larga y observable
//! (miles de entradas / un `python` que duerme) antes de la señal; así la
//! prueba es determinista sin depender de tiempos de pared. `config embedder`
//! no puede alcanzar una fase cancelable sin red/modelo (el id se teclea y el
//! gate descarga ~470 MB): se declara el límite y su cableado queda fijado por
//! `int_cancel_scopes.rs`.

#![cfg(unix)]

mod common;

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use common::helpers::{bin, stderr_text};

/// Entradas suficientes para que copiar/sobrescribir tarde segundos: la
/// señal llega con trabajo pendiente garantizado.
const MANY: usize = 20_000;

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().expect("tempdir del fixture")
}

fn write(path: &Path, body: &[u8]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("fixture dir");
    }
    std::fs::write(path, body).expect("fixture file");
}

/// `true` si el vault tiene ya el staging de ADR-022.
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
        .expect("spawn del binario")
}

/// `kill -INT <pid>` sin `libc`: solo al hijo, nunca al grupo del test.
fn sigint(child: &Child) {
    let status = Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .expect("kill disponible");
    assert!(status.success(), "kill -INT falló: {status:?}");
}

/// Espera la condición hasta 10 s (spin de 1 ms): el fixture garantiza que
/// llega. `false` = nunca ocurrió (la prueba debe fallar con su mensaje).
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
    let out = child.wait_with_output().expect("wait del hijo");
    (out.status.code().unwrap_or(-1), stderr_text(&out))
}

/// Vault con los tres scopes de H8, una entrada bloqueante (miles de
/// ficheros: el borrado del staging tarda) y una nota del usuario.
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

/// `remove` a mitad del borrado: SIGINT sale 41 y NO deja backup con nombre.
/// El staging pendiente lo limpia la corrida siguiente (ADR-022 §2).
#[test]
fn remove_con_sigint_sale_41_sin_backup_y_la_siguiente_corrida_termina() {
    let vault = remove_fixture();
    let path = vault.path().to_str().expect("utf8");
    let child = spawn(&["remove", "--vault", path, "--confirm", "--non-interactive"]);
    assert!(
        wait_until(|| staging_dir(vault.path()).is_some()),
        "el staging aparece antes de la señal (fixture demasiado pequeño)"
    );

    sigint(&child);
    let (code, stderr) = finish(child);

    assert!(
        code == 41 || code == 0,
        "SIGINT en remove sale 41 (o 0 si terminó): {code}\n{stderr}"
    );
    assert!(
        !std::fs::read_dir(vault.path())
            .expect("vault readable")
            .flatten()
            .any(|entry| entry
                .file_name()
                .to_string_lossy()
                .starts_with(".tepochcalli-backup-")),
        "el remove no crea backups con nombre"
    );
    assert_eq!(
        std::fs::read(vault.path().join("00-resources/nota.md")).expect("nota"),
        b"# nota\n",
        "las notas del usuario nunca se tocan"
    );

    // Next run finishes whatever the signal left (staging included).
    let child = spawn(&["remove", "--vault", path, "--confirm", "--non-interactive"]);
    let (code, stderr) = finish(child);
    assert_eq!(code, 0, "la corrida siguiente termina el remove\n{stderr}");
    for scope in [".opencode", ".tepochcalli", "opencode.json"] {
        assert!(
            !vault.path().join(scope).exists(),
            "{scope} desaparece al final"
        );
    }
    assert_eq!(
        std::fs::read(vault.path().join("00-resources/nota.md")).expect("nota"),
        b"# nota\n"
    );
}

/// Payload con miles de entradas y un `AGENTS.md` que el vault ya tiene.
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

/// `update` a mitad del staging (miles de copias): SIGINT descarta el staging,
/// no publica nada, no deja `.bak` y sale 41.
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
        "el staging empieza antes de la señal"
    );

    sigint(&child);
    let (code, stderr) = finish(child);

    assert_eq!(code, 41, "SIGINT en update sale 41, no 130\n{stderr}");
    assert_eq!(
        std::fs::read(vault.path().join("AGENTS.md")).expect("AGENTS.md"),
        "# mío\n".as_bytes(),
        "nada se publica mientras el staging está a medias"
    );
    assert!(
        !vault.path().join(".opencode/bulk").exists(),
        "ningún fichero del staging se publica"
    );
    assert!(
        staging_dir(vault.path()).is_none(),
        "cancelar descarta el staging (ADR-022)"
    );
    assert_eq!(count_baks(vault.path()), 0, "sin .bak en ningún sitio");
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

/// Vault instalado con un `python` del venv que duerme: el refresh queda
/// vivo el tiempo suficiente para la señal.
fn reindex_fixture() -> tempfile::TempDir {
    let vault = tmp();
    write(
        &vault.path().join(".tepochcalli/tepochcalli.toml"),
        b"[embedding]\nprovider = \"local\"\nmodel = \"BAAI/bge-m3\"\ndevice = \"cpu\"\n",
    );
    write(
        &vault.path().join(".tepochcalli/db/index-meta.json"),
        b"{\"model\":\"BAAI/bge-m3\",\"dims\":1024}\n",
    );
    write(
        &vault.path().join(".tepochcalli/pyproject.toml"),
        b"[project]\nversion = \"0.1.0\"\n",
    );
    let marker = vault.path().join(".refresh-started");
    let script = format!("#!/bin/sh\ntouch '{}'\nsleep 20\n", marker.display());
    let python = vault.path().join(".tepochcalli/venv/bin/python");
    write(&python, script.as_bytes());
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(&python, std::fs::Permissions::from_mode(0o755))
        .expect("python ejecutable");
    vault
}

/// `reindex` con el refresh en curso: SIGINT mata al hijo, no reescribe el
/// sidecar y sale 41.
#[test]
fn reindex_con_sigint_sale_41_sin_reescribir_el_sidecar() {
    let vault = reindex_fixture();
    let path = vault.path().to_str().expect("utf8");
    let meta = std::fs::read(vault.path().join(".tepochcalli/db/index-meta.json")).expect("meta");
    let child = spawn(&["reindex", "--vault", path, "--confirm", "--non-interactive"]);
    assert!(
        wait_until(|| vault.path().join(".refresh-started").exists()),
        "el refresh arranca antes de la señal"
    );

    sigint(&child);
    let (code, stderr) = finish(child);

    assert_eq!(code, 41, "SIGINT en reindex sale 41, no 130\n{stderr}");
    assert_eq!(
        std::fs::read(vault.path().join(".tepochcalli/db/index-meta.json")).expect("meta"),
        meta,
        "un refresh cancelado no reescribe el sidecar"
    );
    assert!(
        !vault
            .path()
            .join(".tepochcalli/db/index-meta.json.tmp")
            .exists(),
        "sin stage huérfano"
    );
}
