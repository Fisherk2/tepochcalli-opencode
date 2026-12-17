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
use tepochcalli::application::embedder_menu::{
    preselect_choice, preselect_external_model, preselect_model,
};
use tepochcalli::application::installed_extra::{
    effective_extra, read_marker, record_sync, INSTALLED_EXTRA_PATH,
};
use tepochcalli::application::{run_embedder_change, ChangeDeps, ChangeOptions, ChangeOutcome};
use tepochcalli::domain::{CancelToken, EmbedderChoice, WizardError};
use tepochcalli::ports::{GpuInfo, GpuVendor};
use tepochcalli::{run_update, UpdateDeps};

/// Lock mínimo en formato real `[[package]]` (beta.22, Fix 1): raíz
/// editable con bloque dev, un pin que varía (`__HUB__`), las variantes de
/// torch y una raíz dev (`pytest` en el bloque y como paquete).
const LOCK_TEMPLATE: &str = r#"version = 1

[[package]]
name = "tepochcalli-flow"
version = "__ROOT__"
source = { editable = "." }

[package.dev-dependencies]
dev = [
    { name = "pytest" },
]

[[package]]
name = "huggingface-hub"
version = "__HUB__"

[[package]]
name = "torch"
version = "2.15.0"

[[package]]
name = "torch"
version = "2.15.0+cpu"

[[package]]
name = "torch"
version = "2.14.1+cu126"

[[package]]
name = "torch"
version = "2.14.1+cu130"

[[package]]
name = "tqdm"
version = "4.67.1"

[[package]]
name = "pytest"
version = "9.0.0"
"#;

fn lock_text(root: &str, hub: &str) -> String {
    LOCK_TEMPLATE
        .replace("__ROOT__", root)
        .replace("__HUB__", hub)
}

fn payload_fixture() -> tempfile::TempDir {
    payload_with_lock(&lock_text("0.1.0", "2.7.0"))
}

fn payload_with_lock(lock: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("payload fixture");
    write_rel(dir.path(), ".opencode/agents/a.md", "# agente\n");
    write_rel(
        dir.path(),
        ".tepochcalli/pyproject.toml",
        "version = \"0.1.0\"\n",
    );
    write_rel(dir.path(), ".tepochcalli/uv.lock", lock);
    write_rel(dir.path(), "opencode.json", "{\"payload\": true}\n");
    dir
}

fn vault_fixture(toml: &str, dist_infos: &[&str]) -> tempfile::TempDir {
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
    write_rel(
        dir.path(),
        ".tepochcalli/uv.lock",
        &lock_text("0.0.9", "2.6.9"),
    );
    write_rel(dir.path(), ".tepochcalli/tepochcalli.toml", toml);
    write_rel(dir.path(), ".tepochcalli/bin/uv", "fake-uv\n");
    write_rel(dir.path(), ".tepochcalli/venv/bin/python", "python\n");
    let site = dir
        .path()
        .join(".tepochcalli/venv/lib/python3.12/site-packages");
    for dist in dist_infos {
        let entry = site.join(dist);
        std::fs::create_dir_all(&entry).expect("dist-info");
        std::fs::write(entry.join("METADATA"), "Name: torch\n").expect("torch");
    }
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
        &["torch-2.14.1+cu126.dist-info"],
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
        &["torch-2.14.1+cpu.dist-info"],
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
    let gate_pos = events
        .iter()
        .position(|event| {
            matches!(
                event,
                UiEvent::Panel { body, .. }
                    if body.contains("📦 Dependencies 📦") && body.contains("cpu → cu126")
            )
        })
        .unwrap_or_else(|| panic!("V-19 sin el flip en su Screen: {events:?}"));
    let select_pos = events
        .iter()
        .position(|event| matches!(event, UiEvent::Select { .. }))
        .unwrap_or_else(|| panic!("sin pregunta V-19: {events:?}"));
    assert!(
        gate_pos < select_pos,
        "el flip va dentro de la Screen de V-19, antes de la pregunta: {events:?}"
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
    assert!(
        gate_body.contains("reinstalled") && gate_body.contains("large download"),
        "V-19 anuncia el coste cualitativo: {gate_body}"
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

/// F-1: flip decidido por `config embedder` (marker cu126, torch viejo cpu) con
/// `uv.lock` igual e I5 done ⇒ V-19 lo anuncia y U5 ejecuta el sync aunque la
/// guarda normal lo saltaría; el segundo Update no re-sonda ni sincroniza.
#[test]
fn decided_flip_forces_u5_sync_even_with_unchanged_lock_and_i5_done() {
    let payload = payload_fixture();
    let vault = vault_fixture(
        "[embedding]\nprovider = \"local\"\nmodel = \"BAAI/bge-m3\"\ndevice = \"cuda\"\n",
        &["torch-2.14.1+cpu.dist-info"],
    );
    write_rel(
        vault.path(),
        ".tepochcalli/uv.lock",
        &lock_text("0.1.0", "2.7.0"),
    );
    write_rel(
        vault.path(),
        ".tepochcalli/db/index-meta.json",
        "{\"model\":\"BAAI/bge-m3\",\"dims\":1}\n",
    );
    record_sync(vault.path(), "cu126");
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

    run_update(&FakePayload::new(payload.path()), &ui, vault.path(), &deps)
        .expect("flip con lock igual e I5 done");

    let events = ui.events();
    let flip_pos = events
        .iter()
        .position(|event| {
            matches!(
                event,
                UiEvent::Panel { body, .. }
                    if body.contains("📦 Dependencies 📦") && body.contains("cpu → cu126")
            )
        })
        .unwrap_or_else(|| panic!("V-19 sin flip: {events:?}"));
    let select_pos = events
        .iter()
        .position(|event| matches!(event, UiEvent::Select { .. }))
        .expect("pregunta V-19");
    assert!(
        flip_pos < select_pos,
        "flip dentro de V-19 antes de preguntar"
    );
    let calls = proc.calls();
    assert_eq!(calls.len(), 2, "sync forzado + import-check: {calls:?}");
    assert!(
        calls[0]
            .args
            .windows(2)
            .any(|pair| pair == ["--extra", "cu126"]),
        "U5 cobra el extra anunciado: {:?}",
        calls[0].args
    );
    assert_eq!(marker(vault.path()), "cu126\n");
    assert_eq!(host.snapshot_count(), 1);

    // El sync real deja torch cu126: segundo Update sin flip ni sync.
    let site = vault
        .path()
        .join(".tepochcalli/venv/lib/python3.12/site-packages");
    std::fs::remove_dir_all(site.join("torch-2.14.1+cpu.dist-info")).expect("fuera torch cpu");
    std::fs::create_dir_all(site.join("torch-2.14.1+cu126.dist-info")).expect("torch cu126");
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
    assert!(
        proc2.calls().is_empty(),
        "sin flip, lock igual e I5 done ⇒ salta U5"
    );
    assert!(
        !ui2.panels().iter().any(|(_, body)| body.contains('→')),
        "sin flip en el segundo Update: {:?}",
        ui2.panels()
    );
    assert_eq!(host.snapshot_count(), 1, "sin re-sonda");
    assert_eq!(marker(vault.path()), "cu126\n");
}

/// G7: subcasos de `resolve_extra`/flip a través del flujo real de Update.
#[test]
fn update_flip_cases_cover_marker_ambiguity_and_missing_evidence() {
    const TOML_CUDA: &str =
        "[embedding]\nprovider = \"local\"\nmodel = \"BAAI/bge-m3\"\ndevice = \"cuda\"\n";
    type FlipCase<'a> = (
        &'a str,
        Option<&'a str>,
        &'a [&'a str],
        (u8, u8),
        Option<(&'a str, &'a str)>,
        &'a str,
    );
    let cases: [FlipCase<'_>; 4] = [
        (
            "marker cu126 + torch cpu + CC 8.0",
            Some("cu126"),
            &["torch-2.14.1+cpu.dist-info"],
            (8, 0),
            Some(("cpu", "cu130")),
            "cu130",
        ),
        (
            "dist-info ambiguo + marker cu126 + CC 8.0",
            Some("cu126"),
            &["torch-2.14.1+cpu.dist-info", "torch-3.99.0+cu130.dist-info"],
            (8, 0),
            Some(("cu126", "cu130")),
            "cu130",
        ),
        (
            "sin marker ni torch + CC 6.0",
            None,
            &[],
            (6, 0),
            None,
            "cu126",
        ),
        (
            "sin marker + torch cu126 + CC 6.0",
            None,
            &["torch-2.14.1+cu126.dist-info"],
            (6, 0),
            None,
            "cu126",
        ),
    ];
    for (name, mark, dist_infos, cc, expected_flip, expected_extra) in cases {
        let payload = payload_fixture();
        let vault = vault_fixture(TOML_CUDA, dist_infos);
        if let Some(extra) = mark {
            record_sync(vault.path(), extra);
        }
        let proc = RecordingProc::scripted([cmd_ok(""), cmd_ok("")]);
        let http = FakeHttp::new(HashMap::new());
        let host = host_nvidia_cc(cc.0, cc.1);
        let ui = TapUi::new(vec![], vec![]);
        let deps = UpdateDeps {
            proc: &proc,
            http: &http,
            host: &host,
            non_interactive: true,
        };
        run_update(&FakePayload::new(payload.path()), &ui, vault.path(), &deps)
            .unwrap_or_else(|err| panic!("{name}: {err:?}"));
        assert_eq!(host.snapshot_count(), 1, "{name}: una re-sonda");
        let panels = ui.panels();
        match expected_flip {
            Some((from, to)) => {
                let needle = format!("{from} → {to}");
                let panel = panels
                    .iter()
                    .find(|(_, body)| body.contains(&needle))
                    .unwrap_or_else(|| panic!("{name}: sin flip `{needle}`: {panels:?}"));
                assert!(
                    panel.1.contains("reinstalled") && panel.1.contains("large download"),
                    "{name}: coste cualitativo en V-19: {:?}",
                    panel.1
                );
            }
            None => assert!(
                !panels.iter().any(|(_, body)| body.contains('→')),
                "{name}: sin flip esperado: {panels:?}"
            ),
        }
        let calls = proc.calls();
        assert!(
            calls[0]
                .args
                .windows(2)
                .any(|pair| pair == ["--extra", expected_extra]),
            "{name}: sync con --extra {expected_extra}: {:?}",
            calls[0].args
        );
        assert_eq!(read_marker(vault.path()), Some(expected_extra), "{name}");
    }
}

/// G11: Delete D3 vacía el TOML pero preserva marker y venv, sin sync.
#[test]
fn delete_preserves_marker_and_venv_without_spawning() {
    let vault = vault_fixture(
        "[embedding]\nprovider = \"local\"\nmodel = \"BAAI/bge-m3\"\ndevice = \"cpu\"\n",
        &["torch-2.14.1+cu126.dist-info"],
    );
    record_sync(vault.path(), "cu126");
    write_rel(
        vault.path(),
        ".tepochcalli/models/BAAI__bge-m3@sha/config.json",
        "{}\n",
    );
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([]);
    let host = host_16gb();
    let deps = ChangeDeps {
        ui: &ui,
        host: &host,
        proc: &proc,
        http: &http,
        cancel: CancelToken::new(),
        uvx: std::path::PathBuf::from("uvx"),
        non_interactive: true,
    };
    preselect_choice(EmbedderChoice::ConfigureLater, &host_16gb());
    let outcome =
        run_embedder_change(&deps, vault.path(), &ChangeOptions { confirm: true }).expect("delete");
    assert!(matches!(outcome, ChangeOutcome::Deleted(_)), "{outcome:?}");
    assert_eq!(marker(vault.path()), "cu126\n", "marker intacto");
    assert!(
        vault
            .path()
            .join(".tepochcalli/venv/lib/python3.12/site-packages/torch-2.14.1+cu126.dist-info")
            .is_dir(),
        "venv intacto"
    );
    assert!(proc.calls().is_empty(), "delete no sincroniza ni spawnea");
    let body = std::fs::read_to_string(vault.path().join(".tepochcalli/tepochcalli.toml"))
        .expect("toml tras D3");
    assert!(body.contains("provider = \"none\""), "{body}");
}

/// G15: el fallo de U5 deja `U5 failed elapsed_ms=` en el trail (sin `done`).
#[test]
fn u5_failure_logs_failed_elapsed_ms() {
    let payload = payload_fixture();
    let vault = vault_fixture(
        "[embedding]\nprovider = \"litellm\"\nmodel = \"text-embedding-3-small\"\n",
        &["torch-2.14.1+cu126.dist-info"],
    );
    let proc = RecordingProc::scripted([Err(WizardError::PhaseFailed)]);
    let http = FakeHttp::new(HashMap::new());
    let host = FakeHost::new(Some(16.0), Some(16.0), Some(100.0), Vec::new());
    let ui = TapUi::new(vec![], vec![]);
    let deps = UpdateDeps {
        proc: &proc,
        http: &http,
        host: &host,
        non_interactive: true,
    };
    let sink = LogSink::install();
    let err = run_update(&FakePayload::new(payload.path()), &ui, vault.path(), &deps)
        .expect_err("sync fallido");
    LogSink::uninstall();
    assert_eq!(err, WizardError::PhaseFailed);
    let log = sink.text();
    assert!(
        log.contains("U5 failed elapsed_ms="),
        "log sin fallo de U5:\n{log}"
    );
    assert!(!log.contains("U5 done"), "no debe marcar done:\n{log}");
}

/// Vault listo para el no-op de beta.22: torch del extra destino en el venv,
/// marker registrado e `index-meta` presente (I4+I5 por artefacto).
fn skip_ready_vault() -> tempfile::TempDir {
    let vault = vault_fixture(
        "[embedding]\nprovider = \"local\"\nmodel = \"BAAI/bge-m3\"\ndevice = \"cpu\"\n",
        &["torch-2.15.0+cpu.dist-info"],
    );
    record_sync(vault.path(), "cpu");
    write_rel(
        vault.path(),
        ".tepochcalli/db/index-meta.json",
        "{\"model\":\"BAAI/bge-m3\",\"dims\":768}\n",
    );
    vault
}

/// beta.22 (regresión beta.20→beta.21): locks idénticos salvo la versión
/// raíz + venv verificado ⇒ sin select en V‑19, sin sync y con el milestone.
#[test]
fn update_skips_gate_and_sync_when_delta_empty_and_venv_verified() {
    let payload = payload_with_lock(&lock_text("0.1.0", "2.6.9"));
    let vault = skip_ready_vault();
    let proc = RecordingProc::scripted([]);
    let http = FakeHttp::new(HashMap::new());
    let host = host_16gb();
    let ui = TapUi::new(vec![], vec![]);
    let deps = UpdateDeps {
        proc: &proc,
        http: &http,
        host: &host,
        non_interactive: false,
    };
    let sink = LogSink::install();
    run_update(&FakePayload::new(payload.path()), &ui, vault.path(), &deps)
        .expect("update sin cambios de dependencias");
    LogSink::uninstall();
    assert!(proc.calls().is_empty(), "sin sync: {:?}", proc.calls());
    assert!(
        !ui.events()
            .iter()
            .any(|event| matches!(event, UiEvent::Select { .. })),
        "V-19 no pregunta: {:?}",
        ui.events()
    );
    let log = sink.text();
    assert!(
        log.contains("U4 dependencies unchanged: sync skipped"),
        "milestone del skip:\n{log}"
    );
}

/// beta.22: un pin distinto ⇒ V‑19 muestra solo esa línea y U5 sincroniza.
#[test]
fn update_shows_one_delta_line_and_syncs_when_a_pin_changes() {
    let payload = payload_fixture();
    let vault = skip_ready_vault();
    let proc = RecordingProc::scripted([cmd_ok(""), cmd_ok("")]);
    let http = FakeHttp::new(HashMap::new());
    let host = host_16gb();
    let ui = TapUi::new(vec![0], vec![]);
    let deps = UpdateDeps {
        proc: &proc,
        http: &http,
        host: &host,
        non_interactive: false,
    };
    run_update(&FakePayload::new(payload.path()), &ui, vault.path(), &deps)
        .expect("update con un pin cambiado");
    let body = ui
        .panels()
        .iter()
        .find_map(|(_, body)| body.contains("📦 Dependencies 📦").then(|| body.clone()))
        .expect("pantalla V-19");
    assert!(
        body.contains("Dependencies that will be downloaded: (1)"),
        "{body}"
    );
    assert!(
        body.contains(" - huggingface-hub 2.6.9 -> 2.7.0\n"),
        "{body}"
    );
    assert!(
        !body.contains("0.0.9"),
        "la raíz propia no es delta:\n{body}"
    );
    assert_eq!(
        proc.calls().len(),
        2,
        "sync + import-check: {:?}",
        proc.calls()
    );
}

/// beta.22: marker sin `torch` en el venv ⇒ no hay skip (sync conservador),
/// aunque el delta sea vacío.
#[test]
fn update_syncs_when_only_the_marker_matches_without_torch_in_venv() {
    let payload = payload_with_lock(&lock_text("0.1.0", "2.6.9"));
    let vault = vault_fixture(
        "[embedding]\nprovider = \"local\"\nmodel = \"BAAI/bge-m3\"\ndevice = \"cpu\"\n",
        &[],
    );
    record_sync(vault.path(), "cpu");
    write_rel(
        vault.path(),
        ".tepochcalli/db/index-meta.json",
        "{\"model\":\"BAAI/bge-m3\",\"dims\":768}\n",
    );
    let proc = RecordingProc::scripted([cmd_ok(""), cmd_ok("")]);
    let http = FakeHttp::new(HashMap::new());
    let host = host_16gb();
    let ui = TapUi::new(vec![0], vec![]);
    let deps = UpdateDeps {
        proc: &proc,
        http: &http,
        host: &host,
        non_interactive: false,
    };
    run_update(&FakePayload::new(payload.path()), &ui, vault.path(), &deps)
        .expect("update conservador sin torch en el venv");
    assert!(
        ui.events()
            .iter()
            .any(|event| matches!(event, UiEvent::Select { .. })),
        "sin skip hay pregunta V-19: {:?}",
        ui.events()
    );
    assert_eq!(
        proc.calls().len(),
        2,
        "sync + import-check: {:?}",
        proc.calls()
    );
}
