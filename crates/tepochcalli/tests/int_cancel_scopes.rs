//! H7/H8 cancelación (R-offline-2): [`CancellingUi`] dispara el token antes de
//! `work`, así que `run_update`/`run_uninstall` abortan tipados y el vault no
//! cambia. Cubre las dos operaciones de escritura con alcance fijo de ficheros.

// `common` es módulo compartido: este target no toca la mayoría de fakes.
mod common;

use common::{CancellingUi, FakePayload};
#[cfg(unix)]
use tepochcalli::adapters::StdCommandRunner;
#[cfg(unix)]
use tepochcalli::domain::CancelToken;
use tepochcalli::domain::WizardError;
#[cfg(unix)]
use tepochcalli::ports::CommandRunner;
use tepochcalli::{run_uninstall, run_update};

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().expect("tempdir para la cancelación")
}

/// Payload que completa UNA escritura (con su `.bak` y su journal, como
/// `overwrite_file`) y cancela antes de la siguiente: el caso «cancelé a mitad».
struct CancelAfterOneWrite {
    src: std::path::PathBuf,
}

impl tepochcalli::ports::PayloadSource for CancelAfterOneWrite {
    fn materialize_report(
        &self,
        dest: &std::path::Path,
    ) -> Result<tepochcalli::ports::MergeReport, WizardError> {
        tepochcalli::ports::PayloadSource::materialize_report(&FakePayload::new(&self.src), dest)
    }

    fn materialize_overwrite(
        &self,
        dest: &std::path::Path,
        scopes: &[&str],
        journal: &mut tepochcalli::ports::OverwriteJournal,
        cancel: Option<&tepochcalli::domain::CancelToken>,
    ) -> Result<(), WizardError> {
        // Mismo journal que `overwrite_file`: backup + written antes del copy.
        let target = dest.join("AGENTS.md");
        let original = std::fs::read(&target).map_err(|_| WizardError::DiskFull)?;
        std::fs::write(tepochcalli::ports::backup_path(&target), original)
            .map_err(|_| WizardError::DiskFull)?;
        journal.backed_up.push(target.clone());
        std::fs::write(&target, b"nuevo\n").map_err(|_| WizardError::DiskFull)?;
        journal.written.push(target);
        cancel.expect("run_update pasa token").cancel();
        tepochcalli::adapters::payload::overwrite_tree(&self.src, dest, scopes, journal, cancel)
    }
}

#[test]
fn update_cancelado_antes_de_escribir_deja_el_vault_intacto() {
    let payload = tmp();
    let vault = tmp();
    std::fs::write(payload.path().join("AGENTS.md"), "nuevo\n").expect("fixture payload");
    std::fs::write(vault.path().join("AGENTS.md"), "mío\n").expect("fixture vault");

    let err = run_update(
        &FakePayload::new(payload.path()),
        &CancellingUi::default(),
        vault.path(),
    )
    .expect_err("un update cancelado debe abortar tipado");

    assert!(matches!(err, WizardError::UserAborted), "got: {err:?}");
    assert_eq!(
        std::fs::read_to_string(vault.path().join("AGENTS.md")).expect("leer AGENTS.md"),
        "mío\n",
        "un overwrite cancelado no pisa nada"
    );
    assert!(
        !vault.path().join("AGENTS.md.bak").exists(),
        "sin escritura no hay backup"
    );
}

#[test]
fn update_cancelado_tras_una_escritura_revierte_esa_escritura() {
    let payload = tmp();
    let vault = tmp();
    std::fs::write(payload.path().join("AGENTS.md"), "nuevo\n").expect("fixture payload");
    std::fs::write(payload.path().join("otro.md"), "otro\n").expect("fixture payload");
    std::fs::write(vault.path().join("AGENTS.md"), "mío\n").expect("fixture vault");

    let err = run_update(
        &CancelAfterOneWrite {
            src: payload.path().to_path_buf(),
        },
        &CancellingUi::default(),
        vault.path(),
    )
    .expect_err("un update cancelado a mitad debe abortar tipado");

    assert!(matches!(err, WizardError::UserAborted), "got: {err:?}");
    assert_eq!(
        std::fs::read_to_string(vault.path().join("AGENTS.md")).expect("leer AGENTS.md"),
        "mío\n",
        "el journal conserva la escritura y rollback_overwrite la revierte"
    );
    assert!(
        !vault.path().join("AGENTS.md.bak").exists(),
        "el rollback retira el backup tras restaurar"
    );
}

#[test]
fn uninstall_cancelado_antes_del_backup_conserva_los_tres_scopes() {
    let vault = tmp();
    std::fs::create_dir_all(vault.path().join(".opencode")).expect("scope .opencode");
    std::fs::write(vault.path().join(".opencode/x.md"), "x\n").expect("fichero .opencode");
    std::fs::create_dir_all(vault.path().join(".tepochcalli")).expect("scope .tepochcalli");
    std::fs::write(
        vault.path().join(".tepochcalli/pyproject.toml"),
        "version = \"0.1.0\"\n",
    )
    .expect("pyproject del runtime");
    std::fs::write(vault.path().join("opencode.json"), "{}\n").expect("opencode.json");
    std::fs::write(vault.path().join("nota.md"), "# mía\n").expect("nota del usuario");

    let err = run_uninstall(&CancellingUi::default(), vault.path())
        .expect_err("un desinstall cancelado debe abortar tipado");

    assert!(matches!(err, WizardError::UserAborted), "got: {err:?}");
    for scope in [".opencode", ".tepochcalli", "opencode.json"] {
        assert!(
            vault.path().join(scope).exists(),
            "{scope} debe seguir presente"
        );
    }
    assert_eq!(
        std::fs::read_to_string(vault.path().join("nota.md")).expect("leer nota"),
        "# mía\n"
    );
    let leftovers = std::fs::read_dir(vault.path())
        .expect("leer vault")
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with(".tepochcalli-backup-")
        })
        .count();
    assert_eq!(leftovers, 0, "cancelar antes del backup no deja residuo");
}

/// D-009: el SIGINT (que ratatui en modo raw NO convierte en tecla) activa el
/// MISMO token que consulta el watcher de procesos. El guard se retira al
/// terminar: no queda ni hilo ni handler instalado.
#[cfg(unix)]
#[test]
fn sigint_activa_el_token_compartido() {
    use std::thread;
    use std::time::{Duration, Instant};

    use tepochcalli::adapters::std_proc::SigintGuard;

    let token = CancelToken::new();
    let guard = SigintGuard::new(&token).expect("registrar el handler de SIGINT");
    // SAFETY: `raise` envía SIGINT al hilo del test; el handler de signal-hook
    // lo convierte en `cancel()` en vez de terminar el proceso.
    unsafe {
        libc::raise(libc::SIGINT);
    }
    let deadline = Instant::now() + Duration::from_millis(500);
    while !token.is_cancelled() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(5));
    }
    assert!(token.is_cancelled(), "SIGINT activó el token compartido");
    drop(guard);
}

/// `true` mientras el proceso siga en ejecución (un zombi ya está muerto:
/// solo espera a que su padre lo recoja, algo que no depende del wizard).
#[cfg(unix)]
fn alive(pid: i32) -> bool {
    match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
        Ok(stat) => stat
            .rsplit_once(')')
            .and_then(|(_, tail)| tail.split_whitespace().next())
            .is_some_and(|state| state != "Z"),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => true,
    }
}

/// Limpieza del propio test, también si un aserto falla: espera a que el
/// descendiente termine por sí solo (`sleep 5`) para no dejar huérfanos.
#[cfg(unix)]
struct WaitExit(Option<i32>);

#[cfg(unix)]
impl Drop for WaitExit {
    fn drop(&mut self) {
        use std::thread;
        use std::time::{Duration, Instant};
        if let Some(pid) = self.0 {
            let deadline = Instant::now() + Duration::from_secs(6);
            while alive(pid) && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(20));
            }
        }
    }
}

/// D-009: un `uv` con descendientes (aquí `sh` + `sleep`) no puede dejar el
/// `sleep` vivo con los pipes abiertos al cancelar. El hijo se lanza con
/// `process_group(0)`; matar solo el hijo directo deja al descendiente vivo:
/// esto falla en ROJO hasta que el adapter mate el grupo.
#[cfg(unix)]
#[test]
fn cancelar_mata_el_grupo_del_hijo_y_sus_descendientes() {
    use std::thread;
    use std::time::{Duration, Instant};

    let dir = tempfile::tempdir().expect("tempdir para el grupo");
    let pid_file = dir.path().join("sleep.pid");
    let script = format!("sleep 5 & echo $! > '{}'; wait", pid_file.display());
    let token = CancelToken::new();
    let arm = token.clone();
    let wait_file = pid_file.clone();
    // Disparo cuando el descendiente ya existe: sin esta espera, una máquina
    // cargada podría cancelar antes de que `sh` escriba su PID y el test
    // daría un falso verde por no encontrar al descendiente.
    let trigger = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(2);
        while !wait_file.exists() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        arm.cancel();
    });
    let started = Instant::now();
    let got = StdCommandRunner.run_cancellable(
        "sh",
        &["-c", &script],
        dir.path(),
        &[],
        Duration::from_secs(10),
        &token,
    );
    let elapsed = started.elapsed();
    let _ = trigger.join();

    let pid = std::fs::read_to_string(&pid_file)
        .ok()
        .and_then(|text| text.trim().parse::<i32>().ok());
    // Limpieza en ROJO y en VERDE: si la cancelación no mató al descendiente,
    // el Drop espera a que `sleep 5` termine solo.
    let _cleanup = WaitExit(pid);

    assert_eq!(got, Err(WizardError::UserAborted));
    assert!(
        token.is_cancelled(),
        "el watcher observa el token compartido"
    );
    assert!(
        elapsed < Duration::from_millis(250),
        "el kill debe cortar la espera del hijo: {elapsed:?}"
    );
    let pid = pid.expect("el descendiente escribió su PID antes del disparo");
    assert!(
        !alive(pid),
        "el descendiente con los pipes abiertos no puede quedar vivo tras cancelar (pid {pid})"
    );
}
