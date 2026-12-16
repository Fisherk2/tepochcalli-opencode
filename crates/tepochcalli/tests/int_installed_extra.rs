//! Enmienda beta.20 (FZ-4): el extra efectivo del venv sobrevive a Update y
//! `config embedder`; sin device (API/none) U5 reutiliza el instalado sin
//! re-sondear ni cobrar un flip diferido en silencio.

mod common;

use std::collections::HashMap;
use std::path::Path;

use common::helpers::write_rel;
use common::{
    cmd_ok, host_16gb, FakeHost, FakeHttp, FakePayload, LogSink, RecordingProc, TapUi, UiEvent,
};
use tepochcalli::application::embedder_menu::{preselect_external_model, preselect_model};
use tepochcalli::application::installed_extra::{
    effective_extra, read_marker, INSTALLED_EXTRA_PATH,
};
use tepochcalli::application::{run_embedder_change, ChangeDeps, ChangeOptions, ChangeOutcome};
use tepochcalli::domain::CancelToken;
use tepochcalli::ports::{GpuInfo, GpuVendor};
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

fn host_nvidia_cc(major: u8, minor: u8) -> FakeHost {
    FakeHost::new(
        Some(16.0),
        Some(16.0),
        Some(100.0),
        vec![GpuInfo {
            name: "nvidia".to_string(),
            vendor: GpuVendor::Nvidia,
            compute_capability: Some((major, minor)),
            gfx_arch: None,
        }],
    )
}

/// Flip decidido: venv cpu + device local cuda + host NVIDIA CC 6.0 (deseado
/// cu126) ⇒ V-19 lo anuncia (`cpu → cu126`) ANTES de la pregunta, U5 sincroniza
/// el destino y graba el marker; el segundo Update ya no re-sondea ni anuncia.
#[test]
fn update_announces_a_decided_flip_before_v19_then_reuses_the_marker() {
    let payload = payload_fixture();
    let vault = vault_fixture(
        "[embedding]\nprovider = \"local\"\nmodel = \"BAAI/bge-m3\"\ndevice = \"cuda\"\n",
        "torch-2.14.1+cpu.dist-info",
    );
    let proc = RecordingProc::scripted([cmd_ok(""), cmd_ok("")]);
    let http = FakeHttp::new(HashMap::new());
    let host = host_nvidia_cc(6, 0);
    let ui = TapUi::new(vec![0], vec![]);
    let deps = UpdateDeps {
        proc: &proc,
        http: &http,
        host: &host,
        non_interactive: false,
    };

    let sink = LogSink::install();
    run_update(&FakePayload::new(payload.path()), &ui, vault.path(), &deps)
        .expect("update con flip anunciado");
    LogSink::uninstall();

    assert_eq!(host.snapshot_count(), 1, "una sola re-sonda en U4");
    let events = ui.events();
    let flip_pos = events
        .iter()
        .position(|event| {
            matches!(
                event,
                UiEvent::Panel { title, body }
                    if title == "Dependencies" && body.contains("cpu → cu126")
            )
        })
        .unwrap_or_else(|| panic!("sin panel de flip: {events:?}"));
    let gate_pos = events
        .iter()
        .position(|event| {
            matches!(event, UiEvent::Panel { body, .. } if body.contains("📦 Dependencies 📦"))
        })
        .unwrap_or_else(|| panic!("sin pantalla V-19: {events:?}"));
    let select_pos = events
        .iter()
        .position(|event| matches!(event, UiEvent::Select { .. }))
        .unwrap_or_else(|| panic!("sin pregunta V-19: {events:?}"));
    assert!(
        flip_pos < gate_pos && gate_pos < select_pos,
        "el flip se anuncia ANTES de la pregunta V-19: {events:?}"
    );
    let gate_body = events
        .iter()
        .find_map(|event| match event {
            UiEvent::Panel { body, .. } if body.contains("📦 Dependencies 📦") => Some(body),
            _ => None,
        })
        .expect("cuerpo V-19");
    assert!(
        gate_body.contains("`uv sync --frozen --no-dev --extra cu126`"),
        "V-19 lista la variante destino: {gate_body}"
    );
    let calls = proc.calls();
    assert_eq!(calls.len(), 2, "sync + import-check: {calls:?}");
    assert!(
        calls[0]
            .args
            .windows(2)
            .any(|pair| pair == ["--extra", "cu126"]),
        "U5 sincroniza el destino anunciado: {:?}",
        calls[0].args
    );
    assert_eq!(marker(vault.path()), "cu126\n");
    let log = sink.text();
    for expected in [
        "U4 start",
        "U4 done elapsed_ms=",
        "U5 start",
        "U5 done elapsed_ms=",
    ] {
        assert!(log.contains(expected), "log sin `{expected}`:\n{log}");
    }

    // El sync real dejaría torch cu126 y el índice (I5 done): segundo Update
    // sin flip, sin re-sonda y sin sync nuevo.
    let site = vault
        .path()
        .join(".tepochcalli/venv/lib/python3.12/site-packages");
    std::fs::remove_dir_all(site.join("torch-2.14.1+cpu.dist-info")).expect("fuera torch cpu");
    std::fs::create_dir_all(site.join("torch-2.14.1+cu126.dist-info")).expect("torch cu126");
    write_rel(
        vault.path(),
        ".tepochcalli/db/index-meta.json",
        "{\"model\":\"BAAI/bge-m3\",\"dims\":1}\n",
    );
    let proc2 = RecordingProc::scripted([]);
    let ui2 = TapUi::new(vec![0], vec![]);
    let deps2 = UpdateDeps {
        proc: &proc2,
        http: &http,
        host: &host,
        non_interactive: false,
    };
    run_update(
        &FakePayload::new(payload.path()),
        &ui2,
        vault.path(),
        &deps2,
    )
    .expect("segundo update sin flip");
    assert_eq!(host.snapshot_count(), 1, "Update ordinario no re-sondea");
    assert!(proc2.calls().is_empty(), "lock igual e I5 done ⇒ sin sync");
    assert!(
        !ui2.panels()
            .iter()
            .any(|(_, body)| body.contains('→') || body.contains("reinstalled")),
        "segundo Update sin flip: {:?}",
        ui2.panels()
    );
    assert_eq!(marker(vault.path()), "cu126\n");
}

/// `config embedder` solo escribe TOML + marker: nunca llama a `run_deps_sync`
/// (ni un `uv sync`) y el marker apunta al extra del nuevo config.
#[test]
fn config_embedder_writes_marker_without_syncing_the_venv() {
    const NEW_MODEL: &str = "BAAI/bge-m3";
    const NEW_SHA: &str = "2222222222222222222222222222222222222222";

    fn change_vault(toml: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("vault fixture");
        write_rel(dir.path(), ".tepochcalli/tepochcalli.toml", toml);
        std::fs::create_dir_all(dir.path().join(".tepochcalli/models")).expect("models dir");
        let site = dir
            .path()
            .join(".tepochcalli/venv/lib/python3.12/site-packages");
        std::fs::create_dir_all(site.join("torch-2.14.1+cu126.dist-info")).expect("dist-info");
        dir
    }
    let confirmed = ChangeOptions { confirm: true };

    // Local cpu: el cambio explícito re-sonda y graba cpu; solo la descarga.
    let local =
        change_vault("[embedding]\nprovider = \"local\"\nmodel = \"old\"\ndevice = \"cpu\"\n");
    preselect_model(local.path(), NEW_MODEL, Some(NEW_SHA), None, &host_16gb());
    let proc = RecordingProc::scripted([cmd_ok("")]);
    let http = FakeHttp::new(HashMap::new());
    let host = host_16gb();
    let ui = TapUi::new(vec![], vec![]);
    let deps = ChangeDeps {
        ui: &ui,
        host: &host,
        proc: &proc,
        http: &http,
        cancel: CancelToken::new(),
        uvx: std::path::PathBuf::from("uvx"),
        non_interactive: true,
    };
    let outcome = run_embedder_change(&deps, local.path(), &confirmed).expect("cambio local");
    assert!(matches!(outcome, ChangeOutcome::Changed(_)), "{outcome:?}");
    let calls = proc.calls();
    assert_eq!(calls.len(), 1, "solo la descarga de C2: {calls:?}");
    assert_eq!(calls[0].program, "uvx");
    assert!(
        !calls
            .iter()
            .any(|call| call.args.iter().any(|arg| arg == "sync")),
        "config embedder nunca sincroniza el venv: {calls:?}"
    );
    assert_eq!(marker(local.path()), "cpu\n");

    // External/API: conserva el efectivo ya instalado (venv cu126), sin spawn.
    let api =
        change_vault("[embedding]\nprovider = \"local\"\nmodel = \"old\"\ndevice = \"cuda\"\n");
    preselect_external_model(
        "openai/text-embedding-3-small",
        None,
        "sk-test",
        None,
        &host_16gb(),
    );
    let proc = RecordingProc::scripted([]);
    let host = host_16gb();
    let ui = TapUi::new(vec![], vec![]);
    let deps = ChangeDeps {
        ui: &ui,
        host: &host,
        proc: &proc,
        http: &http,
        cancel: CancelToken::new(),
        uvx: std::path::PathBuf::from("uvx"),
        non_interactive: true,
    };
    let outcome = run_embedder_change(&deps, api.path(), &confirmed).expect("cambio api");
    assert!(matches!(outcome, ChangeOutcome::Changed(_)), "{outcome:?}");
    assert!(proc.calls().is_empty(), "API no spawnea ni sincroniza");
    assert_eq!(marker(api.path()), "cu126\n");
}
