//! S6 · paths internos de `remove_stages` (auditoría 6.13, gap 5): la
//! heurística `is_pending_remove`, el orden R2→R4 con un fallo parcial en R3
//! y la cancelación que deja el staging (ADR-022 §5).
//!
//! Tier `int_`: FS real (`tempfile`) y fakes de UI (`TapUi`); ningún test
//! spawnea el binario. Los estados de staging pre-construidos a mano viven en
//! `int_cancel_scopes.rs`; aquí se ejercita el camino REAL de `run_uninstall*`
//! con fallo y cancelación a mitad de corrida.

mod common;

use std::path::{Path, PathBuf};

use common::{helpers, TapUi, UiEvent};
use tepochcalli::application::maintenance::{run_uninstall, run_uninstall_with_cancel};
use tepochcalli::domain::{CancelToken, MenuAction, Stage, WizardError};
use tepochcalli::ports::{MenuView, Ui};

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().expect("tempdir para los paths de remove")
}

/// Vault completo: harness (R2), MODEL_DIR + config (R3/R4) y contenido del
/// usuario que el remove jamás enumera.
fn seed(vault: &Path) {
    std::fs::create_dir_all(vault.join(".opencode/agents")).expect("harness dir");
    std::fs::write(vault.join(".opencode/agents/x.md"), "x\n").expect("harness file");
    std::fs::write(vault.join("opencode.json"), "{}\n").expect("opencode.json");
    let runtime = vault.join(".tepochcalli");
    let snapshot = runtime.join("models").join(SNAPSHOT);
    std::fs::create_dir_all(&snapshot).expect("MODEL_DIR");
    std::fs::write(snapshot.join("config.json"), "{}").expect("snapshot file");
    std::fs::write(
        runtime.join("tepochcalli.toml"),
        "[embedding]\nprovider = \"none\"\n",
    )
    .expect("config del runtime");
    std::fs::create_dir_all(vault.join("00-resources")).expect("recursos");
    std::fs::write(vault.join("00-resources/nota.md"), "# mía\n").expect("nota del usuario");
    std::fs::write(vault.join("AGENTS.md"), "# AGENTS\n").expect("AGENTS.md");
}

fn staging_of(vault: &Path) -> PathBuf {
    vault.join(".tepochcalli-staging")
}

/// Snapshot `<slug>@<sha-40>` del fixture (D59): hijo de MODEL_DIR que este
/// target pone de solo lectura para fallar el borrado de R3.
const SNAPSHOT: &str = "slug@aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

/// `(título, cuerpo)` de los paneles emitidos, en orden de llamada.
fn panels(ui: &TapUi) -> Vec<(String, String)> {
    panels_of(ui.events())
}

fn panels_of(events: Vec<UiEvent>) -> Vec<(String, String)> {
    events
        .into_iter()
        .filter_map(|event| match event {
            UiEvent::Panel { title, body } => Some((title, body)),
            _ => None,
        })
        .collect()
}

/// (a) positivo: staging con harness + vault SIN harness ⇒ la heurística lo
/// titula «Finish removal» y lo termina ANTES de mover nada nuevo.
#[test]
fn staging_con_harness_y_vault_sin_harness_se_como_finish_removal() {
    let vault = tmp();
    seed(vault.path());
    // Un remove interrumpido dejó el vault sin harness (R2 ya lo sacó).
    std::fs::remove_dir_all(vault.path().join(".opencode")).expect("quita harness");
    std::fs::remove_file(vault.path().join("opencode.json")).expect("quita opencode.json");
    let staging = staging_of(vault.path());
    std::fs::create_dir_all(staging.join(".opencode")).expect("staging con harness");
    std::fs::write(staging.join(".opencode/agents.md"), "staged\n").expect("harness staged");

    let ui = TapUi::new(vec![], vec![]);
    let report = run_uninstall(&ui, vault.path()).expect("la corrida termina el remove");

    assert!(report.removed);
    let (title, body) = panels(&ui)
        .into_iter()
        .find(|(title, _)| title == "Finish removal")
        .expect("la heurística titula el staging pendiente");
    assert_eq!(title, "Finish removal");
    assert!(
        body.contains(&staging.display().to_string()),
        "el panel nombra el staging pendiente: {body}"
    );
    assert!(!staging.exists(), "el staging pendiente se termina");
    assert!(
        !vault.path().join(".opencode").exists(),
        "el harness staged no vuelve al vault"
    );
    assert!(!vault.path().join("opencode.json").exists());
    assert!(
        !vault.path().join(".tepochcalli").exists(),
        "tras Finish removal, R3+R4 borran el runtime"
    );
    // Lo del usuario jamás se enumera (V-18).
    assert!(vault.path().join("AGENTS.md").is_file());
    assert_eq!(
        std::fs::read_to_string(vault.path().join("00-resources/nota.md")).expect("nota"),
        "# mía\n"
    );
}

/// (a) negativo: staging de install/update cancelado (trae harness) con el
/// vault INTACTO NO es un remove pendiente — se descarta en silencio al
/// inicio y la corrida hace el remove normal sin «Finish removal».
#[test]
fn staging_de_install_con_vault_intacto_se_descarta_en_silencio() {
    let vault = tmp();
    seed(vault.path());
    let staging = staging_of(vault.path());
    std::fs::create_dir_all(staging.join(".opencode")).expect("staging de install");
    std::fs::write(staging.join(".opencode/nuevo.md"), "payload\n").expect("payload staged");

    let ui = TapUi::new(vec![], vec![]);
    let report = run_uninstall(&ui, vault.path()).expect("remove normal");

    assert!(report.removed);
    let all = panels(&ui);
    let titles: Vec<&str> = all.iter().map(|(title, _)| title.as_str()).collect();
    assert!(
        !titles.contains(&"Finish removal"),
        "el vault intacto no reanuda nada: {titles:?}"
    );
    assert!(!staging.exists(), "el staging se descarta al inicio");
    for gone in [".opencode", "opencode.json", ".tepochcalli"] {
        assert!(
            !vault.path().join(gone).exists(),
            "{gone} se borra en el remove normal"
        );
    }
}

/// (b) fallo en el RENAME de R3 (runtime de solo lectura ⇒ EACCES): R4 nunca
/// se mueve, lo ya movido en R2 se devuelve y el vault queda intacto — el
/// contrato del propio `remove_inner` («fallar al renombrar devuelve lo ya
/// movido»). Root se salta (CAP_DAC_OVERRIDE): mismo patrón que
/// `int_rollback_integrity`.
#[cfg(unix)]
#[test]
fn fallo_al_mover_r3_devuelve_r2_y_no_ejecuta_r4() {
    use std::os::unix::fs::PermissionsExt as _;

    if helpers::running_as_root() {
        eprintln!("skipped: running as root (CAP_DAC_OVERRIDE)");
        return;
    }

    let vault = tmp();
    seed(vault.path());
    let runtime = vault.path().join(".tepochcalli");
    std::fs::set_permissions(&runtime, std::fs::Permissions::from_mode(0o555))
        .expect("runtime de solo lectura");

    let ui = TapUi::new(vec![], vec![]);
    let err = run_uninstall(&ui, vault.path()).expect_err("R3 no puede renombrar");

    std::fs::set_permissions(&runtime, std::fs::Permissions::from_mode(0o755))
        .expect("restaura permisos para la limpieza");

    assert_eq!(
        err,
        WizardError::PermissionDenied,
        "EACCES del rename se mapea a un error tipado"
    );
    // R2 se deshizo: el harness vuelve al vault.
    assert!(
        vault.path().join(".opencode/agents/x.md").is_file(),
        "R2 restaurado"
    );
    assert!(
        vault.path().join("opencode.json").is_file(),
        "R2 restaurado"
    );
    // R4 no corrió: el runtime (con sus modelos) sigue en el vault.
    assert!(
        runtime.join("models").is_dir(),
        "R3 falló y R4 jamás se movió"
    );
    assert!(
        !staging_of(vault.path()).exists(),
        "el staging se cierra tras devolver lo movido"
    );
    let all = panels(&ui);
    let titles: Vec<&str> = all.iter().map(|(title, _)| title.as_str()).collect();
    assert!(
        titles.contains(&"Remove interrupted"),
        "el fallo se declara: {titles:?}"
    );
    assert!(
        !titles.contains(&"Remove complete"),
        "sin éxito falso: {titles:?}"
    );
    assert!(vault.path().join("AGENTS.md").is_file());
}

/// (b) fallo al BORRAR R3 (MODEL_DIR de solo lectura ⇒ EACCES al
/// desvincular): R2 ya se borró, R4 no corre, el staging queda para la
/// siguiente corrida y esa lo termina — sin tocar lo del usuario. Es el otro
/// lado del contrato de `remove_inner` («fallar al borrar deja el staging»).
#[cfg(unix)]
#[test]
fn fallo_al_borrado_de_r3_deja_el_staging_para_la_siguiente_corrida() {
    use std::os::unix::fs::PermissionsExt as _;

    if helpers::running_as_root() {
        eprintln!("skipped: running as root (CAP_DAC_OVERRIDE)");
        return;
    }

    let vault = tmp();
    seed(vault.path());
    // El hijo dentro de MODEL_DIR es de solo lectura: el rename de R3 usa los
    // permisos del padre (`models`, 0755) y SÍ renombra; el borrador no puede
    // desvincular `config.json` del snapshot (EACCES) y falla en R3.
    let snapshot = vault.path().join(".tepochcalli/models").join(SNAPSHOT);
    std::fs::set_permissions(&snapshot, std::fs::Permissions::from_mode(0o555))
        .expect("snapshot de solo lectura");

    let ui = TapUi::new(vec![], vec![]);
    let err = run_uninstall(&ui, vault.path()).expect_err("R3 no se puede borrar");

    assert_eq!(err, WizardError::PermissionDenied);
    let staging = staging_of(vault.path());
    assert!(
        staging.join(".tepochcalli").is_dir(),
        "R4 no corrió: el runtime sigue entero en el staging"
    );
    assert!(
        staging.join("models").is_dir(),
        "R3 movió el MODEL_DIR pero no pudo borrarlo"
    );
    assert!(
        !vault.path().join(".opencode").exists() && !vault.path().join("opencode.json").exists(),
        "R2 sí se borró antes del fallo de R3"
    );
    let all = panels(&ui);
    let titles: Vec<&str> = all.iter().map(|(title, _)| title.as_str()).collect();
    assert!(
        titles.contains(&"Remove interrupted"),
        "el fallo nombra el staging: {titles:?}"
    );
    assert!(
        !titles.contains(&"Remove complete"),
        "sin éxito falso: {titles:?}"
    );

    // La siguiente corrida lo termina (ADR-022 §5): restaurar el modo para
    // que el borrado del staging pueda desvincular las entradas del snapshot.
    std::fs::set_permissions(
        staging.join("models").join(SNAPSHOT),
        std::fs::Permissions::from_mode(0o755),
    )
    .expect("restaura el snapshot para la limpieza");
    let ui2 = TapUi::new(vec![], vec![]);
    let report = run_uninstall(&ui2, vault.path()).expect("la segunda corrida termina");
    assert!(!report.removed, "no queda nada gestionado que quitar");
    assert!(!staging.exists(), "el staging residual se elimina");
    assert!(!vault.path().join(".tepochcalli").exists());
    for kept in ["AGENTS.md", "00-resources/nota.md"] {
        assert!(vault.path().join(kept).exists(), "{kept} intacto");
    }
}

/// (c) cancelación a mitad del remove (panel R1, tras abrir el camino y antes
/// del primer rename): ADR-022 §5 — el staging queda, nada se movió y la
/// siguiente corrida lo elimina; `AGENTS.md` y `00-resources/` jamás se
/// tocan.
#[test]
fn cancelacion_deja_el_staging_y_la_siguiente_corrida_lo_elimina() {
    let vault = tmp();
    seed(vault.path());
    let cancel = CancelToken::new();
    let ui = CancelAtScan::new(&cancel);

    let err = run_uninstall_with_cancel(&ui, vault.path(), &cancel)
        .expect_err("un remove cancelado aborta tipado");
    assert_eq!(err, WizardError::UserAborted);

    let staging = staging_of(vault.path());
    assert!(
        staging.is_dir(),
        "ADR-022 §5: el staging queda para la corrida siguiente"
    );
    for scope in [".opencode", "opencode.json", ".tepochcalli"] {
        assert!(
            vault.path().join(scope).exists(),
            "{scope} intacto: la cancelación fue antes del primer rename"
        );
    }

    // Segunda corrida: elimina el staging residual y completa el remove.
    let ui2 = TapUi::new(vec![], vec![]);
    let report = run_uninstall(&ui2, vault.path()).expect("la segunda corrida termina");
    assert!(report.removed);
    assert!(!staging.exists(), "la segunda corrida elimina el staging");
    for gone in [".opencode", "opencode.json", ".tepochcalli"] {
        assert!(!vault.path().join(gone).exists(), "{gone} borrado");
    }
    assert!(vault.path().join("AGENTS.md").is_file());
    assert_eq!(
        std::fs::read_to_string(vault.path().join("00-resources/nota.md")).expect("nota"),
        "# mía\n",
        "ADR-022 §5: 00-resources/ jamás se toca"
    );
}

/// (a) P0: si el put-back falla, cerrar el staging borraría lo que no volvió.
/// El fallo del put-back se fuerza de forma determinista: `rename_into` da por
/// movida una fuente que desapareció (NotFound ⇒ Ok) y el put-back no la
/// encuentra; el rename real que falla es R3 con el runtime de solo lectura.
/// Un vault 0555 de entrada no sirve como escenario: `staging::open` no podría
/// crear el staging (rename exige escritura en ambos padres).
#[cfg(unix)]
#[test]
fn put_back_fallido_no_cierra_el_staging() {
    use std::os::unix::fs::PermissionsExt as _;

    if helpers::running_as_root() {
        eprintln!("skipped: running as root (CAP_DAC_OVERRIDE)");
        return;
    }

    let vault = tmp();
    seed(vault.path());
    let runtime = vault.path().join(".tepochcalli");
    let ui = RemoveFaultUi::new(vault.path());

    let err = run_uninstall(&ui, vault.path()).expect_err("R3 no puede renombrar");
    assert_eq!(err, WizardError::PermissionDenied);

    let staging = staging_of(vault.path());
    assert!(
        staging.exists(),
        "el put-back falló: el staging no se cierra (cerrarlo perdería lo staged)"
    );
    // El put-back sí devolvió lo que pudo: el harness está de vuelta.
    assert!(
        vault.path().join(".opencode/agents/x.md").is_file(),
        "el put-back de R2 se intentó y volvió al vault"
    );
    let (_, body) = panels_of(ui.inner.events())
        .into_iter()
        .rev()
        .find(|(title, _)| title == "Remove interrupted")
        .expect("el fallo se declara");
    assert!(
        body.contains(&staging.display().to_string()),
        "el panel nombra el staging que conserva las entradas: {body}"
    );
    assert!(
        body.contains("rerun `tepochcalli remove` to finish"),
        "el panel dice cómo terminar: {body}"
    );

    // Permisos restaurados ⇒ la segunda corrida termina el remove.
    std::fs::set_permissions(&runtime, std::fs::Permissions::from_mode(0o755))
        .expect("restaura el runtime para la limpieza");
    let ui2 = TapUi::new(vec![], vec![]);
    let report = run_uninstall(&ui2, vault.path()).expect("la segunda corrida termina");
    assert!(report.removed);
    assert!(!staging.exists(), "el staging residual se elimina");
    for gone in [".opencode", ".tepochcalli"] {
        assert!(!vault.path().join(gone).exists(), "{gone} borrado");
    }
    assert!(vault.path().join("AGENTS.md").is_file());
}

/// (b) heurística por entrada: un staging con SOLO `models` (R3/R4 a medias) y
/// el harness intacto en el vault es un remove pendiente — antes se descartaba
/// porque la heurística solo miraba el harness, y el borrado seguía.
#[test]
fn staging_solo_con_models_y_vault_sin_el_se_detecta_y_termina() {
    let vault = tmp();
    seed(vault.path());
    let runtime = vault.path().join(".tepochcalli");
    // Un remove interrumpido dejó `models` en el staging y el vault sin él.
    std::fs::remove_dir_all(runtime.join("models")).expect("quita MODEL_DIR del vault");
    let staging = staging_of(vault.path());
    let staged_model = staging.join("models").join(SNAPSHOT);
    std::fs::create_dir_all(&staged_model).expect("models staged");
    std::fs::write(staged_model.join("config.json"), "{}").expect("staged snapshot");

    let ui = TapUi::new(vec![], vec![]);
    let report = run_uninstall(&ui, vault.path()).expect("la corrida termina el remove");

    assert!(report.removed);
    let titles: Vec<String> = panels(&ui).into_iter().map(|(title, _)| title).collect();
    assert!(
        titles.iter().any(|title| title == "Finish removal"),
        "el staging sin harness se detecta: {titles:?}"
    );
    assert!(!staging.exists(), "el staging pendiente se termina");
    assert!(
        !vault.path().join(".opencode").exists(),
        "el harness intacto del vault se borra en R2"
    );
    assert!(!runtime.exists(), "R4 borra el runtime");
    assert!(vault.path().join("AGENTS.md").is_file());
    assert_eq!(
        std::fs::read_to_string(vault.path().join("00-resources/nota.md")).expect("nota"),
        "# mía\n",
        "00-resources/ jamás se toca"
    );
}

/// UI que prepara el put-back fallido justo antes de abrir el staging (panel
/// R1): borra `opencode.json` — `rename_into` da NotFound por movido y el
/// put-back no halla la fuente — y deja el runtime de solo lectura para que
/// falle el rename real de R3.
#[cfg(unix)]
struct RemoveFaultUi {
    inner: TapUi,
    json: PathBuf,
    runtime: PathBuf,
}

#[cfg(unix)]
impl RemoveFaultUi {
    fn new(vault: &Path) -> Self {
        Self {
            inner: TapUi::new(vec![], vec![]),
            json: vault.join("opencode.json"),
            runtime: vault.join(".tepochcalli"),
        }
    }
}

#[cfg(unix)]
impl Ui for RemoveFaultUi {
    fn select(
        &self,
        prompt: &str,
        options: &[&str],
        default_index: usize,
    ) -> Result<usize, WizardError> {
        self.inner.select(prompt, options, default_index)
    }

    fn input(&self, prompt: &str, default: Option<&str>) -> Result<String, WizardError> {
        self.inner.input(prompt, default)
    }

    fn input_secret(&self, prompt: &str) -> Result<String, WizardError> {
        self.inner.input_secret(prompt)
    }

    fn panel(&self, title: &str, body: &str) {
        use std::os::unix::fs::PermissionsExt as _;

        self.inner.panel(title, body);
        if title == Stage::R1.ui_label() {
            std::fs::remove_file(&self.json).expect("borra opencode.json antes del rename");
            std::fs::set_permissions(&self.runtime, std::fs::Permissions::from_mode(0o555))
                .expect("runtime de solo lectura");
        }
    }

    fn menu(&self, view: &MenuView<'_>) -> Result<MenuAction, WizardError> {
        self.inner.menu(view)
    }
}

/// UI que dispara el token compartido al ver el panel R1 («Scanning installed
/// models…»): el punto determinista más tardío ANTES del primer rename — el
/// SIGINT a mitad del remove que describe ADR-022 §5.
struct CancelAtScan<'a> {
    inner: TapUi,
    cancel: &'a CancelToken,
}

impl<'a> CancelAtScan<'a> {
    fn new(cancel: &'a CancelToken) -> Self {
        Self {
            inner: TapUi::new(vec![], vec![]),
            cancel,
        }
    }
}

impl Ui for CancelAtScan<'_> {
    fn select(
        &self,
        prompt: &str,
        options: &[&str],
        default_index: usize,
    ) -> Result<usize, WizardError> {
        self.inner.select(prompt, options, default_index)
    }

    fn input(&self, prompt: &str, default: Option<&str>) -> Result<String, WizardError> {
        self.inner.input(prompt, default)
    }

    fn input_secret(&self, prompt: &str) -> Result<String, WizardError> {
        self.inner.input_secret(prompt)
    }

    fn panel(&self, title: &str, body: &str) {
        self.inner.panel(title, body);
        if title == Stage::R1.ui_label() {
            self.cancel.cancel();
        }
    }

    fn menu(&self, view: &MenuView<'_>) -> Result<MenuAction, WizardError> {
        self.inner.menu(view)
    }
}
