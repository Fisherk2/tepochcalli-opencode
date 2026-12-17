//! ADR-024 staging del Update: U1 backup, U3 publica por `rename` las 2
//! entradas, sin journal, sin `.bak`, y con backups que nunca se purgan.

mod common;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use common::helpers::write_rel;
use common::{backup_dirs, CancellingUi, FakeHttp, FakePayload, FakeProc, TapUi};
use tepochcalli::adapters::LocalPayload;
use tepochcalli::application::staging::{self, PublishMode};
use tepochcalli::application::{
    backup_configs, rollback_update, run_phase3, run_uninstall, run_update, UPDATE_BACKUP_PREFIX,
    UPDATE_EXCLUDES, UPDATE_SCOPES,
};
use tepochcalli::domain::WizardError;
use tepochcalli::{UpdateDeps, STAGING_DIR};

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().expect("tempdir for the staging fixtures")
}

fn read(root: &Path, rel: &str) -> String {
    std::fs::read_to_string(root.join(rel)).expect("fixture read")
}

fn snapshot(root: &Path) -> Vec<(String, Vec<u8>)> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<(String, Vec<u8>)>) {
        let mut names: Vec<PathBuf> = std::fs::read_dir(dir)
            .expect("read fixture tree")
            .map(|entry| entry.expect("dir entry").path())
            .collect();
        names.sort();
        for path in names {
            if path.is_dir() {
                walk(&path, root, out);
            } else {
                let rel = path
                    .strip_prefix(root)
                    .expect("rel path")
                    .to_string_lossy()
                    .into_owned();
                out.push((rel, std::fs::read(&path).expect("read file")));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out
}

/// Sin staging pendiente ni `.bak`: los directorios de backup U1 sí pueden
/// estar (dos Updates ⇒ dos backups; nunca se purgan).
fn no_staging_or_bak(vault: &Path) {
    let names: Vec<String> = std::fs::read_dir(vault)
        .expect("vault readable")
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        !names.iter().any(|name| name.starts_with(STAGING_DIR)),
        "staging residue: {names:?}"
    );
    assert!(
        !names.iter().any(|name| name.contains(".bak")),
        "a `.bak` must never be created: {names:?}"
    );
}

/// Deps inertes: U4/U5 se saltan por artefacto en estos fixtures, así que los
/// runners nunca se usan (un script agotado sería un bug del test).
fn inert_deps<'a>(proc: &'a FakeProc, http: &'a FakeHttp) -> UpdateDeps<'a> {
    UpdateDeps {
        proc,
        http,
        host: common::no_gpu_host(),
        non_interactive: true,
    }
}

fn update_deps_ui<'a>(proc: &'a FakeProc, http: &'a FakeHttp) -> (UpdateDeps<'a>, TapUi) {
    (
        UpdateDeps {
            proc,
            http,
            host: common::no_gpu_host(),
            non_interactive: true,
        },
        TapUi::new(vec![], vec![]),
    )
}

/// Lock real mínimo idéntico en vault y payload (beta.22: delta vacío).
const LOCK: &str = "version = 1\n\n[[package]]\nname = \"tepochcalli-flow\"\nversion = \"0.1.0\"\nsource = { editable = \".\" }\n\n[[package]]\nname = \"huggingface-hub\"\nversion = \"2.6.9\"\n\n[[package]]\nname = \"torch\"\nversion = \"2.15.0+cpu\"\n";

fn update_payload() -> tempfile::TempDir {
    let dir = tmp();
    write_rel(dir.path(), "AGENTS.md", "# AGENTS new\n");
    write_rel(dir.path(), ".opencode/agents/kukulkan.md", "new agent\n");
    write_rel(dir.path(), ".gitignore", "*.bak\n");
    write_rel(dir.path(), "opencode.json", "{\"payload\": true}\n");
    write_rel(
        dir.path(),
        ".tepochcalli/pyproject.toml",
        "version = \"0.1.0\"\n",
    );
    write_rel(dir.path(), ".tepochcalli/uv.lock", LOCK);
    write_rel(
        dir.path(),
        ".tepochcalli/tepochcalli.toml.example",
        "new example\n",
    );
    // Excluidos de U3 (UPDATE_EXCLUDES): nunca deben pisar el runtime vivo.
    write_rel(
        dir.path(),
        ".tepochcalli/tepochcalli.toml",
        "[embedding]\nprovider = \"local\"\nmodel = \"payload\"\n",
    );
    write_rel(dir.path(), ".tepochcalli/venv/bin/python", "payload-venv\n");
    write_rel(
        dir.path(),
        ".tepochcalli/db/chunks.lance",
        "payload-index\n",
    );
    write_rel(dir.path(), ".tepochcalli/models/evil/config.json", "{}\n");
    write_rel(dir.path(), "00-resources/no-viaja.md", "nope\n");
    dir
}

fn update_vault() -> tempfile::TempDir {
    let dir = tmp();
    write_rel(dir.path(), "AGENTS.md", "# AGENTS old\n");
    write_rel(dir.path(), ".opencode/agents/kukulkan.md", "old agent\n");
    write_rel(dir.path(), ".opencode/skills/vieja/SKILL.md", "mine\n");
    write_rel(dir.path(), ".gitignore", "/venv\n");
    write_rel(
        dir.path(),
        "opencode.json",
        "{\"mcp\": {\"servers\": {\"otro-server\": {}}}}\n",
    );
    write_rel(
        dir.path(),
        ".tepochcalli/pyproject.toml",
        "version = \"0.0.9\"\n",
    );
    write_rel(dir.path(), ".tepochcalli/uv.lock", LOCK);
    write_rel(dir.path(), ".tepochcalli/.installed-extra", "cpu\n");
    write_rel(
        dir.path(),
        ".tepochcalli/tepochcalli.toml",
        "[embedding]\nprovider = \"none\"\n",
    );
    write_rel(
        dir.path(),
        ".tepochcalli/tepochcalli.toml.example",
        "old example\n",
    );
    write_rel(
        dir.path(),
        ".tepochcalli/venv/bin/python",
        "runtime-python\n",
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(
            dir.path().join(".tepochcalli/venv/bin/python"),
            std::fs::Permissions::from_mode(0o755),
        )
        .expect("chmod fixture python");
    }
    write_rel(dir.path(), ".tepochcalli/bin/uv", "fake-uv\n");
    write_rel(
        dir.path(),
        ".tepochcalli/venv/lib/python3.13/site-packages/tepochcalli_mcp/__init__.py",
        "",
    );
    write_rel(
        dir.path(),
        ".tepochcalli/venv/lib/python3.13/site-packages/torch-2.15.0+cpu.dist-info/METADATA",
        "Name: torch\n",
    );
    write_rel(dir.path(), ".tepochcalli/db/chunks.lance", "index\n");
    write_rel(
        dir.path(),
        ".tepochcalli/models/mine@sha/config.json",
        "{}\n",
    );
    write_rel(dir.path(), "00-resources/nota.md", "# mine\n");
    write_rel(dir.path(), "10-templates/mia.md", "# my template\n");
    write_rel(dir.path(), ".obsidian/app.json", "{\"theme\": \"dark\"}\n");
    dir
}

#[test]
fn install_stages_then_publishes_without_replacing_user_files() {
    let payload = tmp();
    write_rel(payload.path(), "a.md", "# payload\n");
    write_rel(payload.path(), "00-resources/user.md", "# would replace\n");
    write_rel(payload.path(), ".obsidian/app.json", "{}\n");
    let vault = tmp();
    write_rel(vault.path(), "00-resources/user.md", "# mine\n");

    let report = run_phase3(&LocalPayload::new(payload.path()), vault.path()).expect("F3");

    assert_eq!(read(vault.path(), "00-resources/user.md"), "# mine\n");
    assert_eq!(read(vault.path(), "a.md"), "# payload\n");
    assert!(report.written.contains(&vault.path().join("a.md")));
    assert!(!vault.path().join(".obsidian").exists());
    no_staging_or_bak(vault.path());
}

#[test]
fn install_failure_leaves_no_staging_and_no_payload() {
    let vault = tmp();
    write_rel(vault.path(), "nota.md", "# mine\n");
    let before = snapshot(vault.path());

    let err = run_phase3(
        &LocalPayload::new(Path::new("/definitely/missing-payload")),
        vault.path(),
    )
    .expect_err("a missing payload source is a typed failure");

    assert!(matches!(err, WizardError::PayloadCorrupt), "got: {err:?}");
    assert_eq!(snapshot(vault.path()), before, "nothing was published");
    no_staging_or_bak(vault.path());
}

/// U1–U5 feliz: U3 publica las 2 entradas (el `opencode.json` lo fusiona U2,
/// nunca el payload en crudo), el runtime y el usuario sobreviven, y el
/// backup U1 guarda exactamente los 2 configs.
#[test]
fn update_publishes_two_managed_trees_and_keeps_runtime_and_user_files() {
    let vault = update_vault();
    let payload = update_payload();
    let proc = FakeProc::scripted([]);
    let http = FakeHttp::new(HashMap::new());
    let (deps, ui) = update_deps_ui(&proc, &http);

    let report = run_update(&FakePayload::new(payload.path()), &ui, vault.path(), &deps)
        .expect("update must succeed");

    assert!(report.written > 0);
    // U3 publicó las 2 entradas; el `.example` del payload ganó.
    assert_eq!(
        read(vault.path(), ".opencode/agents/kukulkan.md"),
        "new agent\n"
    );
    assert_eq!(
        read(vault.path(), ".tepochcalli/pyproject.toml"),
        "version = \"0.1.0\"\n"
    );
    assert_eq!(
        read(vault.path(), ".tepochcalli/tepochcalli.toml.example"),
        "new example\n"
    );
    // El TOML real ya no se conserva byte-a-byte: U2 lo migra (ADR-031) —
    // aquí la fixture solo gana el bloque `[extraction]` comentado; los
    // bytes originales quedan en el backup U1 (abajo).
    let live_toml = read(vault.path(), ".tepochcalli/tepochcalli.toml");
    assert!(
        live_toml.starts_with("[embedding]\nprovider = \"none\"\n"),
        "el cuerpo vivo sobrevive a la migración:\n{live_toml}"
    );
    assert!(
        live_toml.contains("# [extraction]\n"),
        "U2 anexó el bloque comentado:\n{live_toml}"
    );
    // Excluidos del runtime: los bytes vivos sobreviven.
    assert_eq!(
        read(vault.path(), ".tepochcalli/venv/bin/python"),
        "runtime-python\n"
    );
    assert_eq!(
        read(vault.path(), ".tepochcalli/db/chunks.lance"),
        "index\n"
    );
    assert!(!vault.path().join(".tepochcalli/models/evil").exists());
    // `opencode.json`: merge U2 (servidor del usuario + entrada gestionada),
    // nunca los bytes crudos del payload.
    let merged = read(vault.path(), "opencode.json");
    assert!(
        merged.contains("otro-server"),
        "el usuario sobrevive: {merged}"
    );
    assert!(
        merged.contains("tepochcalli-rag"),
        "la entrada gestionada aparece: {merged}"
    );
    assert!(!merged.contains("payload"), "el payload no pisa: {merged}");
    // Fuera de alcance: AGENTS.md, MODEL_DIR, bandejas y `.obsidian`.
    assert_eq!(read(vault.path(), "AGENTS.md"), "# AGENTS old\n");
    assert_eq!(
        read(vault.path(), ".tepochcalli/models/mine@sha/config.json"),
        "{}\n"
    );
    assert_eq!(read(vault.path(), "00-resources/nota.md"), "# mine\n");
    assert_eq!(read(vault.path(), "10-templates/mia.md"), "# my template\n");
    assert_eq!(
        read(vault.path(), ".obsidian/app.json"),
        "{\"theme\": \"dark\"}\n"
    );
    assert_eq!(
        read(vault.path(), ".opencode/skills/vieja/SKILL.md"),
        "mine\n"
    );
    assert!(!vault.path().join("00-resources/no-viaja.md").exists());
    // P5: las 2 líneas llegan al `.gitignore` (solo si faltaban).
    let gitignore = read(vault.path(), ".gitignore");
    for line in [".tepochcalli-staging*/", ".tepochcalli-backup-*/"] {
        assert_eq!(
            gitignore
                .lines()
                .filter(|owned| owned.trim() == line)
                .count(),
            1,
            "P5 una sola vez: {gitignore}"
        );
    }
    // U1: un backup con exactamente los 2 configs.
    let found = backup_dirs(vault.path());
    assert_eq!(found.len(), 1, "un backup por Update: {found:?}");
    let mut names: Vec<String> = std::fs::read_dir(&found[0])
        .expect("backup readable")
        .map(|entry| {
            entry
                .expect("backup entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    assert_eq!(names, ["opencode.json", "tepochcalli.toml"]);
    // El backup U1 guarda los bytes ORIGINALES, no el vivo migrado (ADR-031).
    assert_eq!(
        std::fs::read(found[0].join("tepochcalli.toml")).expect("backup toml"),
        b"[embedding]\nprovider = \"none\"\n".to_vec(),
        "backup == original pre-migración"
    );
    no_staging_or_bak(vault.path());
    // F8: sin panel «Update complete» interno; el backup queda en disco
    // (arriba) y su ruta la anuncia la línea stdout del subcomando.
    assert!(
        !ui.captured()
            .iter()
            .any(|event| event.contains("Update complete")),
        "sin panel de cierre interno (F8): {:?}",
        ui.captured()
    );
}

/// ADR-031: U2 migra el TOML vivo de beta.20 (renombra la clave muerta
/// conservando valor y `api_key`, anexa `[extraction]` comentada) y el
/// backup U1 conserva los bytes originales; el migrado queda 600 y ningún
/// valor sale por la UI capturada.
#[test]
fn update_migrates_the_live_toml_and_the_backup_keeps_the_original() {
    let vault = update_vault();
    let payload = update_payload();
    let original = "[embedding]\nprovider = \"litellm\"\nmodel = \"qwen3-embedding-8b\"\n\
                    api_key = \"sk-test-no-real\"\napi_key_env = \"MI_CLAVE_1\"\n";
    write_rel(vault.path(), ".tepochcalli/tepochcalli.toml", original);
    // Vault ya indexado (I5 done): U5 salta también con proveedor externo.
    write_rel(
        vault.path(),
        ".tepochcalli/db/index-meta.json",
        "{\"model\": \"qwen3-embedding-8b\", \"dims\": 1}\n",
    );
    let proc = FakeProc::scripted([]);
    let http = FakeHttp::new(HashMap::new());
    let (deps, ui) = update_deps_ui(&proc, &http);

    run_update(&FakePayload::new(payload.path()), &ui, vault.path(), &deps)
        .expect("update must succeed");

    let live = read(vault.path(), ".tepochcalli/tepochcalli.toml");
    assert!(
        live.contains("env_name_api_key = \"MI_CLAVE_1\"\n"),
        "rename con el valor preservado:\n{live}"
    );
    assert!(
        live.contains("api_key = \"sk-test-no-real\"\n"),
        "api_key intacta:\n{live}"
    );
    assert!(
        live.contains("# [extraction]\n# max_file_bytes = 104857600"),
        "bloque comentado anexado:\n{live}"
    );
    let found = backup_dirs(vault.path());
    assert_eq!(found.len(), 1, "un backup por Update: {found:?}");
    assert_eq!(
        std::fs::read(found[0].join("tepochcalli.toml")).expect("backup toml"),
        original.as_bytes().to_vec(),
        "el backup U1 es el original pre-migración"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(vault.path().join(".tepochcalli/tepochcalli.toml"))
            .expect("live toml")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "el TOML migrado (con api_key) queda 600");
    }
    assert!(
        !ui.captured()
            .iter()
            .any(|event| event.contains("sk-test-no-real") || event.contains("MI_CLAVE_1")),
        "ningún valor sale por la UI: {:?}",
        ui.captured()
    );
}

/// ADR-031: un TOML vivo que la migración no entiende no aborta el Update
/// — se deja intacto (aviso por log) y el resto de etapas sigue su curso.
/// La línea `provider` se conserva para que el `verify_installation`
/// preexistente de U5 (que no es de esta migración) siga en verde.
#[test]
fn update_with_an_unreadable_toml_leaves_it_intact_and_succeeds() {
    let vault = update_vault();
    let payload = update_payload();
    write_rel(
        vault.path(),
        ".tepochcalli/tepochcalli.toml",
        "[embedding]\nprovider = \"none\"\nesto no es toml\n",
    );
    let proc = FakeProc::scripted([]);
    let http = FakeHttp::new(HashMap::new());
    let (deps, ui) = update_deps_ui(&proc, &http);

    run_update(&FakePayload::new(payload.path()), &ui, vault.path(), &deps)
        .expect("update must succeed despite the garbage TOML");

    assert_eq!(
        read(vault.path(), ".tepochcalli/tepochcalli.toml"),
        "[embedding]\nprovider = \"none\"\nesto no es toml\n",
        "el TOML irreconocible queda byte a byte"
    );
}

/// Dos Updates seguidos: el segundo no escribe nada pero deja un segundo
/// backup (los viejos nunca se purgan, ADR-024 §4.3).
#[test]
fn second_update_is_a_noop_but_leaves_a_second_backup() {
    let vault = update_vault();
    let payload = update_payload();
    let proc = FakeProc::scripted([]);
    let http = FakeHttp::new(HashMap::new());
    let (deps, ui) = update_deps_ui(&proc, &http);
    run_update(&FakePayload::new(payload.path()), &ui, vault.path(), &deps).expect("first update");
    let before = snapshot(vault.path());

    let report = run_update(&FakePayload::new(payload.path()), &ui, vault.path(), &deps)
        .expect("second update");

    assert_eq!(report.written, 0, "identical bytes are not rewritten");
    let found = backup_dirs(vault.path());
    assert_eq!(found.len(), 2, "dos Updates ⇒ dos backups: {found:?}");
    // El árbol solo gana el segundo backup: nada más cambia.
    let mut after = snapshot(vault.path());
    after.retain(|(rel, _)| !rel.starts_with(".tepochcalli-backup-"));
    let mut expected = before;
    expected.retain(|(rel, _)| !rel.starts_with(".tepochcalli-backup-"));
    assert_eq!(after, expected);
}

/// U5 con el `uv.lock` cambiado: sincroniza y verifica; el lock nuevo ya lo
/// publicó U3 antes de sincronizar.
#[test]
fn u5_syncs_when_the_payload_lock_changes() {
    use tepochcalli::ports::CommandOutput;

    let vault = update_vault();
    let payload = update_payload();
    write_rel(payload.path(), ".tepochcalli/uv.lock", "lock v2\n");
    let sync_ok = || {
        Ok(CommandOutput {
            status: 0,
            stdout: String::new(),
            stderr: String::new(),
        })
    };
    let proc = FakeProc::scripted([sync_ok(), sync_ok()]);
    let http = FakeHttp::new(HashMap::new());
    let (deps, ui) = update_deps_ui(&proc, &http);

    run_update(&FakePayload::new(payload.path()), &ui, vault.path(), &deps)
        .expect("update with a changed lock must sync");

    assert_eq!(read(vault.path(), ".tepochcalli/uv.lock"), "lock v2\n");
}

/// U4 con el venv borrado y reparación que falla: error tipado, los 2
/// configs vuelven byte-a-byte y el staging se purga (el backup queda).
#[test]
fn u4_repair_failure_restores_both_configs() {
    let vault = update_vault();
    let payload = update_payload();
    let before_toml = read(vault.path(), ".tepochcalli/tepochcalli.toml");
    let before_json = read(vault.path(), "opencode.json");
    std::fs::remove_dir_all(vault.path().join(".tepochcalli/venv")).expect("venv fuera");
    let proc = FakeProc::scripted([Err(WizardError::PhaseFailed)]);
    let http = FakeHttp::new(HashMap::new());
    let (deps, ui) = update_deps_ui(&proc, &http);

    let err = run_update(&FakePayload::new(payload.path()), &ui, vault.path(), &deps)
        .expect_err("la reparación rota del venv es un fallo tipado");

    assert!(matches!(err, WizardError::PhaseFailed), "got: {err:?}");
    assert_eq!(
        read(vault.path(), ".tepochcalli/tepochcalli.toml"),
        before_toml
    );
    assert_eq!(read(vault.path(), "opencode.json"), before_json);
    assert_eq!(backup_dirs(vault.path()).len(), 1, "el backup sobrevive");
    no_staging_or_bak(vault.path());
}

#[test]
fn update_cancelled_before_publish_leaves_the_vault_intact() {
    let vault = update_vault();
    let payload = update_payload();
    let before = snapshot(vault.path());

    let err = run_update(
        &FakePayload::new(payload.path()),
        &CancellingUi::default(),
        vault.path(),
        &inert_deps(&FakeProc::scripted([]), &FakeHttp::new(HashMap::new())),
    )
    .expect_err("a cancelled update aborts typed");

    assert!(matches!(err, WizardError::UserAborted), "got: {err:?}");
    // U1 ya respaldó antes de que U3 viera el token: el vault queda intacto
    // salvo el backup (ADR-024 §4.3) y las 2 líneas P5 que U1 asegura en el
    // `.gitignore` ANTES de copiar la `api_key`.
    let mut after = snapshot(vault.path());
    after.retain(|(rel, _)| !rel.starts_with(".tepochcalli-backup-"));
    let ignore = after
        .iter()
        .position(|(rel, _)| rel == ".gitignore")
        .map(|index| after.remove(index).1)
        .expect("U1 siembra .gitignore");
    let mut before = before;
    before.retain(|(rel, _)| rel != ".gitignore");
    assert_eq!(after, before, "no file was published");
    let ignore = String::from_utf8(ignore).expect("gitignore utf8");
    for line in [".tepochcalli-staging*/", ".tepochcalli-backup-*/"] {
        assert!(
            ignore.lines().any(|owned| owned.trim() == line),
            "`{line}` queda antes del backup, got:\n{ignore}"
        );
    }
    assert_eq!(backup_dirs(vault.path()).len(), 1, "U1 ya había respaldado");
    no_staging_or_bak(vault.path());
}

#[test]
fn remove_renames_and_deletes_without_a_named_backup() {
    let vault = update_vault();

    let ui = TapUi::new(vec![], vec![]);
    let report = run_uninstall(&ui, vault.path()).expect("remove must succeed");

    assert!(report.removed);
    for scope in [".opencode", ".tepochcalli", "opencode.json"] {
        assert!(!vault.path().join(scope).exists(), "{scope} was removed");
    }
    // User content survives by construction.
    assert_eq!(read(vault.path(), "AGENTS.md"), "# AGENTS old\n");
    assert_eq!(read(vault.path(), "00-resources/nota.md"), "# mine\n");
    assert_eq!(read(vault.path(), "10-templates/mia.md"), "# my template\n");
    assert_eq!(
        read(vault.path(), ".obsidian/app.json"),
        "{\"theme\": \"dark\"}\n"
    );
    no_staging_or_bak(vault.path());
}

#[test]
fn remove_cancelled_before_moving_keeps_every_scope() {
    let vault = update_vault();

    let err = run_uninstall(&CancellingUi::default(), vault.path())
        .expect_err("a cancelled remove aborts typed");

    assert!(matches!(err, WizardError::UserAborted), "got: {err:?}");
    for scope in [".opencode", ".tepochcalli", "opencode.json"] {
        assert!(vault.path().join(scope).exists(), "{scope} survives");
    }
    no_staging_or_bak(vault.path());
}

#[test]
fn stale_staging_is_discarded_at_the_start_of_an_operation() {
    let vault = tmp();
    write_rel(vault.path(), "nota.md", "# mine\n");
    write_rel(vault.path(), &format!("{STAGING_DIR}/old.md"), "# stale\n");

    let staging = staging::open(vault.path()).expect("staging");

    assert!(!vault.path().join(STAGING_DIR).join("old.md").exists());
    assert!(staging.starts_with(vault.path()));
}

#[test]
fn publish_failure_is_typed_and_never_falls_back_to_a_copy() {
    let vault = tmp();
    write_rel(
        vault.path(),
        ".tepochcalli/pyproject.toml/trap.md",
        "trap\n",
    );
    let staging = staging::open(vault.path()).expect("staging");
    write_rel(&staging, ".tepochcalli/pyproject.toml", "new\n");

    let err = staging::publish(&staging, vault.path(), PublishMode::Replace, None)
        .expect_err("renaming a file over a non-empty dir fails");

    assert!(
        matches!(err, WizardError::DiskFull | WizardError::PermissionDenied),
        "typed filesystem failure, got: {err:?}"
    );
    assert!(
        vault
            .path()
            .join(".tepochcalli/pyproject.toml/trap.md")
            .is_file(),
        "the destination dir is untouched (no copy fallback)"
    );
    staging::close(&staging).expect("close staging");
    no_staging_or_bak(vault.path());
}

/// Trampa U3 a mitad de publicación: el rename falla tipado, el rollback
/// restaura los 2 configs y el staging se purga (el backup U1 queda).
#[test]
fn u3_publish_failure_restores_both_configs() {
    let vault = update_vault();
    let payload = update_payload();
    let before_toml = read(vault.path(), ".tepochcalli/tepochcalli.toml");
    let before_json = read(vault.path(), "opencode.json");
    // Trampa determinista: el payload trae `.tepochcalli/pyproject.toml`
    // como fichero y el vault lo tiene como DIRECTORIO (el rename falla).
    std::fs::remove_file(vault.path().join(".tepochcalli/pyproject.toml"))
        .expect("remove fixture file");
    std::fs::create_dir_all(vault.path().join(".tepochcalli/pyproject.toml")).expect("trap dir");
    write_rel(
        vault.path(),
        ".tepochcalli/pyproject.toml/hijo.md",
        "trampa\n",
    );
    let proc = FakeProc::scripted([]);
    let http = FakeHttp::new(HashMap::new());
    let (deps, ui) = update_deps_ui(&proc, &http);

    let err = run_update(&FakePayload::new(payload.path()), &ui, vault.path(), &deps)
        .expect_err("el Update fallido no puede salir 0");

    assert!(
        matches!(err, WizardError::DiskFull | WizardError::PermissionDenied),
        "fallo tipado de publicación, got: {err:?}"
    );
    assert_eq!(
        read(vault.path(), ".tepochcalli/tepochcalli.toml"),
        before_toml
    );
    assert_eq!(read(vault.path(), "opencode.json"), before_json);
    assert_eq!(backup_dirs(vault.path()).len(), 1, "el backup U1 sobrevive");
    no_staging_or_bak(vault.path());
}

#[test]
fn update_scopes_pin_the_three_managed_paths() {
    assert_eq!(
        UPDATE_SCOPES,
        [".opencode", ".tepochcalli", "opencode.json"]
    );
    for excluded in [
        ".tepochcalli/venv",
        ".tepochcalli/db",
        ".tepochcalli/models",
        ".tepochcalli/bin",
        ".tepochcalli/tepochcalli.toml",
    ] {
        assert!(
            UPDATE_EXCLUDES.contains(&excluded),
            "MODEL_DIR y el runtime vivo quedan fuera de U3: {excluded}"
        );
    }
    assert_eq!(UPDATE_BACKUP_PREFIX, ".tepochcalli-backup-");
}

#[test]
fn backup_configs_copies_exactly_two_files_with_private_mode() {
    let vault = update_vault();

    let saved = backup_configs(vault.path())
        .expect("backup U1")
        .expect("hay configs que guardar");

    assert!(saved.dir.starts_with(vault.path()));
    assert!(saved
        .dir
        .file_name()
        .expect("backup name")
        .to_string_lossy()
        .starts_with(UPDATE_BACKUP_PREFIX));
    assert!(saved.had_config && saved.had_opencode);
    let mut names: Vec<String> = std::fs::read_dir(&saved.dir)
        .expect("backup readable")
        .map(|entry| {
            entry
                .expect("backup entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    assert_eq!(names, ["opencode.json", "tepochcalli.toml"]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        for name in names {
            let mode = std::fs::metadata(saved.dir.join(name))
                .expect("backup file")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600, "el backup lleva la api_key: 600");
        }
    }
    // Rollback directo: pisa los vivos y los deja byte-idénticos.
    std::fs::write(vault.path().join("opencode.json"), "{}\n").expect("pisar json");
    rollback_update(vault.path(), Some(&saved));
    assert_eq!(
        read(vault.path(), "opencode.json"),
        "{\"mcp\": {\"servers\": {\"otro-server\": {}}}}\n"
    );
}

#[test]
fn stage_tree_ignores_out_of_scope_and_excluded_entries() {
    let payload = update_payload();
    let staging = tmp();

    tepochcalli::adapters::payload::stage_tree(
        payload.path(),
        staging.path(),
        &UPDATE_SCOPES,
        &tepochcalli::UPDATE_EXCLUDES,
        None,
    )
    .expect("stage");

    assert!(!staging.path().join("AGENTS.md").exists());
    assert!(staging.path().join("opencode.json").is_file());
    assert!(staging
        .path()
        .join(".opencode/agents/kukulkan.md")
        .is_file());
    assert!(staging.path().join(".tepochcalli/pyproject.toml").is_file());
    assert!(!staging.path().join("00-resources/no-viaja.md").exists());
    assert!(!staging.path().join(".tepochcalli/venv").exists());
    assert!(!staging
        .path()
        .join(".tepochcalli/tepochcalli.toml")
        .exists());
    assert!(!staging.path().join(".tepochcalli/models/evil").exists());
}

/// L2-8 (ancestro): un directorio del vault ya enlazado fuera hace que
/// `create_dir_all`/`rename` escriban fuera; el publish lo rechaza ANTES de
/// tocar el destino.
#[cfg(unix)]
#[test]
fn publish_rejects_a_symlinked_parent_and_writes_nothing_outside() {
    use std::os::unix::fs::symlink;

    let vault = tmp();
    let outside = tmp();
    symlink(outside.path(), vault.path().join(".tepochcalli")).expect("symlink parent");
    let staging = staging::open(vault.path()).expect("staging");
    write_rel(&staging, ".tepochcalli/uv.lock", "lock\n");

    let err = staging::publish(&staging, vault.path(), PublishMode::Merge, None)
        .expect_err("un padre enlazado escribiría fuera del vault");

    assert!(matches!(err, WizardError::PayloadCorrupt), "got: {err:?}");
    assert!(
        !outside.path().join("uv.lock").exists(),
        "nada se escribe fuera del vault"
    );
}

/// L2-8 (destino): un enlace COLGANTE en la ruta destino no se sigue —
/// `fs::rename` sobre él lo sustituiría, pero el publish lo rechaza igual.
#[cfg(unix)]
#[test]
fn publish_rejects_a_dangling_symlink_at_the_target_path() {
    use std::os::unix::fs::symlink;

    let vault = tmp();
    let outside = tmp();
    let trap = outside.path().join("trap.md");
    symlink(&trap, vault.path().join("nota.md")).expect("dangling symlink");
    let staging = staging::open(vault.path()).expect("staging");
    write_rel(&staging, "nota.md", "mio\n");

    let err = staging::publish(&staging, vault.path(), PublishMode::Merge, None)
        .expect_err("un destino enlazado no se sigue");

    assert!(matches!(err, WizardError::PayloadCorrupt), "got: {err:?}");
    assert!(!trap.exists(), "el enlace colgante no se materializa fuera");
}
