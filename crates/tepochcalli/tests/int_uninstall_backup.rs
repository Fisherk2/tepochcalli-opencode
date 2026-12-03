//! H8 partial desinstall: cuando el borrado falla a mitad, el error tipado
//! debe seguir diciendo DÓNDE está el backup ya creado con lo irreemplazable.

mod common;

use common::helpers;
use common::TapUi;
use tepochcalli::application::maintenance::run_uninstall;
use tepochcalli::domain::WizardError;

#[cfg(unix)]
#[test]
fn uninstall_partial_desinstall_names_the_backup_dir() {
    use std::os::unix::fs::PermissionsExt as _;

    if helpers::running_as_root() {
        eprintln!("skipped: running as root (CAP_DAC_OVERRIDE)");
        return;
    }

    let vault = tempfile::tempdir().expect("tempdir for the uninstall fixture");
    let opencode = vault.path().join(".opencode");
    std::fs::create_dir_all(&opencode).expect("fixture dir");
    std::fs::write(opencode.join("hijo.md"), "# hijo\n").expect("fixture file");
    // Sin escritura en el directorio, `remove_dir_all` no puede vaciarlo.
    std::fs::set_permissions(&opencode, std::fs::Permissions::from_mode(0o555))
        .expect("quitar escritura");

    let ui = TapUi::new(vec![], vec![]);
    let result = run_uninstall(&ui, vault.path());

    // Restaura los permisos antes de asertar para que `TempDir` pueda limpiar.
    std::fs::set_permissions(&opencode, std::fs::Permissions::from_mode(0o755))
        .expect("restaurar permisos");

    let err = result.expect_err("el scope sin permiso de escritura falla");
    assert!(matches!(err, WizardError::PermissionDenied), "got: {err:?}");

    let backup = std::fs::read_dir(vault.path())
        .expect("vault readable")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .find(|path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with(".tepochcalli-backup-"))
        })
        .expect("el backup se crea ANTES de borrar");

    let captured = ui.captured().join("\n");
    assert!(
        captured.contains("El backup con lo irreemplazable está en"),
        "panel de desinstall interrumpido ausente:\n{captured}"
    );
    assert!(
        captured.contains(&backup.display().to_string()),
        "la ruta del backup debe estar en el panel:\n{captured}"
    );
    assert!(
        vault.path().join(".opencode").exists(),
        "el fallo es parcial: el scope sigue ahí"
    );
}

/// La config del runtime lleva la API key en claro: el backup del `remove`
/// debe conservarla en su ruta canónica (`.tepochcalli/tepochcalli.toml`).
#[test]
fn remove_backup_keeps_the_fictitious_api_key() {
    const KEY: &str = "sk-ficticia-c7-wave-c";

    let vault = tempfile::tempdir().expect("tempdir for the remove fixture");
    std::fs::create_dir_all(vault.path().join(".opencode")).expect("opencode fixture");
    std::fs::write(vault.path().join("opencode.json"), "{}\n").expect("opencode.json fixture");
    let runtime = vault.path().join(".tepochcalli");
    std::fs::create_dir_all(&runtime).expect("runtime fixture");
    std::fs::write(
        runtime.join("tepochcalli.toml"),
        format!("[embedding]\nprovider = \"litellm\"\napi_key = \"{KEY}\"\n"),
    )
    .expect("config fixture");

    let ui = TapUi::new(vec![], vec![]);
    let report = run_uninstall(&ui, vault.path()).expect("remove debe triunfar");
    assert!(report.removed, "había scopes que quitar");
    let backup = report.backup_dir.expect("remove crea backup");

    let kept = std::fs::read_to_string(backup.join(".tepochcalli/tepochcalli.toml"))
        .expect("la config canónica debe viajar al backup");
    assert!(
        kept.contains(KEY),
        "la clave del backup sobrevive al remove: {kept}"
    );
    assert!(
        !vault.path().join(".tepochcalli").exists(),
        "el runtime se elimina, solo el backup conserva la config"
    );
}
