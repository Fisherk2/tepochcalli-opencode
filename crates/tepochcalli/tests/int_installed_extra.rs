//! Enmienda beta.20 (FZ-4): el extra efectivo del venv sobrevive a Update y
//! `config embedder`; sin device (API/none) U5 reutiliza el instalado sin
//! re-sondear ni cobrar un flip diferido en silencio.

mod common;

use std::collections::HashMap;
use std::path::Path;

use common::helpers::write_rel;
use common::{cmd_ok, FakeHost, FakeHttp, FakePayload, RecordingProc, TapUi};
use tepochcalli::application::installed_extra::{
    effective_extra, read_marker, INSTALLED_EXTRA_PATH,
};
use tepochcalli::{run_update, UpdateDeps};

fn payload_fixture() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("payload fixture");
    write_rel(dir.path(), ".opencode/agents/a.md", "# agente\n");
    write_rel(
        dir.path(),
        ".tepochcalli/pyproject.toml",
        "version = \"0.1.0\"\n",
    );
    write_rel(dir.path(), ".tepochcalli/uv.lock", "lock v2\n");
    write_rel(dir.path(), "opencode.json", "{\"payload\": true}\n");
    dir
}

fn vault_fixture(toml: &str, torch_dist_info: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("vault fixture");
    write_rel(
        dir.path(),
        "opencode.json",
        "{\"mcp\": {\"servers\": {}}}\n",
    );
    write_rel(
        dir.path(),
        ".tepochcalli/pyproject.toml",
        "version = \"0.0.9\"\n",
    );
    write_rel(dir.path(), ".tepochcalli/uv.lock", "lock v1\n");
    write_rel(dir.path(), ".tepochcalli/tepochcalli.toml", toml);
    write_rel(dir.path(), ".tepochcalli/bin/uv", "fake-uv\n");
    write_rel(dir.path(), ".tepochcalli/venv/bin/python", "python\n");
    let site = dir
        .path()
        .join(".tepochcalli/venv/lib/python3.12/site-packages");
    std::fs::create_dir_all(site.join(torch_dist_info)).expect("dist-info");
    std::fs::write(site.join(torch_dist_info).join("METADATA"), "Name: torch\n").expect("torch");
    std::fs::create_dir_all(site.join("tepochcalli_mcp")).expect("paquete mcp");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(
            dir.path().join(".tepochcalli/venv/bin/python"),
            std::fs::Permissions::from_mode(0o755),
        )
        .expect("chmod python");
    }
    dir
}

fn marker(vault: &Path) -> String {
    std::fs::read_to_string(vault.join(INSTALLED_EXTRA_PATH)).unwrap_or_default()
}

/// Campo beta.19 §A: embedder API sin `device` + venv cu126 ⇒ Update sincroniza
/// con `--extra cu126` (no cpu), no anuncia flip y no re-sondea el host.
#[test]
fn update_with_api_without_device_preserves_the_installed_cu126() {
    let payload = payload_fixture();
    let vault = vault_fixture(
        "[embedding]\nprovider = \"litellm\"\nmodel = \"text-embedding-3-small\"\n",
        "torch-2.14.1+cu126.dist-info",
    );
    let proc = RecordingProc::scripted([cmd_ok(""), cmd_ok("")]);
    let http = FakeHttp::new(HashMap::new());
    let host = FakeHost::new(Some(16.0), Some(16.0), Some(100.0), Vec::new());
    let ui = TapUi::new(vec![], vec![]);
    let deps = UpdateDeps {
        proc: &proc,
        http: &http,
        host: &host,
        non_interactive: true,
    };

    run_update(&FakePayload::new(payload.path()), &ui, vault.path(), &deps)
        .expect("update con API y venv cu126");

    let calls = proc.calls();
    assert_eq!(calls.len(), 2, "sync + import-check: {calls:?}");
    assert!(
        calls[0]
            .args
            .windows(2)
            .any(|pair| pair == ["--extra", "cu126"]),
        "conserva la rueda instalada: {:?}",
        calls[0].args
    );
    assert!(
        !calls[0].args.iter().any(|arg| arg == "cpu"),
        "nunca baja cu126 → cpu en silencio: {:?}",
        calls[0].args
    );
    assert_eq!(read_marker(vault.path()), Some("cu126"));
    assert_eq!(marker(vault.path()), "cu126\n");
    assert_eq!(effective_extra(vault.path()), Some("cu126"));
    assert_eq!(
        host.snapshot_count(),
        0,
        "API sin device no re-sondea hardware"
    );
    let panels = ui.panels();
    assert!(
        !panels
            .iter()
            .any(|(_, body)| body.contains('→') || body.contains("reinstalled")),
        "sin flip que anunciar: {panels:?}"
    );
}
