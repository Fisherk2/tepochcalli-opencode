//! Update U1–U5 end to end: the binary backs up the 2 configs, merges
//! `opencode.json`, publishes the 2 managed trees, and leaves `AGENTS.md`,
//! `MODEL_DIR` and user content alone. Two runs leave two backups.

mod common;

use std::path::Path;
use std::process::Stdio;

use common::backup_dirs;
use common::helpers::bin;
use common::helpers::write_rel;

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().expect("tempdir for the H7 fixtures")
}

fn read(root: &Path, rel: &str) -> String {
    std::fs::read_to_string(root.join(rel)).expect("fixture read")
}

/// Lock real mínimo idéntico en vault y payload (beta.22: delta vacío).
const LOCK: &str = "version = 1\n\n[[package]]\nname = \"tepochcalli-flow\"\nversion = \"0.1.0\"\nsource = { editable = \".\" }\n\n[[package]]\nname = \"huggingface-hub\"\nversion = \"2.6.9\"\n\n[[package]]\nname = \"torch\"\nversion = \"2.15.0+cpu\"\n";

/// Payload fixture: managed trees plus out-of-scope content the update must
/// never copy, plus runtime artifacts U3 must exclude.
fn payload_fixture() -> tempfile::TempDir {
    let dir = tmp();
    write_rel(dir.path(), ".opencode/agents/kukulkan.md", "nuevo agente\n");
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
    write_rel(dir.path(), ".gitignore", "*.bak\n");
    write_rel(dir.path(), "opencode.json", "{\"payload\": true}\n");
    write_rel(dir.path(), "AGENTS.md", "# AGENTS nuevo\n");
    write_rel(dir.path(), "00-resources/ejemplo.md", "# placeholder\n");
    write_rel(dir.path(), "10-templates/base.md", "# plantilla\n");
    write_rel(dir.path(), ".obsidian/app.json", "{}\n");
    dir
}

/// Vault fixture: old payload files + user material + runtime artifacts.
/// Venv present (U4 skips repair), `uv.lock` equal to the payload's and a
/// `none` TOML (U5 skips the sync): the binary stays hermetic. beta.22: the
/// skip also needs the verified venv (torch cpu + MCP package + marker).
fn vault_fixture() -> tempfile::TempDir {
    let dir = tmp();
    write_rel(dir.path(), ".opencode/agents/kukulkan.md", "viejo agente\n");
    write_rel(dir.path(), ".opencode/skills/vieja/SKILL.md", "solo aquí\n");
    write_rel(
        dir.path(),
        ".tepochcalli/pyproject.toml",
        "version = \"0.0.9\"\n",
    );
    write_rel(dir.path(), ".tepochcalli/uv.lock", LOCK);
    write_rel(
        dir.path(),
        ".tepochcalli/tepochcalli.toml",
        "[embedding]\nprovider = \"none\"\n",
    );
    write_rel(dir.path(), ".tepochcalli/.installed-extra", "cpu\n");
    write_rel(
        dir.path(),
        ".tepochcalli/venv/lib/python3.12/site-packages/tepochcalli_mcp/.keep",
        "",
    );
    write_rel(
        dir.path(),
        ".tepochcalli/venv/lib/python3.12/site-packages/torch-2.15.0+cpu.dist-info/METADATA",
        "Name: torch\n",
    );
    write_rel(
        dir.path(),
        ".tepochcalli/tepochcalli.toml.example",
        "old example\n",
    );
    write_rel(dir.path(), ".tepochcalli/venv/bin/python", "fake-python\n");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(
            dir.path().join(".tepochcalli/venv/bin/python"),
            std::fs::Permissions::from_mode(0o755),
        )
        .expect("python ejecutable");
    }
    write_rel(dir.path(), ".tepochcalli/db/chunks.lance", "indice\n");
    write_rel(
        dir.path(),
        ".tepochcalli/models/mine@sha/config.json",
        "{}\n",
    );
    write_rel(dir.path(), ".gitignore", "/venv\n");
    write_rel(
        dir.path(),
        "opencode.json",
        "{\"mcp\": {\"servers\": {\"otro-server\": {}}}}\n",
    );
    write_rel(dir.path(), "AGENTS.md", "# AGENTS viejo\n");
    write_rel(dir.path(), "00-resources/nota.md", "# mi nota\n");
    write_rel(dir.path(), "10-templates/mia.md", "# mi plantilla\n");
    write_rel(dir.path(), ".obsidian/app.json", "{\"theme\": \"dark\"}\n");
    dir
}

fn run_update(vault: &Path, payload: &Path) -> std::process::Output {
    bin()
        .args([
            "update",
            "--vault",
            vault.to_str().expect("utf8 tmp"),
            "--payload",
            payload.to_str().expect("utf8 tmp"),
            "--non-interactive",
        ])
        .stdin(Stdio::null())
        .output()
        .expect("spawn binary")
}

#[test]
fn update_publishes_the_three_managed_paths_and_backs_up_configs() {
    let vault = vault_fixture();
    let payload = payload_fixture();

    let out = run_update(vault.path(), payload.path());
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    // 1. U3 publica las 2 entradas; el `.example` del payload ganó.
    assert_eq!(
        read(vault.path(), ".opencode/agents/kukulkan.md"),
        "nuevo agente\n"
    );
    assert_eq!(
        read(vault.path(), ".tepochcalli/pyproject.toml"),
        "version = \"0.1.0\"\n"
    );
    assert_eq!(
        read(vault.path(), ".tepochcalli/tepochcalli.toml.example"),
        "new example\n"
    );
    // 2. El TOML real lo migra U2 (ADR-031: aquí gana el bloque `[extraction]`
    // comentado; U3 lo sigue excluyendo del payload) y el venv/db no entran.
    let live_toml = read(vault.path(), ".tepochcalli/tepochcalli.toml");
    assert!(
        live_toml.starts_with("[embedding]\nprovider = \"none\"\n"),
        "el cuerpo vivo sobrevive a la migración:\n{live_toml}"
    );
    assert!(
        live_toml.contains("# [extraction]\n"),
        "U2 anexó el bloque comentado:\n{live_toml}"
    );
    assert_eq!(
        read(vault.path(), ".tepochcalli/venv/bin/python"),
        "fake-python\n"
    );
    assert_eq!(
        read(vault.path(), ".tepochcalli/db/chunks.lance"),
        "indice\n"
    );
    assert!(!vault.path().join(".tepochcalli/models/evil").exists());
    // 3. `opencode.json`: merge U2 (usuario + gestionada), no el payload en crudo.
    let merged = read(vault.path(), "opencode.json");
    assert!(
        merged.contains("otro-server"),
        "el usuario sobrevive: {merged}"
    );
    assert!(
        merged.contains("tepochcalli-rag"),
        "la entrada gestionada aparece: {merged}"
    );
    // 4. Fuera de alcance, intacto; y lo que el payload trae fuera de alcance no se copia.
    assert_eq!(read(vault.path(), "AGENTS.md"), "# AGENTS viejo\n");
    assert_eq!(
        read(vault.path(), ".tepochcalli/models/mine@sha/config.json"),
        "{}\n"
    );
    assert_eq!(read(vault.path(), "00-resources/nota.md"), "# mi nota\n");
    assert_eq!(
        read(vault.path(), "10-templates/mia.md"),
        "# mi plantilla\n"
    );
    assert_eq!(
        read(vault.path(), ".obsidian/app.json"),
        "{\"theme\": \"dark\"}\n"
    );
    assert_eq!(
        read(vault.path(), ".opencode/skills/vieja/SKILL.md"),
        "solo aquí\n"
    );
    assert!(!vault.path().join("00-resources/ejemplo.md").exists());
    assert!(!vault.path().join("10-templates/base.md").exists());
    // 5. U1: un backup con exactamente los 2 ficheros.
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
    // 6. Sin staging pendiente ni `.bak`; V-17 nombra el backup.
    assert!(
        !vault.path().join(tepochcalli::STAGING_DIR).exists(),
        "the staging is removed after publishing"
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("update:") && stdout.contains(".tepochcalli-backup-"),
        "el resumen nombra el backup:\n{stdout}"
    );
    // F8: sin panel «Update complete» interno en stderr; el backup se
    // anuncia en la línea stdout de arriba y existe en disco (paso 5).
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !stderr.contains("Update complete"),
        "sin panel de cierre interno (F8):\n{stderr}"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        for name in names {
            let mode = std::fs::metadata(found[0].join(name))
                .expect("backup file")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600, "el backup lleva la api_key: 600");
        }
    }
}

#[test]
fn two_updates_leave_two_backups_and_rewrite_nothing() {
    let vault = vault_fixture();
    let payload = payload_fixture();
    assert_eq!(
        run_update(vault.path(), payload.path()).status.code(),
        Some(0)
    );

    let out = run_update(vault.path(), payload.path());
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("update: 0 files published by staging + rename"),
        "el segundo Update no reescribe:\n{stdout}"
    );
    assert_eq!(
        backup_dirs(vault.path()).len(),
        2,
        "dos Updates ⇒ dos backups (los viejos no se purgan)"
    );
    assert!(
        !vault.path().join(tepochcalli::STAGING_DIR).exists(),
        "sin staging pendiente"
    );
    // ADR-031: con el TOML ya migrado, el segundo Update calla (sin aviso
    // de migración) y no reanexa el bloque.
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        !combined.contains("U2 config migration"),
        "al día ⇒ silencio en el segundo Update:\n{combined}"
    );
}

/// U2 migra el TOML vivo (ADR-031): la línea `api_key` queda byte-idéntica,
/// el cuerpo es el original más el bloque `[extraction]` comentado, y el
/// `.example` sí se refresca. La clave nunca sale en la salida del comando,
/// y el aviso de migración va por log sin valores.
#[test]
fn u2_migrates_the_live_toml_preserving_the_api_key_line() {
    let vault = vault_fixture();
    let payload = payload_fixture();
    let config = "[embedding]\nprovider = \"litellm\"\nmodel = \"qwen3-embedding-8b\"\napi_key = \"sk-test-0123456789abcdef\"\n";
    std::fs::write(vault.path().join(".tepochcalli/tepochcalli.toml"), config)
        .expect("toml con api_key");
    // Vault ya indexado (I5 done): U5 salta también con proveedor externo.
    write_rel(
        vault.path(),
        ".tepochcalli/db/index-meta.json",
        "{\"model\": \"qwen3-embedding-8b\", \"dims\": 1}\n",
    );

    let out = run_update(vault.path(), payload.path());
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let live = read(vault.path(), ".tepochcalli/tepochcalli.toml");
    assert!(
        live.contains("api_key = \"sk-test-0123456789abcdef\"\n"),
        "línea api_key byte-idéntica:\n{live}"
    );
    assert!(
        live.starts_with(config) && live.contains("# [extraction]\n# max_file_bytes = 104857600"),
        "cuerpo migrado exacto (original + bloque comentado):\n{live}"
    );
    assert_eq!(
        read(vault.path(), ".tepochcalli/tepochcalli.toml.example"),
        "new example\n"
    );
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        !combined.contains("sk-test-0123456789abcdef"),
        "la api_key nunca sale en la salida:\n{combined}"
    );
    assert!(
        combined.contains("U2 config migration: added commented [extraction] defaults"),
        "el aviso de migración va por log, sin valores:\n{combined}"
    );
}

/// U3 añade las líneas P5 al `.gitignore` solo si faltan: tras dos Updates
/// cada una aparece exactamente una vez.
#[test]
fn gitignore_lines_are_added_only_once() {
    let vault = vault_fixture();
    let payload = payload_fixture();
    assert_eq!(
        run_update(vault.path(), payload.path()).status.code(),
        Some(0)
    );
    assert_eq!(
        run_update(vault.path(), payload.path()).status.code(),
        Some(0)
    );

    let gitignore = read(vault.path(), ".gitignore");
    assert!(
        gitignore.contains("/venv"),
        "el contenido del usuario sigue: {gitignore}"
    );
    for line in [".tepochcalli-staging*/", ".tepochcalli-backup-*/"] {
        assert_eq!(
            gitignore
                .lines()
                .filter(|owned| owned.trim() == line)
                .count(),
            1,
            "P5 solo si faltaba: {gitignore}"
        );
    }
}

/// H7 es actualizar un workspace INSTALADO: sin runtime el update es un error
/// de uso y no siembra nada (un `install` es lo que instala).
#[test]
fn update_into_a_non_installed_vault_is_a_usage_error() {
    let vault = tmp();
    let payload = payload_fixture();

    let out = run_update(vault.path(), payload.path());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "stderr:\n{stderr}");
    assert!(
        stderr.contains("install"),
        "el error debe guiar al `install`, got:\n{stderr}"
    );
    let entries = std::fs::read_dir(vault.path())
        .expect("vault readable")
        .count();
    assert_eq!(
        entries, 0,
        "el update no siembra nada, got {entries} entradas"
    );
}

/// Un `.tepochcalli/pyproject.toml` sin `[project] version` NO es un workspace
/// instalado para el menú H5 (`installed_version` = None): mismo gate de uso que
/// un vault vacío, exit 2 y nada del payload en el vault.
#[test]
fn update_with_a_versionless_pyproject_is_a_usage_error() {
    let vault = tmp();
    write_rel(
        vault.path(),
        ".tepochcalli/pyproject.toml",
        "[project]\nname = \"tepochcalli-flow\"\n",
    );
    let payload = payload_fixture();

    let out = run_update(vault.path(), payload.path());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "stderr:\n{stderr}");
    assert!(
        stderr.contains("install"),
        "el error debe guiar al `install`, got:\n{stderr}"
    );
    assert!(
        !vault.path().join(".opencode").exists(),
        "el vault no gana ficheros del payload"
    );
}

#[test]
fn update_help_documents_its_flags_and_conflicts_are_usage_errors() {
    let out = bin()
        .args(["update", "--help"])
        .output()
        .expect("spawn binary");
    assert_eq!(out.status.code(), Some(0));
    let text = String::from_utf8_lossy(&out.stdout);
    for flag in ["--vault", "--payload", "--payload-url", "--non-interactive"] {
        assert!(
            text.contains(flag),
            "update --help debe documentar `{flag}`:\n{text}"
        );
    }

    let out = bin()
        .args([
            "update",
            "--payload",
            "/tmp/x",
            "--payload-url",
            "http://127.0.0.1:1/dl",
            "--payload-sha256",
            "0",
        ])
        .stdin(Stdio::null())
        .output()
        .expect("spawn binary");
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("--payload"));

    // URL sin SHA-256 (o al revés) tampoco se adivina.
    let out = bin()
        .args(["update", "--payload-url", "http://127.0.0.1:1/dl"])
        .stdin(Stdio::null())
        .output()
        .expect("spawn binary");
    assert_eq!(out.status.code(), Some(2));
}
