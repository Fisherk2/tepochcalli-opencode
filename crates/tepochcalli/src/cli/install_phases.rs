//! I1–I5 with `--resume` skips (marker + artifacts, never a re-download):
//! the sequential stage runner shared by every `install` invocation.
//!
//! Orquestador delgado (S3): la costura compartida (`Step`,
//! `run_phase_step`, `milestone`) y el preámbulo de embedder viven aquí; cada
//! etapa vive en su módulo (`install_tree` = I1, `install_model` = I2/I3,
//! `install_venv_deps` = I4/I5).

use tepochcalli::adapters::{StdCommandRunner, SysHostProbe, UreqHttpClient};
use tepochcalli::application::embedder_menu::{
    has_preselected, preselect_embedder, preselect_model,
};
use tepochcalli::application::failure::log_milestone;
use tepochcalli::application::{read_completed_report, InstallPlan, Phase6Report};
use tepochcalli::domain::{CancelToken, Stage, VaultPath, WizardError};
use tepochcalli::ports::{
    advance_active_stage, set_active_progress, set_active_stage_label, ProgressSpec, Ui,
};

use super::cancel_aware::{CancelAwareHttp, CancelAwareProc};
use super::install::offline_map;
use super::install_model::{run_i2, run_i3};
use super::install_tree::run_i1;
use super::install_venv_deps::{run_i4, run_i5};
use super::report::report_failure;

/// Marker-and-artifact skip for one stage: prints the resume note and
/// returns `true` when the caller may skip. Callers guard with `resume`
/// (`resume && resume_skip(...)`) so the note only prints on a real resume.
pub(crate) fn resume_skip(
    _stderr: &mut dyn std::io::Write,
    path: &VaultPath,
    stage: Stage,
    note: &str,
) -> bool {
    let done = tepochcalli::application::is_phase_done(path.as_path(), stage);
    if done {
        tepochcalli::ports::emit_log(&format!(
            "resume: {} already done, skipping{note}",
            stage.name()
        ));
        log_milestone(&format!("resume: {} already done", stage.name()));
    }
    done
}

/// The `--payload*` triple (local tree, or URL override + sha).
pub(crate) struct PayloadArgs {
    pub dir: Option<String>,
    pub url: Option<String>,
    pub sha: Option<String>,
}

/// The flags that change how every stage runs.
#[derive(Clone)]
pub(crate) struct RunFlags {
    pub(crate) resume: bool,
    pub(crate) offline: bool,
    pub(crate) non_interactive: bool,
    /// `--skip-model`: omit I2 and the I3 embedder branch (degraded install).
    pub(crate) skip_model: bool,
    /// `--model`: el embedder local ya decidido (sin menú ni prompt de ID).
    pub(crate) model: Option<String>,
    /// `--revision`: SHA-40 que fija el pin (opcional con `--model`).
    pub(crate) revision: Option<String>,
    /// `--device`: `cpu`/`cuda`/`cuda:N` (S7, solo con `--model`); sin él el
    /// device sale del TOML vivo.
    pub(crate) device: Option<String>,
}

/// The one failure exit of I1–I5: same panel, stage and vault path; the
/// caller only decides the mapping (some stages are not offline-mapped).
pub(crate) fn phase_failed(ui: &dyn Ui, path: &VaultPath, stage: Stage, err: WizardError) -> u8 {
    // El log ya está abierto: el panel añade su bloque de diagnóstico y la
    // línea de la etapa deja el motivo y el tiempo acumulado antes de él.
    log_milestone(&format!("stage {} failed", stage.name()));
    report_failure(
        ui,
        Some(stage),
        &format!("install: stage {} failed", stage.name()),
        err,
        Some(path.as_path()),
    )
}

/// `phase_failed` con el mapeo offline ya aplicado: una sola forma para los
/// `Step::Failed` de I2/I4/I5 (`offline` ⇒ `NetDownload` es `OfflineNoCache`).
pub(crate) fn stage_failed(
    ui: &dyn Ui,
    path: &VaultPath,
    stage: Stage,
    flags: &RunFlags,
    err: WizardError,
) -> u8 {
    phase_failed(ui, path, stage, offline_map(flags.offline, err))
}

/// Cancelación compartida: aborto tipado en el hito alcanzado, con panel,
/// para que `run_phases_and_rollback` deshaga lo aplicado hasta ahí.
pub(crate) fn cancelled(
    ui: &dyn Ui,
    path: &VaultPath,
    stage: Stage,
    cancel: &CancelToken,
) -> Option<u8> {
    cancel
        .is_cancelled()
        .then(|| phase_failed(ui, path, stage, WizardError::UserAborted))
}

/// Resultado de una etapa corrida bajo la pantalla y el token compartido. La
/// cola (compensar, marcar el hito, mapear offline) queda en el llamador.
pub(crate) enum Step<T> {
    /// El trabajo terminó bien.
    Done(T),
    /// El trabajo falló con el error tipado de la etapa.
    Failed(WizardError),
    /// El token disparó: el panel ya se emitió y este es el código de salida.
    Cancelled(u8),
}

/// Corre el trabajo de una etapa bajo `ui.run_cancellable` y sondea el token
/// compartido en cuanto la pantalla devuelve el control. El título conserva
/// el contrato de las UIs (`I4 (Creating virtual environment…)`).
pub(crate) fn run_phase_step<T>(
    ui: &dyn Ui,
    path: &VaultPath,
    stage: Stage,
    cancel: &CancelToken,
    mut work: impl FnMut() -> Result<T, WizardError>,
) -> Step<T> {
    let mut outcome = None;
    let title = format!(
        "Installing {} ({}) into {}",
        stage.name(),
        stage.ui_label(),
        path.as_path().display()
    );
    ui.run_cancellable(&title, cancel, &mut || outcome = Some(work()));
    // La cancelación gana al error del trabajo (mismo orden que antes).
    if let Some(code) = cancelled(ui, path, stage, cancel) {
        return Step::Cancelled(code);
    }
    match outcome {
        Some(Ok(value)) => Step::Done(value),
        Some(Err(err)) => Step::Failed(err),
        // Una UI que no ejecuta el trabajo sin disparar el token no puede
        // inventar un resultado: fallo interno tipado, como el sentinel previo.
        None => Step::Failed(WizardError::Internal),
    }
}

/// Cierra un `Step`: `Done` pasa por `on_done`, cancelación y fallo ya tienen
/// su salida (código de salida emitido por el panel del llamador). Quita el
/// `Cancelled`/`Failed` repetido en las cinco etapas.
pub(crate) fn finish_step<T>(
    step: Step<T>,
    on_done: impl FnOnce(&T),
    on_failed: impl FnOnce(WizardError) -> u8,
) -> Result<T, u8> {
    match step {
        Step::Done(value) => {
            on_done(&value);
            Ok(value)
        }
        Step::Cancelled(code) => Err(code),
        Step::Failed(err) => Err(on_failed(err)),
    }
}

/// Contexto que comparten todas las etapas: destino, flags y UI. Agrupa los
/// tres argumentos que viajan juntos y deja sitio al trabajo propio de cada
/// etapa en las firmas.
#[derive(Clone, Copy)]
pub(crate) struct StageCtx<'a> {
    pub(crate) path: &'a VaultPath,
    pub(crate) flags: &'a RunFlags,
    pub(crate) ui: &'a dyn Ui,
}

/// Cierra un hito de la barra y sondea el token en el mismo punto: el patrón
/// que comparten las cinco etapas.
pub(crate) fn milestone(
    ui: &dyn Ui,
    path: &VaultPath,
    stage: Stage,
    cancel: &CancelToken,
) -> Result<(), u8> {
    set_active_stage_label(None);
    advance_active_stage();
    log_milestone(&format!("milestone {} done", stage.name()));
    cancelled(ui, path, stage, cancel).map_or(Ok(()), Err)
}

/// Nomenclatura visible de la etapa en curso (`I1 Copying workspace files…`):
/// se fija ANTES del trabajo de la etapa y `milestone()` la limpia al cerrar,
/// para que la barra nombre la etapa durante toda la espera.
fn begin_stage(stage: Stage) {
    set_active_stage_label(Some(&format!("{} {}", stage.name(), stage.ui_label())));
}

/// Checklist degraded (4c-6): una salida 5 deja el RAG sin índice — las
/// órdenes exactas de re-entrada van en stdout (no se pierden entre el ruido
/// de stderr del install).
fn announce_degraded(stdout: &mut dyn std::io::Write, provider: &str) {
    if provider != "none" {
        return;
    }
    let _ = writeln!(
        stdout,
        "\n== RAG degraded: no embedder (route 5) ==\n\
         The index was not built. Re-enter:\n  \
         1) uvx tepochcalli config embedder --confirm\n  \
         2) run `index_refresh()` from the harness\n"
    );
}

/// V-5 contracción: en pipe una sola línea (count + muestra), en tty el detalle.
fn announce_skipped(_stderr: &mut dyn std::io::Write, skipped: &[std::path::PathBuf]) {
    use std::io::IsTerminal;

    if skipped.is_empty() {
        return;
    }
    if std::io::stderr().is_terminal() {
        for already in skipped {
            tepochcalli::ports::emit_log(&format!(
                "warning: already present (unchanged): {}",
                already.display()
            ));
        }
    } else {
        let head = skipped
            .iter()
            .take(5)
            .map(|p| {
                p.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect::<Vec<_>>()
            .join(", ");
        tepochcalli::ports::emit_log(&format!(
            "warning: {} files were already present (unchanged): {}…",
            skipped.len(),
            head
        ));
    }
}

/// I1–I5 with `--resume` skips (marker + artifacts, never a re-download).
/// Una sola barra de cinco hitos envuelve todas las etapas; `run_cancellable`
/// sigue siendo la costura de cada etapa y recibe el token compartido.
pub(crate) fn run_phases(
    path: &VaultPath,
    payload: &PayloadArgs,
    flags: RunFlags,
    ui: &dyn Ui,
    stdout: &mut dyn std::io::Write,
    stderr: &mut dyn std::io::Write,
    cancel: &CancelToken,
) -> u8 {
    // El token viene del composition root: lo comparten la barra, el SIGINT
    // y los gates. Cancelar desde la pantalla detiene la descarga.
    let spec = install_progress_spec(
        format!("Installing into {}", path.as_path().display()),
        path.as_path(),
    );
    let mut result = None;
    ui.run_stages(&spec, cancel, &mut |progress| {
        set_active_progress(Some(progress));
        // V-14/V-11/V-12 ya se pintaron FUERA de la barra (CLI/home o
        // `prepare_install`) y su respuesta está en el buzón: no se toca.
        // Aquí solo queda el camino headless, sin pantalla ni V-05. Con
        // `--resume` y las etapas de embedder ya resueltas no se consume la
        // cola de respuestas (el plan vive en la config).
        let stages_cached = flags.resume
            && tepochcalli::application::is_phase_done(path.as_path(), Stage::I2)
            && tepochcalli::application::is_phase_done(path.as_path(), Stage::I3);
        if !stages_cached && !has_preselected() {
            let selected: Result<(), WizardError> = match flags.model.as_deref() {
                Some(model) => {
                    // `--model` fija la fila local y el ID: sin menú ni V-11.
                    // S7: `--device` gana al TOML vivo.
                    preselect_model(
                        path.as_path(),
                        model,
                        flags.revision.as_deref(),
                        flags.device.as_deref(),
                        &SysHostProbe,
                    );
                    Ok(())
                }
                None => preselect_embedder(ui, &SysHostProbe),
            };
            if let Err(err) = selected {
                result = Some(phase_failed(ui, path, Stage::I2, err));
                set_active_progress(None);
                return;
            }
        }
        result = Some(
            match run_phases_stages(
                path,
                payload,
                &flags,
                ui,
                &mut *stdout,
                &mut *stderr,
                cancel,
            ) {
                Ok(()) => 0,
                Err(code) => code,
            },
        );
        set_active_progress(None);
    });
    result.unwrap_or(WizardError::Internal.exit_code())
}

/// Cuerpo de I1–I5 con el contador de la barra exterior.
fn run_phases_stages(
    path: &VaultPath,
    payload: &PayloadArgs,
    flags: &RunFlags,
    ui: &dyn Ui,
    stdout: &mut dyn std::io::Write,
    stderr: &mut dyn std::io::Write,
    cancel: &CancelToken,
) -> Result<(), u8> {
    // I1: unión de árboles + merge `mcp.servers`; devuelve si el override
    // http quedó autorizado (⇒ `https_only = false` en lo que sigue).
    begin_stage(Stage::I1);
    let (mirror_http, skipped) = run_i1(path, payload, flags, ui, stderr, cancel)?;
    // hito 1/5: I1 payload + merge
    milestone(ui, path, Stage::I1, cancel)?;
    // V-5 contracción: en pipe una sola línea (count + muestra), en tty el detalle.
    announce_skipped(&mut *stderr, &skipped);
    log_milestone(&format!(
        "I1 workspace files: {} file(s) unchanged",
        skipped.len()
    ));
    // L4-2: https_only salvo mirror http autorizado en I1 (el guard del
    // client deja pasar loopback siempre). Construcción pura, tras I1.
    let http = UreqHttpClient::with_https_only(!mirror_http);
    // I4/I5 reciben `&dyn HttpClient`: el adaptador comparte el token sin cambiar
    // la firma pública de `run_phase4`.
    let aware_http = CancelAwareHttp {
        inner: &http,
        cancel,
    };
    // I2: descarga del modelo con el CLI de HF (S2) u omisión (`--skip-model`
    // / «configurar después» / API externa: sin pesos locales).
    let proc = StdCommandRunner;
    // I4/I5 pasan por `run_with_timeout`: el adaptador lo convierte en
    // `run_cancellable` para que el gate y el `sync` mueran al cancelar.
    let aware = CancelAwareProc {
        inner: &proc,
        cancel,
        vault: path.as_path(),
    };
    begin_stage(Stage::I2);
    let plan: Option<InstallPlan> = run_i2(path, flags, ui, stderr, cancel, &aware)?;
    // hito 2/5: I2 modelo
    milestone(ui, path, Stage::I2, cancel)?;
    // I3: escribe SOLO `tepochcalli.toml` (modelo + `device`).
    begin_stage(Stage::I3);
    let carried: Option<Phase6Report> = run_i3(path, flags, ui, stderr, plan)?;
    // hito 3/5: I3 config
    milestone(ui, path, Stage::I3, cancel)?;
    // I4: puerta V-19 primero; luego bootstrap del `uv` pineado como
    // sub-paso (uv reubicado a I4) y creación del venv.
    begin_stage(Stage::I4);
    run_i4(path, flags, ui, stderr, cancel, &aware_http, &aware)?;
    // hito 4/5: I4 venv
    milestone(ui, path, Stage::I4, cancel)?;
    // I5: deps en el venv; al final: gate `test-embed` + `index-meta.json`
    // (con `revision`) + verificación estructural (gate/sidecar/verificación de I5).
    let ctx = StageCtx { path, flags, ui };
    begin_stage(Stage::I5);
    let carried = run_i5(&ctx, stderr, cancel, &aware, &http, carried)?;
    // hito 5/5: I5 deps + gate + verificación
    milestone(ui, path, Stage::I5, cancel)?;
    // La ruta del vault y el aviso de degradado salen siempre en el camino
    // de éxito (también con todo saltado por `--resume`).
    let provider: String = carried
        .as_ref()
        .map(|report| report.provider.clone())
        .or_else(|| read_completed_report(path.as_path()).map(|report| report.provider))
        .unwrap_or_else(|| "none".to_string());
    let _ = writeln!(stdout, "{}", path.as_path().display());
    announce_degraded(&mut *stdout, &provider);
    Ok(())
}

/// Spec de la barra del install: los cinco hitos (I1–I5) sin ETA declarada —
/// el install no conoce una estimación.
fn install_progress_spec(title: String, vault: &std::path::Path) -> ProgressSpec {
    let view = tepochcalli::application::home_view(vault);
    let header = tepochcalli::ports::operation_screen(
        &view.wizard,
        view.installed.as_deref(),
        &view.embedder_detail,
        &tepochcalli::adapters::ui_wizard::absolute_vault(vault),
        "🔵 Install 🔵",
        "The following files/directories will be installed in your vault:",
        &tepochcalli::UPDATE_SCOPES,
        &tepochcalli::ports::esc_rollback_warning(
            view.installed.as_deref().unwrap_or(&view.wizard),
        ),
    )
    .render();
    ProgressSpec {
        title,
        steps: Stage::install_all().len(),
        eta: None,
        stage: Some("I"),
        header: Some(header),
        banner: "Installing",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_declara_cinco_hitos_sin_eta_inventada() {
        let spec = install_progress_spec("Instalando".to_string(), std::path::Path::new("/vault"));
        assert_eq!(spec.steps, Stage::install_all().len());
        assert_eq!(spec.steps, 5, "I1–I5 son los cinco hitos de la barra");
        assert!(spec.eta.is_none(), "sin estimación declarada, ETA —");
    }

    use std::collections::VecDeque;

    use tepochcalli::adapters::HeadlessUi;
    use tepochcalli::ports::MenuView;

    /// Ui de test: cancela en I4 y no ejecuta su trabajo (no hay `uv` real).
    struct CancelOnI4Ui(HeadlessUi);

    impl Ui for CancelOnI4Ui {
        fn select(
            &self,
            prompt: &str,
            options: &[&str],
            default_index: usize,
        ) -> Result<usize, WizardError> {
            self.0.select(prompt, options, default_index)
        }
        fn input(&self, prompt: &str, default: Option<&str>) -> Result<String, WizardError> {
            self.0.input(prompt, default)
        }
        fn input_secret(&self, prompt: &str) -> Result<String, WizardError> {
            self.0.input_secret(prompt)
        }
        fn panel(&self, title: &str, body: &str) {
            self.0.panel(title, body);
        }
        fn menu(
            &self,
            view: &MenuView<'_>,
        ) -> Result<tepochcalli::domain::MenuAction, WizardError> {
            self.0.menu(view)
        }
        fn run_cancellable(&self, title: &str, cancel: &CancelToken, work: &mut dyn FnMut()) {
            if title.contains("I4 (Creating virtual environment…)") {
                cancel.cancel();
                return;
            }
            work();
        }
    }

    #[test]
    fn i4_cancelado_con_el_token_compartido_devuelve_user_aborted() {
        let vault_dir = tempfile::tempdir().expect("tempdir del vault");
        let raw = vault_dir.path().to_str().expect("ruta utf-8");
        let vault = VaultPath::new(raw).expect("vault path");
        let root = vault.as_path();
        // Resume con I1/I2/I3 resueltas por artefacto; I4 queda pendiente.
        std::fs::create_dir_all(root.join(".tepochcalli")).expect("runtime dir fixture");
        std::fs::write(root.join(".tepochcalli/.install-intent"), "done\n").expect("I1 fixture");
        std::fs::create_dir_all(root.join(".tepochcalli/models/m@sha")).expect("I2 fixture");
        std::fs::write(root.join(".tepochcalli/models/m@sha/weights.bin"), b"x")
            .expect("I2 weights");
        std::fs::write(
            root.join(".tepochcalli/tepochcalli.toml"),
            "[embedding]\nprovider = \"none\"\n",
        )
        .expect("I3 fixture");

        let cancel = CancelToken::new();
        let ui = CancelOnI4Ui(HeadlessUi::new(VecDeque::new(), VecDeque::new()));
        let payload = PayloadArgs {
            dir: Some(raw.to_string()),
            url: None,
            sha: None,
        };
        let code = run_phases(
            &vault,
            &payload,
            RunFlags {
                resume: true,
                offline: true,
                non_interactive: true,
                skip_model: false,
                model: None,
                revision: None,
                device: None,
            },
            &ui,
            &mut Vec::new(),
            &mut Vec::new(),
            &cancel,
        );
        assert_eq!(code, WizardError::UserAborted.exit_code());
        assert!(cancel.is_cancelled(), "el token disparado es el compartido");
    }
}
