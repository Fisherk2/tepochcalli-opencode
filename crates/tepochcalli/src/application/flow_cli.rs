//! Shared flow-CLI subprocess trunk: every stage that talks to
//! `tepochcalli_flow` (I5 gate, the metadata probe and reindex refreshes)
//! convenes here (was: five hand-copied interpreter/env/status blocks — H1:
//! only the retired swap and phase7 carried the interpreter guard). I1 no
//! longer spawns Python at all.
//!
//! The caller keeps its parser and its locals; only the spawn trunk is
//! shared. `HF_TOKEN` travels only in the child env, never logged.

use std::path::Path;

use crate::domain::error::{stash_phase_detail, stash_timeout_stderr, status_label};
use crate::domain::{CancelToken, WizardError};
use crate::ports::{CommandOutput, CommandRunner};

use super::installer::{venv_python, RUNTIME_DIR, VENV_DIR_NAME};

/// Model cache dir, sandboxed under the vault via `HF_HOME` (shared by the
/// I2 download, I5 gate and C2 download: fetched once, reused every pass).
/// `pub(super)`: I2 deriva de aquí el path estable del snapshot.
pub(super) const MODELS_DIR: &str = "models";

/// Plazos de subprocess (L3-6): el gate mide RSS de un embed (generoso:
/// descarga de modelo incluida); el refresh reconstruye el índice sobre
/// vaults grandes (900 s); el probe de metadatos del repo (sin pesos) es
/// una llamada corta (120 s). Un cuelgue de infarto se mata tipado, nunca
/// cuelga el instalador.
///
/// Gate default 1800 s (S2, evidencia beta.11 en NTFS/fuseblk): una corrida
/// en frío murió a los 900 s sin una sola línea de progreso del hijo; la
/// fase de imports ML sola midió 269,4 s en caliente y el import-check
/// 175,3 s en frío / 60,4 s en caliente — 900 s no cubre el arranque frío.
pub(super) const GATE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(1800);

/// Status reservado en `CommandOutput` para un veredicto de plazo vencido
/// entregado por un `CommandRunner` (el adaptador real entrega `Err(Timeout)`
/// y el doble lo simula aquí): nunca es un código de salida del flow.
pub(super) const TIMEOUT_STATUS: i32 = i32::MIN;
pub(super) const REFRESH_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(900);
pub(super) const PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120);

/// Plazo efectivo del probe de metadatos (ADR-020 §4.4): el default de
/// producción, salvo que `TEPOCHCALLI_PROBE_TIMEOUT_SECS` lo suba — en
/// fuseblk la suite completa estira los imports en frío por encima de 120 s y
/// el gate quedaba rojo por latencia, no por cableado. Valores inválidos o 0
/// caen al default.
pub(super) fn probe_timeout() -> std::time::Duration {
    std::env::var("TEPOCHCALLI_PROBE_TIMEOUT_SECS")
        .ok()
        .and_then(|raw| raw.parse::<u64>().ok())
        .filter(|secs| *secs > 0)
        .map_or(PROBE_TIMEOUT, std::time::Duration::from_secs)
}

/// Plazo efectivo del gate `embed-check` (S2): el default de producción
/// ([`GATE_TIMEOUT`], 1800 s), salvo que `TEPOCHCALLI_GATE_TIMEOUT_SECS`
/// lo suba/baje — mismo patrón que el probe. Inválidos o 0 ⇒ default.
pub(super) fn gate_timeout() -> std::time::Duration {
    std::env::var("TEPOCHCALLI_GATE_TIMEOUT_SECS")
        .ok()
        .and_then(|raw| raw.parse::<u64>().ok())
        .filter(|secs| *secs > 0)
        .map_or(GATE_TIMEOUT, std::time::Duration::from_secs)
}

/// Run the vault venv interpreter with its model-cache sandbox and the
/// caller's argv. A vault without the interpreter means I4 never ran: typed
/// `Internal`, never a spawn attempt. A non-zero child status is
/// `PhaseFailed`; the caller owns parsing the stdout payload.
pub(super) fn run_flow_cli(
    proc: &dyn CommandRunner,
    vault: &Path,
    args: &[&str],
    extra_env: &[(&str, &str)],
    token: Option<&str>,
    cancel: Option<&CancelToken>,
    timeout: std::time::Duration,
) -> Result<CommandOutput, WizardError> {
    // shortcut: a vault without the venv interpreter means I4 never ran;
    // same class as I4's missing-`uv` check (typed, never a spawn attempt).
    let python = venv_python(&vault.join(RUNTIME_DIR).join(VENV_DIR_NAME));
    if !python.is_file() {
        return Err(WizardError::Internal);
    }
    let models = vault
        .join(RUNTIME_DIR)
        .join(MODELS_DIR)
        .to_string_lossy()
        .into_owned();
    let program = python.to_str().ok_or(WizardError::Internal)?.to_string();
    let mut env: Vec<(&str, &str)> = vec![
        ("HF_HOME", &models),
        ("SENTENCE_TRANSFORMERS_HOME", &models),
    ];
    env.extend_from_slice(extra_env);
    if let Some(secret) = token {
        // shortcut: the token travels only in the child env (T11g redacts all
        // UI/log surfaces; a generic env-scrubber is T15 scope).
        env.push(("HF_TOKEN", secret));
    }
    let result = match cancel {
        Some(cancel) => proc.run_cancellable(&program, args, vault, &env, timeout, cancel),
        None => proc.run_with_timeout(&program, args, vault, &env, timeout),
    };
    let out = match result {
        Ok(out) => out,
        // El adaptador ya tipó el plazo vencido: nunca lo aplanes a PhaseFailed.
        Err(WizardError::Timeout) => return Err(WizardError::Timeout),
        Err(err) => return Err(err),
    };
    if out.status == TIMEOUT_STATUS {
        // El stderr vivo del gate cruza el puerto en `CommandOutput`.
        stash_timeout_stderr(out.stderr);
        return Err(WizardError::Timeout);
    }
    if out.status != 0 {
        // El status real y la cola del stderr viajan al panel (T15): sin
        // ellos, un traceback de Python o un OOM se veían como un 42 mudo.
        stash_phase_detail(status_label(out.status), &out.stderr);
        return Err(WizardError::PhaseFailed);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::VecDeque;

    type Script = VecDeque<Result<CommandOutput, WizardError>>;
    type RecordedCall = (String, Vec<String>, Vec<(String, String)>);

    struct RecordingProc {
        calls: RefCell<Vec<RecordedCall>>,
        script: RefCell<Script>,
    }

    impl CommandRunner for RecordingProc {
        fn run(
            &self,
            program: &str,
            args: &[&str],
            _cwd: &Path,
            env: &[(&str, &str)],
        ) -> Result<CommandOutput, WizardError> {
            self.calls.borrow_mut().push((
                program.to_string(),
                args.iter().map(ToString::to_string).collect(),
                env.iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
            ));
            self.script
                .borrow_mut()
                .pop_front()
                .unwrap_or(Err(WizardError::Internal))
        }
    }

    fn out() -> CommandOutput {
        CommandOutput {
            status: 0,
            stdout: "{\"ok\":true}".to_string(),
            stderr: String::new(),
        }
    }

    fn fake_venv(vault: &Path) {
        let python = venv_python(&vault.join(RUNTIME_DIR).join(VENV_DIR_NAME));
        if let Some(parent) = python.parent() {
            if let Err(err) = std::fs::create_dir_all(parent) {
                panic!("venv fixture: {err}");
            }
        }
        if let Err(err) = std::fs::write(&python, b"fake-python") {
            panic!("python fixture: {err}");
        }
    }

    fn proc_with(script: Script) -> RecordingProc {
        RecordingProc {
            calls: RefCell::new(Vec::new()),
            script: RefCell::new(script),
        }
    }

    #[test]
    fn run_flow_cli_sets_the_sandbox_and_the_token_in_child_env_only() {
        let vault = match tempfile::tempdir() {
            Ok(dir) => dir,
            Err(err) => panic!("tempdir: {err}"),
        };
        fake_venv(vault.path());
        let proc = proc_with(VecDeque::from(vec![Ok(out())]));
        let got = run_flow_cli(
            &proc,
            vault.path(),
            &["-m", "tepochcalli_flow", "refresh"],
            &[],
            Some("hf-secret"),
            None,
            REFRESH_TIMEOUT,
        );
        let got = match got {
            Ok(out) => out,
            Err(err) => panic!("cli run: {err:?}"),
        };
        assert_eq!(got.stdout, "{\"ok\":true}");
        let calls = proc.calls.borrow();
        assert_eq!(calls.len(), 1, "una sola llamada");
        let (program, args, env) = &calls[0];
        let expected = venv_python(&vault.path().join(RUNTIME_DIR).join(VENV_DIR_NAME));
        let expected_path = match expected.to_str() {
            Some(path) => path.to_string(),
            None => panic!("venv path utf-8"),
        };
        assert_eq!(program, &expected_path, "programa = intérprete del venv");
        assert_eq!(
            args.iter().map(String::as_str).collect::<Vec<_>>(),
            ["-m", "tepochcalli_flow", "refresh"]
        );
        for key in ["HF_HOME", "SENTENCE_TRANSFORMERS_HOME"] {
            let value = match env
                .iter()
                .find_map(|(k, v)| (k == key).then_some(v.as_str()))
            {
                Some(value) => value,
                None => panic!("el env del hijo lleva {key}: {env:?}"),
            };
            assert!(
                value.ends_with("/models") || value.ends_with("\\models"),
                "el sandbox apunta al models/ del vault: {env:?}"
            );
        }
        let token = match env
            .iter()
            .find_map(|(k, v)| (k == "HF_TOKEN").then_some(v.as_str()))
        {
            Some(token) => token,
            None => panic!("HF_TOKEN en el env del hijo: {env:?}"),
        };
        assert_eq!(token, "hf-secret");
        // El token viaja solo en el env del hijo: nunca en argv ni programa.
        assert!(!program.contains("hf-secret"));
        assert!(!args.iter().any(|arg| arg.contains("hf-secret")));
    }

    #[test]
    fn missing_interpreter_is_internal_without_any_spawn() {
        let vault = match tempfile::tempdir() {
            Ok(dir) => dir,
            Err(err) => panic!("tempdir: {err}"),
        };
        let proc = proc_with(VecDeque::from(vec![Ok(out())]));
        assert_eq!(
            run_flow_cli(
                &proc,
                vault.path(),
                &["-m", "tepochcalli_flow"],
                &[],
                None,
                None,
                REFRESH_TIMEOUT,
            ),
            Err(WizardError::Internal)
        );
        assert!(proc.calls.borrow().is_empty(), "no spawn sin venv");
    }

    #[test]
    fn timeout_gate_devuelve_46_y_conserva_stderr_del_gate() {
        let vault = match tempfile::tempdir() {
            Ok(dir) => dir,
            Err(err) => panic!("tempdir: {err}"),
        };
        fake_venv(vault.path());
        // El gate dejó su veredicto real antes de agotar el plazo (T18).
        let gate = "{\"ok\":false,\"error_code\":\"E_GATE_TIMEOUT\",\"detail\":\"hf_xet: connection reset\"}";
        let _ = crate::application::flow_contract::parse_gate(gate).expect_err("gate rechazado");
        // El watcher agota el plazo: el stderr vivo viaja en el CommandOutput
        // con el status reservado, no se pierde en el kill.
        let proc = proc_with(VecDeque::from(vec![Ok(CommandOutput {
            status: i32::MIN,
            stdout: String::new(),
            stderr: "hf_xet: connection reset".to_string(),
        })]));
        let err = run_flow_cli(
            &proc,
            vault.path(),
            &["-m", "tepochcalli_flow", "embed-check", "--model", "m"],
            &[],
            None,
            None,
            GATE_TIMEOUT,
        )
        .expect_err("el plazo vencido es un error tipado");
        assert_eq!(
            std::time::Duration::from_secs(1800),
            GATE_TIMEOUT,
            "plazo del gate que cubre el arranque frío en NTFS + descarga"
        );
        assert_eq!(err.exit_code(), 46, "timeout tipado, no PhaseFailed");
        assert!(
            !err.to_string().contains("compensated"),
            "sin aplanar la causa: {err}"
        );
        let stderr = crate::domain::error::take_timeout_stderr().expect("stderr del gate vencido");
        assert!(
            stderr.contains("hf_xet: connection reset"),
            "stderr vivo en el portador: {stderr}"
        );
        let cause = crate::application::take_gate_cause()
            .expect("la causa real del gate sobrevive al timeout");
        assert!(
            cause.context().contains("hf_xet: connection reset"),
            "stderr vivo en el panel: {}",
            cause.context()
        );
    }

    #[test]
    fn non_zero_status_is_phase_failed_and_extra_env_reaches_the_child() {
        let vault = match tempfile::tempdir() {
            Ok(dir) => dir,
            Err(err) => panic!("tempdir: {err}"),
        };
        fake_venv(vault.path());
        let _ = crate::domain::error::take_phase_detail();
        let proc = proc_with(VecDeque::from(vec![Ok(CommandOutput {
            status: 3,
            stdout: String::new(),
            stderr: "ModuleNotFoundError: torch".to_string(),
        })]));
        assert_eq!(
            run_flow_cli(
                &proc,
                vault.path(),
                &["-c", "probe"],
                &[("TEPOCHCALLI_ROOT", ".")],
                None,
                None,
                PROBE_TIMEOUT,
            ),
            Err(WizardError::PhaseFailed)
        );
        // El status real y la cola del stderr sobreviven al enum `Copy`.
        let detail = crate::domain::error::take_phase_detail().expect("detalle del hijo");
        assert_eq!(detail.status, "exit 3");
        assert!(
            detail.tail.contains("ModuleNotFoundError: torch"),
            "el panel recibe la causa real: {detail:?}"
        );
        let calls = proc.calls.borrow();
        assert_eq!(calls.len(), 1, "una sola llamada");
        let (_, _, env) = &calls[0];
        let root = match env
            .iter()
            .find_map(|(k, v)| (k == "TEPOCHCALLI_ROOT").then_some(v.as_str()))
        {
            Some(root) => root,
            None => panic!("TEPOCHCALLI_ROOT del extra_env: {env:?}"),
        };
        assert_eq!(root, ".");
        assert!(
            env.iter().all(|(k, _)| k != "HF_TOKEN"),
            "sin token: {env:?}"
        );
    }

    /// OOM (`SIGKILL`, `status.code() == None` → `-1` en el puerto): el panel
    /// debe decir señal, nunca un exit code inventado.
    #[test]
    fn a_signal_death_is_labelled_as_a_signal_not_an_exit_code() {
        let vault = match tempfile::tempdir() {
            Ok(dir) => dir,
            Err(err) => panic!("tempdir: {err}"),
        };
        fake_venv(vault.path());
        let proc = proc_with(VecDeque::from(vec![Ok(CommandOutput {
            status: -1,
            stdout: String::new(),
            stderr: "Killed".to_string(),
        })]));
        assert_eq!(
            run_flow_cli(
                &proc,
                vault.path(),
                &["-m", "tepochcalli_flow", "refresh"],
                &[],
                None,
                None,
                REFRESH_TIMEOUT,
            ),
            Err(WizardError::PhaseFailed)
        );
        let detail = crate::domain::error::take_phase_detail().expect("detalle del hijo");
        assert_eq!(detail.status, "killed by a signal (no exit code)");
        assert!(detail.tail.contains("Killed"), "{detail:?}");
    }

    /// Restaura la variable al soltar: `set_var` muta el proceso de test entero.
    struct EnvGuard(&'static str, Option<std::ffi::OsString>);

    impl EnvGuard {
        fn set(key: &'static str, value: Option<&str>) -> Self {
            let previous = std::env::var_os(key);
            match value {
                Some(value) => std::env::set_var(key, value),
                None => std::env::remove_var(key),
            }
            Self(key, previous)
        }
    }

    impl Drop for EnvGuard {
        fn drop(&mut self) {
            match self.1.take() {
                Some(value) => std::env::set_var(self.0, value),
                None => std::env::remove_var(self.0),
            }
        }
    }

    const PROBE_KEY: &str = "TEPOCHCALLI_PROBE_TIMEOUT_SECS";
    const GATE_KEY: &str = "TEPOCHCALLI_GATE_TIMEOUT_SECS";

    #[test]
    fn probe_timeout_defaults_to_120s_and_only_a_positive_int_overrides_it() {
        let unset = EnvGuard::set(PROBE_KEY, None);
        assert_eq!(probe_timeout(), PROBE_TIMEOUT, "default de producción");
        drop(unset);

        let valid = EnvGuard::set(PROBE_KEY, Some("300"));
        assert_eq!(probe_timeout(), std::time::Duration::from_secs(300));
        drop(valid);

        for bad in ["0", "soon", "-5", ""] {
            let guard = EnvGuard::set(PROBE_KEY, Some(bad));
            assert_eq!(probe_timeout(), PROBE_TIMEOUT, "inválido {bad:?}");
            drop(guard);
        }
    }

    #[test]
    fn gate_timeout_defaults_to_1800s_and_only_a_positive_int_overrides_it() {
        let unset = EnvGuard::set(GATE_KEY, None);
        assert_eq!(gate_timeout(), GATE_TIMEOUT, "default de producción");
        drop(unset);

        let valid = EnvGuard::set(GATE_KEY, Some("2400"));
        assert_eq!(gate_timeout(), std::time::Duration::from_secs(2400));
        drop(valid);

        for bad in ["0", "soon", "-5", ""] {
            let guard = EnvGuard::set(GATE_KEY, Some(bad));
            assert_eq!(gate_timeout(), GATE_TIMEOUT, "inválido {bad:?}");
            drop(guard);
        }
    }
}
