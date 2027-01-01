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

/// Minimal real lock, identical in vault and payload (beta.22: empty delta).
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

    // 1. U3 publishes the 2 entries; the payload's `.example` won.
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
    // 2. U2 migrates the real TOML (ADR-031: here the commented `[extraction]`
    // block wins; U3 keeps excluding it from the payload) and venv/db do not enter.
    let live_toml = read(vault.path(), ".tepochcalli/tepochcalli.toml");
    assert!(
        live_toml.starts_with("[embedding]\nprovider = \"none\"\n"),
        "the live body survives the migration:\n{live_toml}"
    );
    assert!(
        live_toml.contains("# [extraction]\n"),
        "U2 appended the commented block:\n{live_toml}"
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
    // 3. `opencode.json`: U2 merge (user + managed), not the raw payload.
    let merged = read(vault.path(), "opencode.json");
    assert!(
        merged.contains("otro-server"),
        "the user survives: {merged}"
    );
    assert!(
        merged.contains("tepochcalli-rag"),
        "the managed entry appears: {merged}"
    );
    // 4. Out of scope, intact; and what the payload brings out of scope is not copied.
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
    // 5. U1: a backup with exactly the 2 files.
    let found = backup_dirs(vault.path());
    assert_eq!(found.len(), 1, "one backup per Update: {found:?}");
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
    // 6. No pending staging nor `.bak`; V-17 names the backup.
    assert!(
        !vault.path().join(tepochcalli::STAGING_DIR).exists(),
        "the staging is removed after publishing"
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("update:") && stdout.contains(".tepochcalli-backup-"),
        "the summary names the backup:\n{stdout}"
    );
    // F8: no internal "Update complete" panel in stderr; the backup is
    // announced in the stdout line above and exists on disk (step 5).
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !stderr.contains("Update complete"),
        "no internal closing panel (F8):\n{stderr}"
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
            assert_eq!(mode, 0o600, "the backup carries the api_key: 600");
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
        "the second Update does not rewrite:\n{stdout}"
    );
    assert_eq!(
        backup_dirs(vault.path()).len(),
        2,
        "two Updates ⇒ two backups (old ones are not purged)"
    );
    assert!(
        !vault.path().join(tepochcalli::STAGING_DIR).exists(),
        "no pending staging"
    );
    // ADR-031: with the TOML already migrated, the second Update is silent (no
    // migration notice) and does not re-append the block.
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        !combined.contains("U2 config migration"),
        "up to date ⇒ silence on the second Update:\n{combined}"
    );
}

/// U2 migrates the live TOML (ADR-031): the `api_key` line stays byte-identical,
/// the body is the original plus the commented `[extraction]` block, and the
/// `.example` does refresh. The key never appears in the command output,
/// and the migration notice goes via log with no values.
#[test]
fn u2_migrates_the_live_toml_preserving_the_api_key_line() {
    let vault = vault_fixture();
    let payload = payload_fixture();
    let config = "[embedding]\nprovider = \"litellm\"\nmodel = \"qwen3-embedding-8b\"\napi_key = \"sk-test-0123456789abcdef\"\n# Límites por fichero (spec-embeddings.md §Estructura). Claves comentadas:\n# comentario del usuario en español: no tocar\n";
    std::fs::write(vault.path().join(".tepochcalli/tepochcalli.toml"), config)
        .expect("toml with api_key");
    // Already-indexed vault (I5 done): U5 also skips with an external provider.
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
        "byte-identical api_key line:\n{live}"
    );
    // ADR-033: only the exact ES wizard line is translated (whole-line);
    // the rest of the original body — api_key and the user's own Spanish
    // comment included — stays byte-identical, then the block is appended.
    let expected_prefix = config.replace(
        "# Límites por fichero (spec-embeddings.md §Estructura). Claves comentadas:",
        "# Per-file limits (spec-embeddings.md §Structure). Keys shown commented out:",
    );
    assert!(
        live.starts_with(&expected_prefix)
            && live.contains("# [extraction]\n# max_file_bytes = 104857600")
            && live.contains("# comentario del usuario en español: no tocar\n")
            && !live.contains("# Límites por fichero"),
        "exact migrated body (original translated + commented block):\n{live}"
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
        "the api_key never appears in the output:\n{combined}"
    );
    assert!(
        combined.contains("U2 config migration: added commented [extraction] defaults"),
        "the migration notice goes via log, with no values:\n{combined}"
    );
}

/// U3 adds the P5 lines to `.gitignore` only if missing: after two Updates
/// each appears exactly once.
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
        "the user's content remains: {gitignore}"
    );
    for line in [".tepochcalli-staging*/", ".tepochcalli-backup-*/"] {
        assert_eq!(
            gitignore
                .lines()
                .filter(|owned| owned.trim() == line)
                .count(),
            1,
            "P5 only if it was missing: {gitignore}"
        );
    }
}

/// H7 means updating an INSTALLED workspace: with no runtime, update is a usage
/// error and seeds nothing (an `install` is what installs).
#[test]
fn update_into_a_non_installed_vault_is_a_usage_error() {
    let vault = tmp();
    let payload = payload_fixture();

    let out = run_update(vault.path(), payload.path());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "stderr:\n{stderr}");
    assert!(
        stderr.contains("install"),
        "the error must guide to `install`, got:\n{stderr}"
    );
    let entries = std::fs::read_dir(vault.path())
        .expect("vault readable")
        .count();
    assert_eq!(entries, 0, "update seeds nothing, got {entries} entries");
}

/// A `.tepochcalli/pyproject.toml` with no `[project] version` is NOT an installed
/// workspace for the H5 menu (`installed_version` = None): same usage gate as
/// an empty vault, exit 2 and nothing of the payload in the vault.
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
        "the error must guide to `install`, got:\n{stderr}"
    );
    assert!(
        !vault.path().join(".opencode").exists(),
        "the vault gains no payload files"
    );
}

/// Real interpreter on `PATH` (the warm-`.pyc` e2e needs one to compile
/// with; the symlinked venv python of a real vault behaves the same).
#[cfg(unix)]
fn python3_on_path() -> Option<std::path::PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join("python3"))
        .find(|candidate| candidate.is_file())
}

/// S4c: after U5 publishes the payload, the best-effort `compileall`
/// pre-warm leaves warm bytecode next to the payload sources — and never
/// executes them (the MCP fixture would raise, the flow one imports a
/// package the host python does not have).
#[test]
#[cfg(unix)]
fn update_prewarm_leaves_warm_pyc_next_to_payload_sources() {
    let Some(python) = python3_on_path() else {
        println!("skip: no python3 on PATH for the warm-.pyc fixture");
        return;
    };
    let vault = vault_fixture();
    let payload = payload_fixture();
    write_rel(
        payload.path(),
        ".tepochcalli/mcp/tepochcalli_mcp/__init__.py",
        "import torch\nraise RuntimeError('compileall must not execute payload code')\n",
    );
    write_rel(
        payload.path(),
        ".tepochcalli/flow/tepochcalli_flow/__init__.py",
        "import cocoindex\n",
    );
    let venv_python = vault.path().join(".tepochcalli/venv/bin/python");
    std::fs::remove_file(&venv_python).expect("fake python replaced by the real one");
    std::os::unix::fs::symlink(&python, &venv_python).expect("symlink real python3");

    let out = run_update(vault.path(), payload.path());
    assert_eq!(
        out.status.code(),
        Some(0),
        "update succeeds with the pre-warm:\nstderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    for rel in [
        ".tepochcalli/mcp/tepochcalli_mcp",
        ".tepochcalli/flow/tepochcalli_flow",
    ] {
        let cache = vault.path().join(rel).join("__pycache__");
        let warm = std::fs::read_dir(&cache).is_ok_and(|entries| {
            entries
                .flatten()
                .any(|entry| entry.path().extension().is_some_and(|ext| ext == "pyc"))
        });
        assert!(warm, "warm .pyc next to the sources in {cache:?}");
    }
}

/// S5b (ADR-024 Amendment 2026-12-29): Update propagates the payload's
/// top-level `permissions` wholesale (payload wins, array semantics) into
/// an old vault, while the user's own keys and servers survive and the
/// managed `mcp.servers.tepochcalli-rag` entry keeps its imposed timeouts.
#[test]
fn update_refreshes_permissions_from_the_payload_and_preserves_user_keys() {
    let vault = vault_fixture();
    let payload = payload_fixture();
    let payload_permissions = serde_json::json!([
        {"action": "shell", "resource": "export PATH=*", "effect": "deny"},
        {"action": "subagent", "resource": "*", "effect": "ask"},
    ]);
    write_rel(
        payload.path(),
        "opencode.json",
        &serde_json::json!({"permissions": payload_permissions}).to_string(),
    );
    write_rel(
        vault.path(),
        "opencode.json",
        "{\"model\": \"user/model\", \"customKey\": 42, \
         \"permissions\": [{\"action\": \"shell\", \"resource\": \"STALE-MARKER-*\", \"effect\": \"deny\"}], \
         \"mcp\": {\"servers\": {\"otro-server\": {\"type\": \"local\", \"command\": [\"uvx\", \"otro\"]}}}}\n",
    );

    // `XDG_STATE_HOME` points to a file so `init_logging` cannot start: the
    // WARN falls back to `emit_log`, which keeps the whole line on stderr
    // (the logging trail truncates it to 100 cols, cutting the backup path).
    let state = tmp();
    let blocker = state.path().join("blocker");
    std::fs::write(&blocker, b"file, not a directory").expect("blocker fixture");
    let out = bin()
        .args([
            "update",
            "--vault",
            vault.path().to_str().expect("utf8 tmp"),
            "--payload",
            payload.path().to_str().expect("utf8 tmp"),
            "--non-interactive",
        ])
        .env("XDG_STATE_HOME", &blocker)
        .stdin(Stdio::null())
        .output()
        .expect("spawn binary");
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("Update replaced the vault permissions array"),
        "the permissions replacement warning is shown:\n{stderr}"
    );
    assert!(
        stderr.contains(".tepochcalli-backup-"),
        "the warning points at the U1 backup:\n{stderr}"
    );

    let merged = read(vault.path(), "opencode.json");
    assert!(
        !merged.contains("STALE-MARKER"),
        "the stale vault policy is gone (payload wins): {merged}"
    );
    let doc: serde_json::Value = serde_json::from_str(&merged).expect("merged config parses");
    assert_eq!(
        doc["permissions"], payload_permissions,
        "permissions == the payload's, wholesale"
    );
    // Everything else untouched: user keys and custom server survive.
    assert_eq!(doc["model"], "user/model", "user key preserved");
    assert_eq!(doc["customKey"], 42, "user key preserved");
    assert_eq!(
        doc["mcp"]["servers"]["otro-server"]["command"][0], "uvx",
        "custom server preserved"
    );
    // Managed entry correct, incl. the S4a imposed timeouts.
    let timeout = &doc["mcp"]["servers"]["tepochcalli-rag"]["timeout"];
    assert_eq!(timeout["startup"], 180000, "S4a startup imposed");
    assert_eq!(timeout["catalog"], 180000, "S4a catalog imposed");
    assert_eq!(timeout["execution"], 3600000, "execution intact");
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
            "update --help must document `{flag}`:\n{text}"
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

    // A URL with no SHA-256 (or the reverse) is not guessed either.
    let out = bin()
        .args(["update", "--payload-url", "http://127.0.0.1:1/dl"])
        .stdin(Stdio::null())
        .output()
        .expect("spawn binary");
    assert_eq!(out.status.code(), Some(2));
}
