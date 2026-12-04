//! SIGINT real (`kill -INT`) sobre los comandos de mantenimiento: cada uno
//! debe traducir la señal a su PROPIO token (41 + compensación), no morir con
//! 130 a mitad de copia sin journal.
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

/// `true` si el vault tiene ya una carpeta de backup del desinstall.
fn backup_dir(vault: &Path) -> Option<PathBuf> {
    std::fs::read_dir(vault)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .find(|path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with(".tepochcalli-backup-"))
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
/// ficheros: la copia del backup tarda) y una nota del usuario.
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

/// `remove` a mitad del backup: SIGINT debe descartar el backup parcial y
/// devolver 41 con el vault intacto (nada de 130 ni de restos).
#[test]
fn remove_con_sigint_sale_41_y_conserva_el_vault() {
    let vault = remove_fixture();
    let path = vault.path().to_str().expect("utf8");
    let child = spawn(&["remove", "--vault", path, "--confirm", "--non-interactive"]);
    assert!(
        wait_until(|| backup_dir(vault.path()).is_some()),
        "el backup empieza antes de la señal (fixture demasiado pequeño)"
    );

    sigint(&child);
    let (code, stderr) = finish(child);

    assert_eq!(code, 41, "SIGINT en remove sale 41, no 130\n{stderr}");
    assert!(
        stderr.contains("Cancelado"),
        "panel de cancelación:\n{stderr}"
    );
    for scope in [".opencode", ".tepochcalli", "opencode.json"] {
        assert!(
            vault.path().join(scope).exists(),
            "{scope} no puede desaparecer"
        );
    }
    assert!(
        backup_dir(vault.path()).is_none(),
        "el backup parcial se descarta"
    );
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

/// `update` a mitad de la sobrescritura: SIGINT revierte el journal (los
/// bytes originales vuelven, sin `.bak` huérfanos) y sale 41.
#[test]
fn update_con_sigint_sale_41_y_revierte_el_journal() {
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
            std::fs::read_dir(vault.path().join(".opencode/bulk"))
                .is_ok_and(|mut entries| entries.next().is_some())
        }),
        "la sobrescritura empieza antes de la señal"
    );

    sigint(&child);
    let (code, stderr) = finish(child);

    assert_eq!(code, 41, "SIGINT en update sale 41, no 130\n{stderr}");
    assert_eq!(
        std::fs::read(vault.path().join("AGENTS.md")).expect("AGENTS.md"),
        "# mío\n".as_bytes(),
        "el journal restaura los bytes originales"
    );
    let leftovers = std::fs::read_dir(vault.path().join(".opencode/bulk"))
        .map(|entries| entries.flatten().count())
        .unwrap_or(0);
    assert_eq!(leftovers, 0, "ningún fichero escrito sobrevive al rollback");
    let baks = walk_count_baks(&vault.path().join(".opencode"));
    assert_eq!(baks, 0, "ningún .bak huérfano tras el rollback");
}

fn walk_count_baks(dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| {
            let path = entry.path();
            if path.is_dir() {
                walk_count_baks(&path)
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
