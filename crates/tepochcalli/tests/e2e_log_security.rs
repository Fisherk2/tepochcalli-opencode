//! e2e de seguridad del log (auditoría 6.13, gaps 1 y 2) contra el binario
//! real, no contra las funciones puras.
//!
//! Gap 1 — redacción: la corrida lleva `HF_TOKEN=hf_…` en el env y provoca
//! escritura de log con una fase que falla (`install` I4 contra un proxy
//! muerto). Ningún `.log` bajo el state dir puede contener el patrón
//! literal: ni el token del env (que el wizard ni siquiera lee), ni los
//! canarios que sí entran por otras costuras (config del vault). La
//! evidencia de que un canario `hf_` que SÍ entra sale redactado la fijan
//! el test del fallback sin subscriber (abajo) y los unitarios de redacción.
//!
//! Gap 2 — precedencia de nivel: `TEPOCHCALLI_LOG` > `RUST_LOG` > default,
//! medido con líneas DEBUG de verdad: el puente `log`→`tracing`
//! (`tracing_log`, inicializado por `try_init`) convierte los `debug!` de
//! ureq —uno por intento HTTP— en eventos del subscriber, así que con `debug`
//! el trail (stderr del binario) las muestra y con `error` (o con el default
//! beta con scope `tepochcalli=debug`) no las deja pasar.
//!
//! Tier: `e2e_*` — todo test lanza el binario (`bin()`), como exige
//! `int_architecture::e2e_tests_spawn_a_process`.

mod common;

use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::time::Duration;

use common::helpers::{bin, stderr_text};

/// Marcador de una línea DEBUG en el formato del trail
/// (`[HH:MM:SS.mmm DEBUG etapa] mensaje`).
const DEBUG_LINE: &str = " DEBUG ";

/// `HF_TOKEN` de la corrida: el wizard no lo lee ni se lo pasa a ningún hijo
/// (allowlist de `build_command`), así que no puede aparecer en ningún log —
/// regresión del gate `grep -E 'hf_[A-Za-z]|sk-'` sobre el archivo.
const ENV_TOKEN: &str = "hf_9Qz4Tb7Rm1Xw5Kp2Ld8Vc3Nf6Hs0Gj";

/// Clave `api_key` del config del vault (costura `secrets_from_vault` →
/// `note_secrets`/`masked` en el informe de fallo).
const CONFIG_KEY: &str = "hf_3Bm7Yq1Zx9Rt5Wp0Kd4Lc8Vn2Hf6Jg";

/// Todos los `.log` bajo el state dir de la corrida (recursivo).
fn logs_under(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(logs_under(&path));
        } else if path.extension().is_some_and(|ext| ext == "log") {
            out.push(path);
        }
    }
    out.sort();
    out
}

/// Contenido de cada log, para las aserciones de ausencia.
fn read_all(logs: &[PathBuf]) -> Vec<(PathBuf, String)> {
    logs.iter()
        .map(|path| {
            let text = std::fs::read_to_string(path)
                .unwrap_or_else(|err| panic!("log ilegible {}: {err}", path.display()));
            (path.clone(), text)
        })
        .collect()
}

/// `install --skip-model` con payload local y un proxy muerto: I1–I3 escriben
/// y I4 revive al intentar descargar el `uv` (exit 20, sin red real). El env
/// siempre lleva `HF_TOKEN`; las dos directivas de log se limpian y luego se
/// fijan las que pida el test.
fn install_dead_proxy(
    state: &Path,
    payload: &Path,
    vault: &Path,
    tepochcalli_log: Option<&str>,
    rust_log: Option<&str>,
) -> Output {
    let mut cmd = bin();
    cmd.args([
        "install",
        "--non-interactive",
        "--skip-model",
        "--vault",
        vault.to_str().expect("utf8 tmp"),
        "--payload",
        payload.to_str().expect("utf8 tmp"),
    ])
    .env("XDG_STATE_HOME", state)
    .env("LOCALAPPDATA", state)
    .env("ALL_PROXY", "http://127.0.0.1:9")
    .env("HTTPS_PROXY", "http://127.0.0.1:9")
    .env("HF_TOKEN", ENV_TOKEN)
    .env_remove("all_proxy")
    .env_remove("NO_PROXY")
    .env_remove("no_proxy")
    .env_remove("TEPOCHCALLI_LOG")
    .env_remove("RUST_LOG")
    .stdin(Stdio::null());
    if let Some(value) = tepochcalli_log {
        cmd.env("TEPOCHCALLI_LOG", value);
    }
    if let Some(value) = rust_log {
        cmd.env("RUST_LOG", value);
    }
    cmd.output().expect("spawn binary")
}

/// Gap 1: el token del env y los canarios `hf_` que sí entran por otras
/// costuras no llegan a NINGÚN `.log` del state dir.
#[cfg(unix)]
#[test]
fn el_token_del_env_y_los_canarios_hf_no_llegan_a_ningun_log_del_state_dir() {
    let state = tempfile::tempdir().expect("state fixture");

    // --- Corrida 1: install con `HF_TOKEN` en el env (I4 cae) -------------
    // Nota: en `--non-interactive` el `Ui` es `HeadlessUi`, cuyo
    // `run_stages` por defecto del puerto NO emite trail (la pantalla de
    // hitos es solo TTY); el `run-<pid>.log` de S7 nace igual al arrancar
    // y aquí se le asiente la aserción de ausencia sobre el fallo real.
    let vault = tempfile::tempdir().expect("vault fixture");
    let payload = tempfile::tempdir().expect("payload fixture");
    let install = install_dead_proxy(state.path(), payload.path(), vault.path(), None, None);
    assert_eq!(
        install.status.code(),
        Some(20),
        "I4 debe fallar contra el proxy muerto:\n{}",
        stderr_text(&install)
    );
    let panel = stderr_text(&install);
    assert!(
        panel.contains("install failed (I4)"),
        "el panel de fallo sale en stderr:\n{panel}"
    );
    assert!(
        !panel.contains(ENV_TOKEN),
        "el token del env ni siquiera se lee:\n{panel}"
    );
    assert!(
        !logs_under(state.path()).is_empty(),
        "el install estrena su run-<pid>.log"
    );

    let logs = logs_under(state.path());

    // Ningún .log del state dir contiene el patrón literal.
    for (path, text) in read_all(&logs) {
        for needle in [ENV_TOKEN, CONFIG_KEY] {
            assert!(
                !text.contains(needle),
                "fuga de {needle} en {}:\n{text}",
                path.display()
            );
        }
        assert!(
            !text.contains("hf_"),
            "gate `hf_` roto en {}:\n{text}",
            path.display()
        );
        assert!(
            !text.contains("sk-"),
            "gate `sk-` roto en {}:\n{text}",
            path.display()
        );
    }
}

/// Canario del fallback sin subscriber.
const FALLBACK_TOKEN: &str = "hf_fallbackLeak9Qz4Tb7Rm1Xw5Kp2";
const FALLBACK_CHILD: &str = "TEPOCHCALLI_LOG_FALLBACK_CHILD";
const FALLBACK_FILTER: &str = "fallback_sin_subscriber_redacta_el_hf_del_hijo";

/// P1: con `init_logging` fallido (`XDG_STATE_HOME` apunta a un fichero, así
/// que `<base>/tepochcalli` no se puede crear) el fallback de pantalla pinta
/// la línea por `scrub_now`: el `hf_` sale `[redacted]`. El hijo es el propio
/// binario de tests (sin TTY, `ActiveOutput` sin barra).
#[test]
fn fallback_sin_subscriber_redacta_el_hf_del_hijo() {
    if std::env::var_os(FALLBACK_CHILD).is_some() {
        use tepochcalli::ports::{
            current_live_output, emit_milestone, emit_progress, ProgressSpec, Ui,
        };

        let guard = tepochcalli::adapters::logging::init_logging();
        assert!(guard.is_none(), "el state dir no escribible no inicializa");
        assert!(
            !tepochcalli::adapters::logging::logging_active(),
            "sin subscriber activo"
        );
        let spec = ProgressSpec {
            title: "fallback".to_string(),
            steps: 1,
            eta: None,
            stage: None,
            header: None,
            banner: "",
        };
        tepochcalli::adapters::TtyUi.run_stages(
            &spec,
            &tepochcalli::domain::CancelToken::new(),
            &mut |_progress| {
                let live = current_live_output().expect("run_stages publica salida viva");
                live.log(&format!("child log {FALLBACK_TOKEN}"));
                live.milestone(&format!("child milestone {FALLBACK_TOKEN}"), Duration::ZERO);
                // Después del hito: `milestone` limpia la línea viva y el
                // observador solo la pinta si queda puesta al cerrar.
                live.progress(&format!("child tqdm {FALLBACK_TOKEN} 43%"));
            },
        );
        emit_progress(&format!("emit progress {FALLBACK_TOKEN}"));
        emit_milestone(&format!("emit milestone {FALLBACK_TOKEN}"), Duration::ZERO);
        return;
    }

    let state = tempfile::tempdir().expect("state fixture");
    let blocker = state.path().join("blocker");
    std::fs::write(&blocker, b"file, not a directory").expect("blocker fixture");
    let out = std::process::Command::new(std::env::current_exe().expect("test binary"))
        .args([FALLBACK_FILTER, "--exact", "--nocapture"])
        .env(FALLBACK_CHILD, "1")
        .env("XDG_STATE_HOME", &blocker)
        .env("LOCALAPPDATA", &blocker)
        .env_remove("TEPOCHCALLI_LOG")
        .env_remove("RUST_LOG")
        .stdin(Stdio::null())
        .output()
        .expect("spawn child test");

    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "el hijo de tests falló:\n{stderr}");
    assert!(
        stderr.contains("[redacted]"),
        "el fallback pasó por el redactor:\n{stderr}"
    );
    assert!(
        !stderr.contains(FALLBACK_TOKEN) && !stderr.contains("hf_"),
        "el `hf_` no sale literal:\n{stderr}"
    );
}

/// (a) `TEPOCHCALLI_LOG=debug` gana a `RUST_LOG=error`: el trail real del
/// binario sí lleva líneas DEBUG (los intentos HTTP de ureq vía el puente
/// `log`→`tracing`).
#[test]
fn precedencia_de_nivel_tepochcalli_log_debug_vence_a_rust_log() {
    let state = tempfile::tempdir().expect("state fixture");
    let vault = tempfile::tempdir().expect("vault fixture");
    let payload = tempfile::tempdir().expect("payload fixture");
    let out = install_dead_proxy(
        state.path(),
        payload.path(),
        vault.path(),
        Some("debug"),
        Some("error"),
    );
    assert_eq!(
        out.status.code(),
        Some(20),
        "I4 debe fallar contra el proxy muerto:\n{}",
        stderr_text(&out)
    );
    let trail = stderr_text(&out);
    assert!(
        trail.contains(DEBUG_LINE),
        "TEPOCHCALLI_LOG=debug abre el nivel en el trail:\n{trail}"
    );
    assert!(!logs_under(state.path()).is_empty(), "run-<pid>.log");
}

/// (b) `TEPOCHCALLI_LOG=error` gana a `RUST_LOG=debug`: ni el trail ni el
/// archivo llevan líneas DEBUG (el archivo sí se escribió — hitos directos).
#[test]
fn precedencia_de_nivel_tepochcalli_log_error_vence_a_rust_log() {
    let state = tempfile::tempdir().expect("state fixture");
    let vault = tempfile::tempdir().expect("vault fixture");
    let payload = tempfile::tempdir().expect("payload fixture");
    let out = install_dead_proxy(
        state.path(),
        payload.path(),
        vault.path(),
        Some("error"),
        Some("debug"),
    );
    assert_eq!(
        out.status.code(),
        Some(20),
        "I4 debe fallar contra el proxy muerto:\n{}",
        stderr_text(&out)
    );
    let trail = stderr_text(&out);
    assert!(
        !trail.contains(DEBUG_LINE),
        "TEPOCHCALLI_LOG=error gana a RUST_LOG=debug en el trail:\n{trail}"
    );
    let logs = logs_under(state.path());
    assert!(!logs.is_empty(), "el install estrena su run-<pid>.log");
    for (path, text) in read_all(&logs) {
        assert!(
            text.contains("install start"),
            "el archivo sí se escribió: {}\n{text}",
            path.display()
        );
        assert!(
            !text.contains(DEBUG_LINE),
            "TEPOCHCALLI_LOG=error gana en el archivo {}: {text}",
            path.display()
        );
    }
}

/// (c) Sin `TEPOCHCALLI_LOG`, `RUST_LOG=debug` sí manda: la segunda regla de
/// la precedencia se ve en el trail real, no solo en la función pura.
#[test]
fn precedencia_de_nivel_rust_log_abre_el_nivel_sin_tepochcalli_log() {
    let state = tempfile::tempdir().expect("state fixture");
    let vault = tempfile::tempdir().expect("vault fixture");
    let payload = tempfile::tempdir().expect("payload fixture");
    let out = install_dead_proxy(
        state.path(),
        payload.path(),
        vault.path(),
        None,
        Some("debug"),
    );
    assert_eq!(
        out.status.code(),
        Some(20),
        "I4 debe fallar contra el proxy muerto:\n{}",
        stderr_text(&out)
    );
    let trail = stderr_text(&out);
    assert!(
        trail.contains(DEBUG_LINE),
        "RUST_LOG=debug abre el nivel cuando no hay TEPochcalli:\n{trail}"
    );
    assert!(!logs_under(state.path()).is_empty(), "run-<pid>.log");
}

/// (d) Sin ninguna variable el default beta (`tepochcalli=debug`) está
/// SCOPED: el trail y el archivo llevan los hitos, pero nada DEBUG ajeno al
/// crate — el comentario de `default_level_name` medido en un proceso real.
#[test]
fn precedencia_de_nivel_sin_variables_el_default_beta_es_cerrado() {
    let state = tempfile::tempdir().expect("state fixture");
    let vault = tempfile::tempdir().expect("vault fixture");
    let payload = tempfile::tempdir().expect("payload fixture");
    let out = install_dead_proxy(state.path(), payload.path(), vault.path(), None, None);
    assert_eq!(
        out.status.code(),
        Some(20),
        "I4 debe fallar contra el proxy muerto:\n{}",
        stderr_text(&out)
    );
    let trail = stderr_text(&out);
    assert!(
        !trail.contains(DEBUG_LINE),
        "el default beta con scope no deja pasar DEBUG ajeno:\n{trail}"
    );
    let logs = logs_under(state.path());
    assert!(!logs.is_empty(), "el install estrena su run-<pid>.log");
    for (path, text) in read_all(&logs) {
        assert!(
            text.contains("install start"),
            "el archivo sí se escribió: {}\n{text}",
            path.display()
        );
        assert!(
            !text.contains(DEBUG_LINE),
            "el archivo tampoco lleva DEBUG ajeno {}: {text}",
            path.display()
        );
    }
}
