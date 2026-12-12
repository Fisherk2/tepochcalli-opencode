//! C4 · alcances de cancelación (R-offline-2): prompt ⇒ 41 inmediato sin
//! compensar; fase que escribe/descarga ⇒ token compartido + `kill_group` +
//! compensación; V-18 avisa y permite salida forzada con un segundo SIGINT.
//!
//! `int_` sin proceso hijo: la composición se fija sobre el código fuente y la
//! decisión de compensar se ejerce sobre el token real. Las señales reales
//! (`kill -INT`) y la comprobación `ps` viven en la demo PTY documentada.

// `common` es módulo compartido: este target no toca la mayoría de fakes.
mod common;

use common::{backup_dirs, CancellingUi, FakeHttp, FakePayload, FakeProc, LogSink, TapUi, UiEvent};
use tepochcalli::application::maintenance::run_uninstall_with_cancel;
use tepochcalli::application::{ensure_vault_dir, rollback_install, InstallSnapshot};
use tepochcalli::domain::{CancelToken, Stage, WizardError};
use tepochcalli::{is_phase_done, mark_phase_done};
use tepochcalli::{run_update, UpdateDeps};

/// Fuente del composition root: las costuras de salida no son llamables desde
/// un target de integración (mismo patrón que `int_cancel_compartido.rs`).
#[cfg(unix)]
const INSTALL_SRC: &str = include_str!("../src/cli/install.rs");
#[cfg(unix)]
const LIFECYCLE_SRC: &str = include_str!("../src/cli/install_lifecycle.rs");
#[cfg(unix)]
const HOME_SRC: &str = include_str!("../src/cli/home.rs");
#[cfg(unix)]
const PHASES_SRC: &str = include_str!("../src/cli/install_phases.rs");

#[cfg(unix)]
fn between<'a>(text: &'a str, start: &str, end: &str) -> &'a str {
    let from = text
        .find(start)
        .unwrap_or_else(|| panic!("sin inicio {start:?}"));
    let tail = &text[from..];
    let to = tail[start.len()..]
        .find(end)
        .unwrap_or_else(|| panic!("sin fin {end:?}"));
    &tail[..start.len() + to + end.len()]
}

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().expect("tempdir para la cancelación")
}

/// Payload que materializa parte del staging y cancela después: el caso
/// «cancelé a mitad». Nada se publica porque la publicación va después de la
/// validación (ADR-022).
struct CancelDuringStage {
    src: std::path::PathBuf,
}

impl tepochcalli::ports::PayloadSource for CancelDuringStage {
    fn materialize_report(
        &self,
        dest: &std::path::Path,
    ) -> Result<tepochcalli::ports::MergeReport, WizardError> {
        tepochcalli::ports::PayloadSource::materialize_report(&FakePayload::new(&self.src), dest)
    }

    fn stage_scopes(
        &self,
        dest: &std::path::Path,
        _scopes: &[&str],
        _excludes: &[&str],
        cancel: Option<&CancelToken>,
    ) -> Result<(), WizardError> {
        std::fs::create_dir_all(dest.join(".opencode")).map_err(|_| WizardError::DiskFull)?;
        std::fs::write(dest.join(".opencode/staged.md"), b"staged\n")
            .map_err(|_| WizardError::DiskFull)?;
        cancel.expect("run_update pasa token").cancel();
        Err(WizardError::UserAborted)
    }
}

/// Deps inertes: la cancelación dispara antes de U4/U5, así que los
/// runners nunca se usan (un script agotado sería un bug del test).
fn inert_deps<'a>(proc: &'a FakeProc, http: &'a FakeHttp) -> UpdateDeps<'a> {
    UpdateDeps {
        proc,
        http,
        host: common::no_gpu_host(),
        non_interactive: true,
    }
}

#[test]
fn update_cancelado_antes_de_escribir_deja_el_vault_intacto() {
    let payload = tmp();
    let vault = tmp();
    std::fs::write(payload.path().join("AGENTS.md"), "nuevo\n").expect("fixture payload");
    std::fs::write(vault.path().join("AGENTS.md"), "mío\n").expect("fixture vault");
    let proc = FakeProc::scripted([]);
    let http = FakeHttp::new(Default::default());

    let err = run_update(
        &FakePayload::new(payload.path()),
        &CancellingUi::default(),
        vault.path(),
        &inert_deps(&proc, &http),
    )
    .expect_err("un update cancelado debe abortar tipado");

    assert!(matches!(err, WizardError::UserAborted), "got: {err:?}");
    assert_eq!(
        std::fs::read_to_string(vault.path().join("AGENTS.md")).expect("leer AGENTS.md"),
        "mío\n",
        "un update cancelado no pisa nada"
    );
    assert!(
        !vault.path().join("AGENTS.md.bak").exists(),
        "sin escritura no hay backup"
    );
    assert!(
        !vault.path().join(tepochcalli::STAGING_DIR).exists(),
        "cancelar descarta el staging"
    );
}

#[test]
fn update_cancelado_tras_una_escritura_no_publica_nada() {
    let payload = tmp();
    let vault = tmp();
    std::fs::write(payload.path().join("AGENTS.md"), "nuevo\n").expect("fixture payload");
    std::fs::write(vault.path().join("AGENTS.md"), "mío\n").expect("fixture vault");

    let proc = FakeProc::scripted([]);
    let http = FakeHttp::new(Default::default());
    let err = run_update(
        &CancelDuringStage {
            src: payload.path().to_path_buf(),
        },
        &CancellingUi::default(),
        vault.path(),
        &inert_deps(&proc, &http),
    )
    .expect_err("un update cancelado a mitad debe abortar tipado");

    assert!(matches!(err, WizardError::UserAborted), "got: {err:?}");
    assert_eq!(
        std::fs::read_to_string(vault.path().join("AGENTS.md")).expect("leer AGENTS.md"),
        "mío\n",
        "lo staged nunca se publica: el destino queda como estaba"
    );
    assert!(
        !vault.path().join("AGENTS.md.bak").exists(),
        "el staging no crea backups"
    );
    assert!(
        !vault.path().join(tepochcalli::STAGING_DIR).exists(),
        "el staging se borra al abortar"
    );
}

/// P1: el `.gitignore` se asegura ANTES de copiar la `api_key`; un Update
/// cancelado entre U1 y U3 deja el backup y ya ignorado.
#[test]
fn update_cancelado_entre_u1_y_u3_ignora_el_backup_con_api_key() {
    let payload = tmp();
    let vault = tmp();
    std::fs::write(payload.path().join("AGENTS.md"), "nuevo\n").expect("fixture payload");
    let runtime = vault.path().join(".tepochcalli");
    std::fs::create_dir_all(&runtime).expect("runtime fixture");
    std::fs::write(
        runtime.join("tepochcalli.toml"),
        "[embedding]\nprovider = \"litellm\"\napi_key = \"sk-no-viaja\"\n",
    )
    .expect("config con clave");
    std::fs::write(vault.path().join(".gitignore"), "propio/\n").expect("gitignore propio");

    let proc = FakeProc::scripted([]);
    let http = FakeHttp::new(Default::default());
    let err = run_update(
        &CancelDuringStage {
            src: payload.path().to_path_buf(),
        },
        &CancellingUi::default(),
        vault.path(),
        &inert_deps(&proc, &http),
    )
    .expect_err("un update cancelado a mitad debe abortar tipado");

    assert!(matches!(err, WizardError::UserAborted), "got: {err:?}");
    let backups = backup_dirs(vault.path());
    assert_eq!(backups.len(), 1, "U1 copió el TOML al backup: {backups:?}");
    assert!(
        backups[0].join("tepochcalli.toml").is_file(),
        "el backup existe aunque el Update se cancele"
    );
    let ignore = std::fs::read_to_string(vault.path().join(".gitignore")).expect("gitignore");
    for line in [".tepochcalli-staging*/", ".tepochcalli-backup-*/"] {
        assert!(
            ignore.lines().any(|owned| owned.trim() == line),
            "`{line}` se asegura antes del backup, got:\n{ignore}"
        );
    }
    assert!(ignore.contains("propio/"), "lo del usuario se conserva");
}

/// R: cancelar antes de mover conserva los scopes (R2–R4 intactos) y no
/// deja staging. Sin backup que nombrar: el remove no respalda nada.
#[test]
fn uninstall_cancelado_antes_de_mover_conserva_los_scopes_r() {
    assert_eq!(Stage::R2.ui_label(), "Removing harness files…");
    assert_eq!(Stage::R3.ui_label(), "Removing embedding models…");
    assert_eq!(Stage::R4.ui_label(), "Removing runtime files…");
    let vault = tmp();
    std::fs::create_dir_all(vault.path().join(".opencode")).expect("scope .opencode");
    std::fs::write(vault.path().join(".opencode/x.md"), "x\n").expect("fichero .opencode");
    let runtime = vault.path().join(".tepochcalli");
    std::fs::create_dir_all(runtime.join("models/slug@abc123")).expect("MODEL_DIR");
    std::fs::write(
        runtime.join("tepochcalli.toml"),
        "[embedding]\nprovider = \"none\"\n",
    )
    .expect("config del runtime");
    std::fs::write(vault.path().join("opencode.json"), "{}\n").expect("opencode.json");
    std::fs::write(vault.path().join("nota.md"), "# mía\n").expect("nota del usuario");

    let err =
        run_uninstall_with_cancel(&CancellingUi::default(), vault.path(), &CancelToken::new())
            .expect_err("un remove cancelado debe abortar tipado");

    assert!(matches!(err, WizardError::UserAborted), "got: {err:?}");
    for scope in [".opencode", ".tepochcalli", "opencode.json"] {
        assert!(
            vault.path().join(scope).exists(),
            "{scope} debe seguir presente"
        );
    }
    assert!(
        vault
            .path()
            .join(".tepochcalli/models/slug@abc123")
            .exists(),
        "R3 no se tocó: MODEL_DIR intacto"
    );
    assert_eq!(
        std::fs::read_to_string(vault.path().join("nota.md")).expect("leer nota"),
        "# mía\n"
    );
    let leftovers = std::fs::read_dir(vault.path())
        .expect("leer vault")
        .filter_map(Result::ok)
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name == tepochcalli::STAGING_DIR
                || name
                    .strip_prefix(tepochcalli::STAGING_DIR)
                    .is_some_and(|rest| rest.starts_with('-'))
        })
        .count();
    assert_eq!(leftovers, 0, "cancelar antes de mover no deja staging");
}

/// R: cancelar con un staging pendiente lo deja intacto (no se borra a
/// medias): la siguiente corrida lo termina con «Finish removal» (R3–R4).
#[test]
fn remove_cancelado_con_staging_pendiente_lo_deja_intacto() {
    let vault = tmp();
    std::fs::create_dir_all(vault.path().join(".opencode")).expect("scope .opencode");
    let runtime = vault.path().join(".tepochcalli");
    std::fs::create_dir_all(runtime.join("models/slug@abc123")).expect("MODEL_DIR");
    std::fs::write(
        runtime.join("tepochcalli.toml"),
        "[embedding]\nprovider = \"none\"\n",
    )
    .expect("config del runtime");
    std::fs::write(vault.path().join("opencode.json"), "{}\n").expect("opencode.json");
    // Estado parcial de un SIGINT en R3: R2 movido, `models/` en staging.
    let staging = vault.path().join(tepochcalli::STAGING_DIR);
    std::fs::create_dir(&staging).expect("staging pendiente");
    for scope in [".opencode", "opencode.json"] {
        std::fs::rename(vault.path().join(scope), staging.join(scope)).expect("mueve R2");
    }
    std::fs::rename(runtime.join("models"), staging.join("models")).expect("mueve R3");

    let cancel = CancelToken::new();
    cancel.cancel();
    let err = run_uninstall_with_cancel(&CancellingUi::default(), vault.path(), &cancel)
        .expect_err("un remove cancelado debe abortar tipado");
    assert!(matches!(err, WizardError::UserAborted), "got: {err:?}");
    for staged in [".opencode", "opencode.json", "models"] {
        assert!(
            staging.join(staged).exists(),
            "el staging pendiente no se toca: {staged}"
        );
    }
    assert!(
        runtime.exists(),
        "el resto del runtime sigue en el vault para la reanudación"
    );
}

/// V-18 del remove: ningún texto promete restore (no existe backup) y el
/// remove lista lo borrado conservando lo del usuario. La corrida limpia
/// no anuncia reanudación: solo aparece tras una interrupción.
#[test]
fn remove_texts_never_promise_a_restore() {
    let vault = tmp();
    std::fs::create_dir_all(vault.path().join(".opencode")).expect("scope .opencode");
    let runtime = vault.path().join(".tepochcalli");
    std::fs::create_dir_all(runtime.join("models/slug@abc123")).expect("MODEL_DIR");
    std::fs::write(
        runtime.join("tepochcalli.toml"),
        "[embedding]\nprovider = \"none\"\n",
    )
    .expect("config del runtime");
    std::fs::write(vault.path().join("opencode.json"), "{}\n").expect("opencode.json");
    std::fs::create_dir_all(vault.path().join("00-resources")).expect("recursos");
    std::fs::write(vault.path().join("00-resources/nota.md"), "# mía\n").expect("nota del usuario");
    std::fs::write(vault.path().join("AGENTS.md"), "# AGENTS\n").expect("AGENTS");

    let ui = TapUi::new(vec![], vec![]);
    let sink = LogSink::install();
    let report = tepochcalli::run_uninstall(&ui, vault.path()).expect("el remove triunfa");
    LogSink::uninstall();
    assert!(report.removed);

    // Corrector 2026-12-10: sin paneles previos/de cierre, el texto visible
    // de la corrida es el log (scan R1) más los paneles que queden.
    let panels: String = ui
        .events()
        .iter()
        .filter_map(|event| match event {
            UiEvent::Panel { title, body } => Some(format!("{title}\n{body}")),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n");
    let text = format!("{panels}\n{}", sink.text());
    assert!(
        !text.to_lowercase().contains("restor"),
        "V-18 no promete restore en ninguna forma, got:\n{text}"
    );
    for line in text.lines().filter(|line| line.contains("backup")) {
        assert!(
            line.contains("no backup"),
            "«backup» solo aparece para negar que exista, got: {line:?}"
        );
    }
    assert!(
        !text.contains("Finish removal"),
        "la corrida limpia no reanuda nada, got:\n{text}"
    );
    // El scan R1 va por log (este fixture no trae snapshot pineado:
    // el listado sale vacío y lo borrado se verifica en disco).
    assert!(
        text.contains("Installed model snapshots:"),
        "el scan R1 se anunció por log, got:\n{text}"
    );
    for gone in [".opencode", "opencode.json"] {
        assert!(
            !vault.path().join(gone).exists(),
            "{gone} borrado del vault"
        );
    }
    assert!(!runtime.exists(), "el runtime se borró");
    assert!(
        vault.path().join("AGENTS.md").is_file()
            && vault.path().join("00-resources/nota.md").is_file(),
        "lo del usuario queda intacto"
    );
}

/// C4 · alcance prompt: un `UserAborted` SIN token disparado proviene de
/// `dialoguer`; con el snapshot sin escrituras de fase sale 41 sin compensar.
/// El guard del prompt se retira antes de que exista el alcance de fase, y el
/// 41 inmediato precede a cualquier fase.
#[cfg(unix)]
#[test]
fn cancel_en_prompt_sale_41_sin_rollback() {
    let prompt = CancelToken::new();
    let abort = WizardError::UserAborted.exit_code();
    assert_eq!(abort, 41, "el contrato fija la salida 41");
    assert!(
        !prompt.should_compensate(abort, false),
        "un 41 de prompt sin token ni escrituras: no compensa"
    );
    assert!(
        prompt.should_compensate(WizardError::PhaseFailed.exit_code(), false),
        "los fallos de fase sí compensan"
    );

    let root = between(
        INSTALL_SRC,
        "pub(crate) fn run_install(",
        "fn prepare_install(",
    );
    assert!(
        root.contains("SigintGuard::new(&prompt)"),
        "el SIGINT del prompt se traduce a su propio token: {root}"
    );
    assert!(
        root.contains("drop(prompt_guard)"),
        "el guard del prompt muere antes de las fases: {root}"
    );
    let early = root
        .find("return WizardError::UserAborted.exit_code()")
        .expect("el prompt cancelado sale 41 de inmediato");
    let phases = root
        .find("run_phases_and_rollback(")
        .expect("las fases viven en otro alcance");
    assert!(
        early < phases,
        "el 41 del prompt precede a cualquier fase: {root}"
    );

    // V-05 es la confirmación «¿Deseas …?» del paso `VStep::Confirm`, ANTES de
    // despachar: un aborto ahí es 41 y no se ejecuta ninguna fase.
    let consent = HOME_SRC
        .find("VStep::Confirm =>")
        .expect("V-05 existe como paso del grafo");
    let end = HOME_SRC
        .find("/// Dispatch de la orden")
        .expect("fin del grafo");
    let v05 = &HOME_SRC[consent..end];
    assert!(
        v05.contains("v05_screen(action, &view, download_line.as_deref())")
            && v05.contains("confirm_action(")
            && v05.contains("report_cancel("),
        "un aborto en V-05 se mapea a 41 sin tocar nada: {v05}"
    );

    // V-14/V-11/V-12 se pintan en el alcance prompt, ANTES del primer write;
    // dentro de `run_stages` solo queda el camino headless (sin pantalla).
    let planned = INSTALL_SRC
        .find("plan_embedder_interactively(")
        .expect("V-14/V-11 en prepare_install");
    let snapshot = INSTALL_SRC
        .find("capture_and_ensure(")
        .expect("primera huella del vault");
    assert!(
        planned < snapshot,
        "la selección de embedder precede a cualquier escritura"
    );
    let guarded = PHASES_SRC
        .find("!has_preselected()")
        .expect("la barra no repite la pregunta del menú");
    let f3 = PHASES_SRC
        .find("run_phases_stages(")
        .expect("el inicio de I1");
    assert!(
        guarded < f3,
        "el buzón ya respondido no se vuelve a preguntar bajo la barra"
    );
}

/// Regresión (revisor 2026-12-02): Ctrl+C tardío en `install` directo, justo
/// tras el preámbulo, no puede dejar marcadores — el preámbulo ya no marca
/// nada (las marcas viven en I1–I5) y un `--resume` posterior no toma nada
/// por hecho.
#[cfg(unix)]
#[test]
fn el_preambulo_no_marca_etapas() {
    let prepare = between(INSTALL_SRC, "fn prepare_install(", "fn install_ui(");
    assert!(
        !prepare.contains("mark_phase_done("),
        "el preámbulo no marca etapas: {prepare}"
    );
    let phase = between(
        LIFECYCLE_SRC,
        "fn run_phases_and_rollback(",
        "fn announce_rollback(",
    );
    assert!(
        !phase.contains("mark_phase_done("),
        "el preámbulo no marca: los marcadores viven en I1–I5: {phase}"
    );

    // Sin marcas ni artefactos no hay evidencia de escritura: 41 sin rollback.
    let dir = tmp();
    let vault = dir.path().join("vault");
    let snapshot = InstallSnapshot::capture(&vault).expect("snapshot del vault fixture");
    ensure_vault_dir(&vault).expect("vault nuevo");
    assert!(
        !snapshot.wrote_phases(&vault),
        "el preámbulo no deja escrituras de etapa"
    );
    let report = rollback_install(&vault, &snapshot);
    assert_eq!(report.leftovers, Vec::<String>::new(), "{report:?}");
}

/// C4 · V-18 (decisión del dueño 2026-12-02): el aviso se imprime ANTES de
/// compensar y la compensación SÍ admite salida forzada. No hay guard
/// sumidero: un segundo SIGINT llega al manejador por omisión del proceso.
/// I-3 se mantiene; no se promete «sin restos» en la salida forzada.
#[cfg(unix)]
#[test]
fn rollback_permite_salida_forzada_tras_el_aviso() {
    let phase = CancelToken::new();
    // SAFETY del alcance: esto modela el SIGINT que `SigintGuard` tradujo al
    // token de fase (la señal real se dispara en la demo PTY).
    phase.cancel();
    assert!(
        phase.should_compensate(WizardError::UserAborted.exit_code(), false),
        "un SIGINT en fase sí compensa"
    );

    let runner = between(
        LIFECYCLE_SRC,
        "fn run_phases_and_rollback(",
        "fn announce_rollback(",
    );
    let dropped = runner
        .find("drop(sigint)")
        .expect("el guard de fase se retira antes de compensar");
    let forced = runner
        .find("allow_forced_exit(stderr)")
        .expect("signal-hook descarta SIGINT sin acción: hay que restaurar el default");
    let notice = runner
        .find("cancel_notice(")
        .expect("el aviso precede a la compensación");
    let rollback = runner
        .find("rollback_install(")
        .expect("la compensación empieza después del aviso");
    assert!(
        dropped < forced && forced < notice && notice < rollback,
        "V-18: sin guard, default restaurado, aviso y compensación: {runner}"
    );
    assert!(
        !runner.contains("SigintGuard::new(&sink)") && !runner.contains("sink"),
        "la segunda señal NO se absorbe; permite salida forzada: {runner}"
    );
    assert!(runner.contains("code == 0"), "I-3 sigue vigente: {runner}");

    let forced_fn = between(LIFECYCLE_SRC, "fn allow_forced_exit(", "\n}\n");
    assert!(
        forced_fn.contains("register_conditional_shutdown"),
        "la segunda señal termina el proceso, no se absorbe: {forced_fn}"
    );
    assert!(
        !forced_fn.contains("let _ = signal_hook") && forced_fn.contains("is_err()"),
        "un fallo de registro no puede ser silencioso: {forced_fn}"
    );
    let notice_fn = between(LIFECYCLE_SRC, "fn cancel_notice(", "\n}\n");
    assert!(
        notice_fn.contains("do not close the terminal during compensation (V-18)"),
        "el aviso disuade de interrumpir, pero no lo impide: {notice_fn}"
    );
    let announce = between(LIFECYCLE_SRC, "fn announce_rollback(", "\n}\n");
    assert!(
        !announce.contains("do not close the terminal"),
        "el aviso va antes, no se reimprime después: {announce}"
    );
}

/// C4 · la compensación COMPLETADA mide y publica `elapsed_ms`, conserva
/// `verify()` y aguanta el techo de 15 s medido (mediana beta.5 = 15,0 s; no
/// se asume <5 s). El token disparado NO corta la compensación completada:
/// el módulo de borrado usa su propio token. La salida forzada de V-18 no
/// promete «sin restos».
#[cfg(unix)]
#[test]
fn rollback_tiempo_paralelo_conserva_verify_y_registra_elapsed_ms() {
    use std::time::{Duration, Instant};

    const MESSAGE: &str = "reverted after cancel — inspect";

    let dir = tmp();
    let vault = dir.path().join("vault");
    let snapshot = InstallSnapshot::capture(&vault).expect("snapshot del vault fixture"); // vault inexistente
    ensure_vault_dir(&vault).expect("vault nuevo");

    let runtime = vault.join(".tepochcalli");
    for scope in ["venv", "db", "models", "bin", "config"] {
        let root = runtime.join(scope);
        std::fs::create_dir_all(&root).expect("scope del runtime");
        for index in 0..2_000 {
            std::fs::write(root.join(format!("f{index}.bin")), b"x").expect("fichero sintético");
        }
        let nested = root.join("nested");
        std::fs::create_dir_all(&nested).expect("directorio anidado");
        for index in 0..200 {
            std::fs::write(nested.join(format!("f{index}.bin")), b"x").expect("fichero anidado");
        }
    }
    std::fs::write(runtime.join(".install-state"), b"F1\nF2\nF3\nF4\nF5\nF6\n")
        .expect("marker de fases");
    std::fs::write(vault.join("nota-usuario.md"), "# mía\n".as_bytes()).expect("nota del usuario");

    let cancel = CancelToken::new();
    cancel.cancel();
    assert!(cancel.is_cancelled(), "disparo por cancelación");

    let started = Instant::now();
    let mut progress: Vec<String> = Vec::new();
    let report = tepochcalli::rollback_install_with_progress(&vault, &snapshot, &mut |line| {
        progress.push(line.to_string());
    });
    let wall = started.elapsed();
    eprintln!(
        "rollback_tiempo: elapsed_ms={} wall_ms={} compensado={:?} lineas={}",
        report.elapsed_ms,
        wall.as_millis(),
        report.compensated,
        progress.len()
    );

    // (p) la compensación no queda muda: líneas reales, con la ruta y el total.
    assert!(
        progress
            .iter()
            .any(|line| line.starts_with("rollback: removing .tepochcalli")),
        "el borrado del runtime publica su avance: {progress:?}"
    );
    assert!(
        progress
            .iter()
            .any(|line| line.contains("entries") && line.contains('/')),
        "el avance lleva conteos reales: {progress:?}"
    );

    // (a) `verify()` sigue midiendo lo mismo: cero restos del instalador y la
    // nota escrita durante la corrida declarada como contenido conservado.
    assert_eq!(
        report.leftovers,
        Vec::<String>::new(),
        "verify declara cero restos: {report:?}"
    );
    assert_eq!(
        report.preserved.len(),
        1,
        "verify declara la nota: {report:?}"
    );
    assert!(
        report.preserved[0].contains("user content"),
        "la nota es contenido conservado, no un resto: {report:?}"
    );
    assert!(!runtime.exists(), "el runtime se deshizo por completo");
    assert_eq!(
        std::fs::read(vault.join("nota-usuario.md")).expect("la nota sobrevive"),
        "# mía\n".as_bytes()
    );
    // (b) el tiempo de cierre se mide, se publica y no pasa del techo.
    assert!(
        report.elapsed_ms > 0,
        "el rollback mide su duración: {report:?}"
    );
    assert!(
        wall <= Duration::from_secs(15),
        "rollback ≤15 s medido, tardó {wall:?}"
    );
    let announce = between(LIFECYCLE_SRC, "fn announce_rollback(", "\n}\n");
    let elapsed_at = announce
        .find("install: rollback elapsed_ms=")
        .expect("elapsed_ms se emite en announce_rollback");
    let done_at = announce.find("install: undone:").unwrap_or(announce.len());
    assert!(
        elapsed_at < done_at,
        "elapsed_ms es la PRIMERA línea: {announce}"
    );

    // (c) el aviso solo existe en la rama de cancelación sin versión instalada.
    let guard = "if cancelled && installed_version(vault).is_none() {";
    let guarded = between(announce, guard, "\n    }\n");
    assert!(
        guarded.contains(MESSAGE),
        "el aviso exige cancelación y ausencia de versión: {guarded}"
    );
    assert_eq!(
        announce.matches(MESSAGE).count(),
        1,
        "una sola emisión del aviso, dentro de la guarda"
    );
}

/// P1: Esc tras I1 (V-19 incluida) es un `UserAborted` con el token
/// VIVO (no hubo SIGINT). La decisión no puede depender de dónde vino el 41:
/// hay escrituras de etapa, así que el rollback debe compensar.
#[test]
fn esc_despues_de_i1_compensa_aunque_el_token_este_vivo() {
    const ABORT: u8 = 41;

    let dir = tmp();
    let vault = dir.path().join("vault");
    let snapshot = InstallSnapshot::capture(&vault).expect("snapshot del vault fixture");
    ensure_vault_dir(&vault).expect("vault nuevo");
    for stage in [Stage::I1, Stage::I2, Stage::I3, Stage::I4] {
        mark_phase_done(vault.as_path(), stage);
    }
    std::fs::write(vault.join(".tepochcalli/.install-intent"), b"AGENTS.md\n")
        .expect("intent de I1");
    let esc = CancelToken::new();
    assert!(
        !esc.is_cancelled(),
        "Esc vuelve de dialoguer sin disparar el token"
    );
    let wrote = snapshot.wrote_phases(&vault);
    assert!(wrote, "I1–I4 son escrituras de ESTA corrida");

    assert_eq!(
        WizardError::UserAborted.exit_code(),
        ABORT,
        "la tabla 10-46 no cambia"
    );
    assert!(
        esc.should_compensate(ABORT, wrote),
        "con I1–I4 escritos, el 41 del prompt tiene algo que deshacer"
    );

    // La compensación retira lo que esta corrida escribió (marcadores e
    // intent) y lo declara medido: el vault vuelve al snapshot.
    let report = rollback_install(&vault, &snapshot);
    assert_eq!(report.leftovers, Vec::<String>::new(), "{report:?}");
    for stage in [Stage::I1, Stage::I4] {
        assert!(
            !is_phase_done(vault.as_path(), stage),
            "{stage:?} no puede sobrevivir al rollback"
        );
    }
    assert!(
        !vault.join(".tepochcalli/.install-intent").exists(),
        "el intent de I1 tampoco sobrevive"
    );
}

/// V-05/V-10 intacto: un Esc ANTES de I1 no dejó escrituras de etapa ⇒ 41
/// sin rollback.
#[test]
fn esc_antes_de_i1_sale_41_sin_compensar_y_sin_escrituras() {
    let dir = tmp();
    let vault = dir.path().join("vault");
    let snapshot = InstallSnapshot::capture(&vault).expect("snapshot del vault fixture");
    ensure_vault_dir(&vault).expect("vault nuevo");
    assert!(
        !vault.join(".tepochcalli/.install-intent").exists(),
        "antes de I1 no hay artefacto de payload"
    );
    let esc = CancelToken::new();

    assert!(
        !snapshot.wrote_phases(&vault),
        "el preámbulo no deja escrituras de etapa"
    );
    assert!(
        !esc.should_compensate(WizardError::UserAborted.exit_code(), false),
        "sin escrituras de etapa, el 41 del prompt no compensa"
    );
}

/// El cableado no puede volver a decidir por el código solo: la evidencia de
/// escritura viaja al `should_compensate` desde el snapshot de la corrida.
#[cfg(unix)]
#[test]
fn run_phases_and_rollback_pasa_la_evidencia_de_escritura() {
    let run = between(
        LIFECYCLE_SRC,
        "fn run_phases_and_rollback(",
        "fn announce_rollback(",
    );
    let evidence = run
        .find("wrote_phases(")
        .unwrap_or_else(|| panic!("la evidencia de escritura no se consulta: {run}"));
    let decision = run
        .find("should_compensate(code, wrote)")
        .unwrap_or_else(|| panic!("la decisión no recibe la evidencia: {run}"));
    assert!(
        evidence < decision,
        "la evidencia se mide ANTES de decidir: {run}"
    );
}

/// Fuente del despacho de los comandos (guard por comando).
#[cfg(unix)]
const COMMANDS_SRC: &str = include_str!("../src/cli/commands.rs");

/// Cuerpo de `start` hasta la siguiente función `pub(crate) fn`.
#[cfg(unix)]
fn command_body<'a>(src: &'a str, start: &str) -> &'a str {
    let from = src
        .find(start)
        .unwrap_or_else(|| panic!("sin inicio {start:?}"));
    let tail = &src[from..];
    match tail.find("\npub(crate) fn ") {
        Some(to) => &tail[..to],
        None => tail,
    }
}

/// P1: los CUATRO comandos instalan su `SigintGuard` sobre un token propio y
/// se lo pasan a su operación. El guard del menú (`home`) muere antes del
/// despacho: si sobreviviera absorbería la señal en un token que nadie sondea.
#[cfg(unix)]
#[test]
fn los_cuatro_comandos_instalan_su_propio_sigint_guard() {
    // (comando, operación que debe recibir el token, fragmento del cableado)
    let cases = [
        (
            "run_config_embedder",
            "run_embedder_change(",
            "cancel: cancel.clone()",
        ),
        ("run_reindex_cmd", "run_reindex_with_cancel(", "&cancel)"),
        (
            "run_uninstall_cmd",
            "run_uninstall_with_cancel(",
            "&cancel)",
        ),
        ("run_update_cmd", "run_update_with_cancel(", "&cancel)"),
    ];
    for (command, operation, wiring) in cases {
        let body = command_body(COMMANDS_SRC, &format!("pub(crate) fn {command}("));
        let token = body
            .find("CancelToken::new()")
            .unwrap_or_else(|| panic!("{command}: no crea su token propio: {body}"));
        let guard = body
            .find("SigintGuard::new(&cancel)")
            .unwrap_or_else(|| panic!("{command}: sin SigintGuard sobre su token: {body}"));
        let call = body
            .find(operation)
            .unwrap_or_else(|| panic!("{command}: no llama {operation}: {body}"));
        assert!(
            token < guard && guard < call,
            "{command}: token, guard y operación, en ese orden: {body}"
        );
        let wired = if command == "run_config_embedder" {
            body[guard..].contains(wiring)
        } else {
            body.lines()
                .find(|line| line.contains(operation))
                .is_some_and(|line| line.contains(wiring))
        };
        assert!(wired, "{command}: la operación no recibe el token: {body}");
    }

    let guard = HOME_SRC
        .find("let mut prompt_guard = Some(SigintGuard::new(&prompt));")
        .expect("el menú traduce SIGINT al token del prompt");
    let dropped = HOME_SRC
        .find("drop(prompt_guard.take());")
        .expect("el guard del menú se retira antes de despachar");
    let dispatch = HOME_SRC.find("fn dispatch(").expect("el despacho del menú");
    assert!(
        guard < dropped && dropped < dispatch,
        "el guard del menú muere antes de cada comando: {HOME_SRC}"
    );
}

/// Un borrado que falla durante la compensación nombra la RUTA y el MOTIVO:
/// `.tepochcalli` como fichero hace que `remove_scope` rechace el scope sin
/// tocar permisos (determinista también como root).
#[cfg(unix)]
#[test]
fn un_error_de_borrado_nombra_la_ruta_y_la_causa() {
    let dir = tmp();
    let vault = dir.path().join("vault");
    let snapshot = InstallSnapshot::capture(&vault).expect("snapshot del vault fixture");
    ensure_vault_dir(&vault).expect("vault nuevo");
    std::fs::write(vault.join(".tepochcalli"), b"not-a-directory").expect("runtime fichero");

    let report = rollback_install(&vault, &snapshot);

    let error = report.error.clone().unwrap_or_default();
    assert!(
        error.starts_with(".tepochcalli: "),
        "el error de borrado nombra la ruta: {error:?}"
    );
    assert!(
        error.contains("permission denied"),
        "y el motivo tipado: {error:?}"
    );
}
