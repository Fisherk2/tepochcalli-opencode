//! I5 structural verification (split from `phase8.rs`, S3): the artifacts the
//! harness needs to start `tepochcalli-rag`, checked in Rust without spawning
//! a process. The merge side stays in `phase8.rs`; both halves share its
//! managed-entry constants.

use std::path::Path;

use crate::domain::error::stash_phase_detail;
use crate::domain::WizardError;

use super::phase8::{CONTRACT_ROOT_ENV, MANAGED_RAG, MODEL_DIR_ENV, OPENCODE_JSON};
use super::text::config_value;

/// A failed structural check: typed failure plus the reason in the panel's
/// `detail:` (the user sees which artifact is missing, not just a 42).
fn verify_failed(detail: &str) -> WizardError {
    stash_phase_detail("I5 verification failed".to_string(), detail);
    WizardError::PhaseFailed
}

/// The managed `mcp.servers.tepochcalli-rag` entry the harness will read.
fn check_mcp_entry(vault: &Path) -> Result<(), WizardError> {
    let path = vault.join(OPENCODE_JSON);
    let body = std::fs::read_to_string(&path)
        .map_err(|err| verify_failed(&format!("{OPENCODE_JSON}: {err}")))?;
    let doc: serde_json::Value = serde_json::from_str(&body)
        .map_err(|err| verify_failed(&format!("{OPENCODE_JSON}: {err}")))?;
    let entry = doc
        .get("mcp")
        .and_then(|mcp| mcp.get("servers"))
        .and_then(|servers| servers.get(MANAGED_RAG))
        .ok_or_else(|| verify_failed(&format!("{OPENCODE_JSON}: no mcp.servers.{MANAGED_RAG}")))?;
    let command = entry
        .get("command")
        .and_then(|value| value.as_array())
        .ok_or_else(|| {
            verify_failed(&format!(
                "{OPENCODE_JSON}: {MANAGED_RAG}.command is not an array"
            ))
        })?;
    let flag_is = |index: usize, expected: &str| command[index].as_str() == Some(expected);
    if command.len() < 4
        || command[0].as_str() != Some(super::phase8::mcp_python_command())
        || !flag_is(1, "-P")
        || !flag_is(2, "-m")
        || !flag_is(3, "tepochcalli_mcp")
    {
        return Err(verify_failed(&format!(
            "{OPENCODE_JSON}: {MANAGED_RAG}.command does not run `python -P -m tepochcalli_mcp`"
        )));
    }
    if entry.get("cwd").and_then(|value| value.as_str()).is_none() {
        return Err(verify_failed(&format!(
            "{OPENCODE_JSON}: {MANAGED_RAG}.cwd is missing"
        )));
    }
    let environment = entry
        .get("environment")
        .and_then(|value| value.as_object())
        .ok_or_else(|| {
            verify_failed(&format!(
                "{OPENCODE_JSON}: {MANAGED_RAG}.environment is not an object"
            ))
        })?;
    if environment
        .get(CONTRACT_ROOT_ENV)
        .and_then(|value| value.as_str())
        .is_none()
    {
        return Err(verify_failed(&format!(
            "{OPENCODE_JSON}: {MANAGED_RAG}.environment lacks {CONTRACT_ROOT_ENV}"
        )));
    }
    if environment
        .get(MODEL_DIR_ENV)
        .and_then(|value| value.as_str())
        .is_none()
    {
        return Err(verify_failed(&format!(
            "{OPENCODE_JSON}: {MANAGED_RAG}.environment lacks {MODEL_DIR_ENV}"
        )));
    }
    Ok(())
}

/// The interpreter the registered command names, present and executable.
fn check_interpreter(vault: &Path) -> Result<(), WizardError> {
    let relative = super::phase8::mcp_python_command();
    let python = vault.join(relative);
    if !python.is_file() {
        return Err(verify_failed(&format!("{relative}: missing")));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&python)
            .map_err(|err| verify_failed(&format!("{relative}: {err}")))?
            .permissions()
            .mode();
        if mode & 0o111 == 0 {
            return Err(verify_failed(&format!("{relative}: not executable")));
        }
    }
    Ok(())
}

/// `tepochcalli_mcp` inside the venv's `site-packages` (POSIX
/// `lib/python*/site-packages`, Windows `Lib/site-packages`). The wizard
/// installs the payload project EDITABLE (`uv sync --frozen` without
/// `--no-editable`): there is no physical package dir, only the editable
/// dist-info (`top_level.txt`) and the `__editable__.*` finder whose
/// `MAPPING` points at the `mcp/` source tree. Either layout provides
/// the package; absence in both is a hard failure with the searched
/// paths.
fn check_package(vault: &Path) -> Result<(), WizardError> {
    const PACKAGE: &str = "tepochcalli_mcp";
    let venv = vault
        .join(super::installer::RUNTIME_DIR)
        .join(super::installer::VENV_DIR_NAME);
    let mut searched: Vec<std::path::PathBuf> = vec![venv.join("Lib").join("site-packages")];
    if let Ok(entries) = std::fs::read_dir(venv.join("lib")) {
        let mut libs: Vec<std::path::PathBuf> =
            entries.flatten().map(|entry| entry.path()).collect();
        libs.sort();
        searched.extend(libs.into_iter().map(|lib| lib.join("site-packages")));
    }
    let mut found: Vec<String> = Vec::new();
    for site_packages in &searched {
        if site_packages.join(PACKAGE).is_dir() {
            return Ok(());
        }
        if editable_lists_package(site_packages, PACKAGE, &mut found) {
            return Ok(());
        }
    }
    let searched = searched
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let found = if found.is_empty() {
        "(none)".to_string()
    } else {
        found.join(", ")
    };
    Err(verify_failed(&format!(
        "{}: {PACKAGE} not found under site-packages; searched [{searched}]; \
         found [{found}]; expected a physical {PACKAGE}/ dir or an editable \
         install listing {PACKAGE} (dist-info top_level.txt or __editable__ \
         finder MAPPING)",
        super::installer::VENV_DIR_NAME
    )))
}

/// Editable proof in one `site-packages`: a dist-info whose `top_level.txt`
/// lists `package`, or an `__editable__.*_finder.py` whose `MAPPING` maps
/// it. Relevant entry names are collected for the failure detail.
fn editable_lists_package(site_packages: &Path, package: &str, found: &mut Vec<String>) -> bool {
    let Ok(entries) = std::fs::read_dir(site_packages) else {
        return false;
    };
    let mut paths: Vec<std::path::PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort();
    let mut listed = false;
    for path in paths {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        if name.starts_with("__editable__")
            || name.contains(package)
            || name.contains("tepochcalli")
        {
            found.push(name.clone());
        }
        if name.ends_with(".dist-info") {
            let top_level = path.join("top_level.txt");
            if let Ok(body) = std::fs::read_to_string(&top_level) {
                if body.lines().any(|line| line.trim() == package) {
                    listed = true;
                }
            }
        } else if name.starts_with("__editable__") && name.ends_with(".py") {
            if let Ok(body) = std::fs::read_to_string(&path) {
                if finder_mapping_contains(&body, package) {
                    listed = true;
                }
            }
        }
    }
    listed
}

/// `true` when the finder's `MAPPING = {...}` has `package` as a key.
fn finder_mapping_contains(body: &str, package: &str) -> bool {
    let Some(start) = body.find("MAPPING") else {
        return false;
    };
    let rest = &body[start..];
    let Some(open) = rest.find('{') else {
        return false;
    };
    let rest = &rest[open + 1..];
    let Some(close) = rest.find('}') else {
        return false;
    };
    rest[..close].split(',').any(|pair| {
        let key = pair
            .split(':')
            .next()
            .unwrap_or_default()
            .trim()
            .trim_matches(|c| c == '\'' || c == '"');
        key == package
    })
}

/// The runtime config the registered server loads (`provider` is its anchor).
/// TD-92: a local `cuda*` device over a CPU torch extra is also a failed
/// verification — never a green install with a device the wheel cannot run.
fn check_runtime_config(vault: &Path) -> Result<(), WizardError> {
    const CONFIG: &str = "tepochcalli.toml";
    let path = super::embedder_menu::config_path(vault);
    let body = std::fs::read_to_string(&path).map_err(|err| {
        verify_failed(&format!(
            "{}/{CONFIG}: {err}",
            super::installer::RUNTIME_DIR
        ))
    })?;
    let Some(provider) = config_value(&body, "provider") else {
        return Err(verify_failed(&format!(
            "{}/{CONFIG}: no `provider` line",
            super::installer::RUNTIME_DIR
        )));
    };
    if provider == "local" {
        let device = config_value(&body, "device");
        let extra = super::installed_extra::effective_extra(vault);
        if super::installed_extra::device_extra_incompatible(device.as_deref(), extra) {
            return Err(verify_failed(&format!(
                "{}/{CONFIG}: device `{}` requires a CUDA/ROCm torch build but the installed \
                 torch is the `cpu` extra; {}",
                super::installer::RUNTIME_DIR,
                device.as_deref().unwrap_or_default(),
                super::installed_extra::DEVICE_REMEDY
            )));
        }
    }
    Ok(())
}

/// `index-meta.json` is optional (path 5 has no index) but must be readable.
fn check_index_meta(vault: &Path) -> Result<(), WizardError> {
    let path = super::phase7::index_meta_path(vault);
    if !path.exists() {
        return Ok(());
    }
    std::fs::read_to_string(&path)
        .map(|_| ())
        .map_err(|err| verify_failed(&format!("index-meta.json: {err}")))
}

/// I5 verification without a subprocess: milliseconds, no venv import.
pub fn verify_installation(vault: &Path) -> Result<(), WizardError> {
    check_mcp_entry(vault)?;
    check_interpreter(vault)?;
    check_package(vault)?;
    check_runtime_config(vault)?;
    check_index_meta(vault)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Vault with the artifacts I4/I3 leave: interpreter, package in
    /// `site-packages` and runtime config.
    fn installed_vault() -> tempfile::TempDir {
        let vault = tempfile::tempdir().expect("tempdir");
        let python = vault
            .path()
            .join(super::super::phase8::mcp_python_command());
        std::fs::create_dir_all(python.parent().expect("venv bin")).expect("venv dir");
        std::fs::write(&python, b"python").expect("python fixture");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&python, std::fs::Permissions::from_mode(0o755))
                .expect("ejecutable");
        }
        let package = vault
            .path()
            .join(super::super::installer::RUNTIME_DIR)
            .join(super::super::installer::VENV_DIR_NAME)
            .join("lib/python3.13/site-packages/tepochcalli_mcp");
        std::fs::create_dir_all(&package).expect("site-packages");
        let config = super::super::embedder_menu::config_path(vault.path());
        std::fs::write(config, "[embedding]\nprovider = \"none\"\n").expect("config");
        let entry = super::super::phase8::expected_rag_entry(
            super::super::phase8::merged_environment(None).expect("env"),
            serde_json::json!({"execution": super::super::phase8::EXECUTION_TIMEOUT_MS}),
        );
        let doc = serde_json::json!({"mcp": {"servers": {MANAGED_RAG: entry}}});
        std::fs::write(
            vault.path().join(OPENCODE_JSON),
            serde_json::to_vec_pretty(&doc).expect("json"),
        )
        .expect("opencode.json");
        vault
    }

    /// Converts the physical fixture into the editable layout `uv sync --frozen` leaves:
    /// with no physical package dir; dist-info with `top_level.txt`, `.pth` and a finder whose `MAPPING` points to the source
    /// tree. With `lists_mcp` false the artifacts exist but name
    /// only `tepochcalli_flow`.
    fn make_editable(vault: &Path, lists_mcp: bool) {
        let runtime = vault
            .join(super::super::installer::RUNTIME_DIR)
            .join(super::super::installer::VENV_DIR_NAME);
        let site = runtime.join("lib/python3.13/site-packages");
        std::fs::remove_dir_all(site.join("tepochcalli_mcp")).expect("out the physical dir");
        let flow_src = vault
            .join(super::super::installer::RUNTIME_DIR)
            .join("flow/tepochcalli_flow");
        let mcp_src = vault
            .join(super::super::installer::RUNTIME_DIR)
            .join("mcp/tepochcalli_mcp");
        std::fs::create_dir_all(&flow_src).expect("flow src");
        std::fs::create_dir_all(&mcp_src).expect("mcp src");
        let dist_info = site.join("tepochcalli_flow-0.1.0.dist-info");
        std::fs::create_dir_all(&dist_info).expect("dist-info");
        let mut top_level = "tepochcalli_flow\n".to_string();
        if lists_mcp {
            top_level.push_str("tepochcalli_mcp\n");
        }
        std::fs::write(dist_info.join("top_level.txt"), top_level).expect("top_level.txt");
        std::fs::write(
            site.join("__editable__.tepochcalli_flow-0.1.0.pth"),
            "import __editable___tepochcalli_flow_0_1_0_finder\n",
        )
        .expect(".pth editable");
        let mut mapping = format!("'tepochcalli_flow': '{}'", flow_src.display());
        if lists_mcp {
            mapping.push_str(&format!(", 'tepochcalli_mcp': '{}'", mcp_src.display()));
        }
        std::fs::write(
            site.join("__editable___tepochcalli_flow_0_1_0_finder.py"),
            format!("MAPPING = {{{mapping}}}\n"),
        )
        .expect("finder editable");
    }

    fn verify_error(vault: &Path) -> (WizardError, String) {
        let _ = crate::domain::error::take_phase_detail();
        let err = super::verify_installation(vault).expect_err("verification fails");
        let detail = crate::domain::error::take_phase_detail().expect("detalle");
        (err, detail.tail)
    }

    #[test]
    fn verify_installation_accepts_the_artifacts_the_installer_leaves() {
        let vault = installed_vault();
        super::verify_installation(vault.path()).expect("everything present ⇒ ok");
        // The index sidecar is optional and, if it exists, must be readable.
        let meta = super::super::phase7::index_meta_path(vault.path());
        std::fs::create_dir_all(meta.parent().expect("db dir")).expect("db dir");
        std::fs::write(&meta, b"{\"model\":null,\"dims\":null}\n").expect("index-meta");
        super::verify_installation(vault.path()).expect("index-meta legible ⇒ ok");
    }

    #[test]
    fn verify_installation_accepts_the_editable_layout_uv_sync_leaves() {
        let vault = installed_vault();
        make_editable(vault.path(), true);
        super::verify_installation(vault.path())
            .expect("the editable layout (dist-info + finder) also verifies");
    }

    #[test]
    fn verify_installation_rejects_editable_artifacts_without_the_package() {
        let vault = installed_vault();
        make_editable(vault.path(), false);
        let (err, tail) = verify_error(vault.path());
        assert_eq!(err, WizardError::PhaseFailed);
        assert!(
            tail.contains("tepochcalli_mcp not found under site-packages"),
            "{tail}"
        );
        assert!(tail.contains("site-packages"), "rutas buscadas: {tail}");
        assert!(
            tail.contains("tepochcalli_flow-0.1.0.dist-info"),
            "entradas encontradas: {tail}"
        );
        assert!(tail.contains("__editable__"), "finder encontrado: {tail}");
        assert!(tail.contains("expected"), "what was expected: {tail}");
    }

    /// `(name, document damage, reason fragment)`.
    type EntryCase = (&'static str, fn(&mut serde_json::Value), &'static str);

    #[test]
    fn verify_installation_rejects_an_entry_the_harness_cannot_start() {
        let cases: [EntryCase; 8] = [
            (
                "no managed entry",
                |doc| {
                    doc["mcp"]["servers"] = serde_json::json!({});
                },
                "no mcp.servers",
            ),
            (
                "command with no `-m`",
                |doc| {
                    doc["mcp"]["servers"][MANAGED_RAG]["command"] = serde_json::json!(["python"]);
                },
                "does not run",
            ),
            (
                "command with no `-P`",
                |doc| {
                    doc["mcp"]["servers"][MANAGED_RAG]["command"] = serde_json::json!([
                        super::super::phase8::mcp_python_command(),
                        "-m",
                        "tepochcalli_mcp"
                    ]);
                },
                "python -P -m tepochcalli_mcp",
            ),
            (
                "`-P` after the module is inert",
                |doc| {
                    doc["mcp"]["servers"][MANAGED_RAG]["command"] = serde_json::json!([
                        super::super::phase8::mcp_python_command(),
                        "-m",
                        "tepochcalli_mcp",
                        "-P"
                    ]);
                },
                "python -P -m tepochcalli_mcp",
            ),
            (
                "wrong interpreter",
                |doc| {
                    doc["mcp"]["servers"][MANAGED_RAG]["command"] =
                        serde_json::json!(["python", "-P", "-m", "tepochcalli_mcp"]);
                },
                "does not run",
            ),
            (
                "no cwd",
                |doc| {
                    let entry = doc["mcp"]["servers"][MANAGED_RAG]
                        .as_object_mut()
                        .expect("entry");
                    entry.remove("cwd");
                },
                ".cwd is missing",
            ),
            (
                "no TEPOCHCALLI_ROOT",
                |doc| {
                    doc["mcp"]["servers"][MANAGED_RAG]["environment"] = serde_json::json!({});
                },
                "lacks TEPOCHCALLI_ROOT",
            ),
            (
                "no MODEL_DIR",
                |doc| {
                    doc["mcp"]["servers"][MANAGED_RAG]["environment"] =
                        serde_json::json!({"TEPOCHCALLI_ROOT": "."});
                },
                "lacks MODEL_DIR",
            ),
        ];
        for (name, damage, expected) in cases {
            let vault = installed_vault();
            let path = vault.path().join(OPENCODE_JSON);
            let mut doc: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&path).expect("read")).expect("parse");
            damage(&mut doc);
            std::fs::write(&path, serde_json::to_vec(&doc).expect("json")).expect("write");
            let (err, tail) = verify_error(vault.path());
            assert_eq!(err, WizardError::PhaseFailed, "case: {name}");
            assert!(tail.contains(expected), "case {name}: {tail}");
        }
    }

    /// TD-92: verify is the last FS gate before success — a local `cuda*`
    /// device over a CPU torch extra fails typed with the single remedy;
    /// GPU extras (fake dist-info) and cpu devices pass untouched.
    #[test]
    fn verify_rejects_cuda_device_over_cpu_torch_only() {
        fn with_toml_and_torch(toml: &str, dist_info: Option<&str>) -> tempfile::TempDir {
            let vault = installed_vault();
            std::fs::write(super::super::embedder_menu::config_path(vault.path()), toml)
                .expect("config");
            if let Some(dist) = dist_info {
                let site = vault
                    .path()
                    .join(".tepochcalli/venv/lib/python3.13/site-packages");
                std::fs::create_dir_all(site.join(dist)).expect("dist-info");
            }
            vault
        }
        let local = |device: &str| {
            format!("[embedding]\nprovider = \"local\"\nmodel = \"m\"\ndevice = \"{device}\"\n")
        };
        // cuda* + cpu torch ⇒ typed failure naming the remedy.
        let vault = with_toml_and_torch(&local("cuda"), Some("torch-2.14.1+cpu.dist-info"));
        let (err, tail) = verify_error(vault.path());
        assert_eq!(err, WizardError::PhaseFailed);
        assert!(tail.contains("requires a CUDA/ROCm torch"), "{tail}");
        assert!(
            tail.contains("uvx tepochcalli config embedder"),
            "single remedy: {tail}"
        );
        // cuda + capable fake GPU extras ⇒ pass.
        for dist in [
            "torch-2.14.1+cu130.dist-info",
            "torch-2.14.1+rocm7.14.dist-info",
        ] {
            let vault = with_toml_and_torch(&local("cuda:1"), Some(dist));
            super::verify_installation(vault.path()).expect("GPU extra verifies");
        }
        // cpu device over cpu torch (and no-device local) ⇒ pass.
        let vault = with_toml_and_torch(&local("cpu"), Some("torch-2.14.1+cpu.dist-info"));
        super::verify_installation(vault.path()).expect("cpu device verifies");
        // Non-local provider: a stray device line is not a local load.
        let vault = with_toml_and_torch(
            "[embedding]\nprovider = \"none\"\ndevice = \"cuda\"\n",
            Some("torch-2.14.1+cpu.dist-info"),
        );
        super::verify_installation(vault.path()).expect("provider none verifies");
    }

    #[test]
    fn verify_installation_rejects_missing_artifacts() {
        // Absent interpreter.
        let vault = installed_vault();
        std::fs::remove_file(
            vault
                .path()
                .join(super::super::phase8::mcp_python_command()),
        )
        .expect("remove python");
        let (err, tail) = verify_error(vault.path());
        assert_eq!(err, WizardError::PhaseFailed);
        assert!(tail.contains("python: missing"), "{tail}");

        // Absent package (the interpreter stays in place).
        let vault = installed_vault();
        let site = vault
            .path()
            .join(super::super::installer::RUNTIME_DIR)
            .join(super::super::installer::VENV_DIR_NAME)
            .join("lib/python3.13/site-packages");
        std::fs::remove_dir_all(&site).expect("remove site-packages");
        let (_, tail) = verify_error(vault.path());
        assert!(tail.contains("tepochcalli_mcp not found"), "{tail}");

        // Absent runtime config.
        let vault = installed_vault();
        std::fs::remove_file(super::super::embedder_menu::config_path(vault.path()))
            .expect("remove config");
        let (_, tail) = verify_error(vault.path());
        assert!(tail.contains("tepochcalli.toml"), "{tail}");
    }
}
