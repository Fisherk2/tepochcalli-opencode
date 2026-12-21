//! Amendment beta.20 (FZ-4): the venv's effective extra survives Update and
//! `config embedder`; with no device (API/none) U5 reuses the installed one with no
//! re-probing nor charging a deferred flip in silence.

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

/// Minimal lock in real `[[package]]` format (beta.22, Fix 1): editable root
/// with a dev block, a varying pin (`__HUB__`), the torch variants
/// and a dev root (`pytest` in the block and as a package).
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

/// Fake `uv sync` with its real FS effect (TD-92): on success it swaps the
/// venv `torch-*.dist-info` to the `--extra` variant, like uv would — the
/// plain `RecordingProc` leaves the fixture torch in place and U5's
/// device-vs-extra verify would (correctly) reject the stale fixture.
struct SyncProc {
    inner: RecordingProc,
    vault: std::path::PathBuf,
}

impl SyncProc {
    fn scripted(
        vault: &Path,
        script: impl IntoIterator<Item = Result<tepochcalli::ports::CommandOutput, WizardError>>,
    ) -> Self {
        Self {
            inner: RecordingProc::scripted(script),
            vault: vault.to_path_buf(),
        }
    }

    fn calls(&self) -> Vec<common::Call> {
        self.inner.calls()
    }

    fn swap_torch(&self, extra: &str) {
        let suffix = match extra {
            "rocm714" => "rocm7.14",
            other => other,
        };
        let site = self
            .vault
            .join(".tepochcalli/venv/lib/python3.12/site-packages");
        if let Ok(entries) = std::fs::read_dir(&site) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with("torch-") && name.ends_with(".dist-info") {
                    let _ = std::fs::remove_dir_all(entry.path());
                }
            }
        }
        std::fs::create_dir_all(site.join(format!("torch-2.14.1+{suffix}.dist-info")))
            .expect("dist-info post-sync");
    }
}

impl tepochcalli::ports::CommandRunner for SyncProc {
    fn run(
        &self,
        program: &str,
        args: &[&str],
        cwd: &Path,
        env: &[(&str, &str)],
    ) -> Result<tepochcalli::ports::CommandOutput, WizardError> {
        let out = self.inner.run(program, args, cwd, env);
        if out.is_ok() && args.contains(&"sync") {
            if let Some(pos) = args.iter().position(|arg| *arg == "--extra") {
                if let Some(extra) = args.get(pos + 1) {
                    self.swap_torch(extra);
                }
            }
        }
        out
    }
}

/// Field beta.19 §A: API embedder with no `device` + cu126 venv ⇒ Update syncs
/// with `--extra cu126` (not cpu), announces no flip and does not re-probe the host.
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
        .expect("update with API and cu126 venv");

    let calls = proc.calls();
    assert_eq!(calls.len(), 2, "sync + import-check: {calls:?}");
    assert!(
        calls[0]
            .args
            .windows(2)
            .any(|pair| pair == ["--extra", "cu126"]),
        "preserves the installed wheel: {:?}",
        calls[0].args
    );
    assert!(
        !calls[0].args.iter().any(|arg| arg == "cpu"),
        "never drops cu126 → cpu in silence: {:?}",
        calls[0].args
    );
    assert_eq!(read_marker(vault.path()), Some("cu126"));
    assert_eq!(marker(vault.path()), "cu126\n");
    assert_eq!(effective_extra(vault.path()), Some("cu126"));
    assert_eq!(
        host.snapshot_count(),
        0,
        "API with no device does not re-probe hardware"
    );
    let panels = ui.panels();
    assert!(
        !panels
            .iter()
            .any(|(_, body)| body.contains('→') || body.contains("reinstalled")),
        "no flip to announce: {panels:?}"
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
/// cu126) ⇒ V-19 announces it (`cpu → cu126`) BEFORE the question, U5 syncs
/// the destination and records the marker; the second Update no longer re-probes nor announces.
#[test]
fn update_announces_a_decided_flip_before_v19_then_reuses_the_marker() {
    let payload = payload_fixture();
    let vault = vault_fixture(
        "[embedding]\nprovider = \"local\"\nmodel = \"BAAI/bge-m3\"\ndevice = \"cuda\"\n",
        &["torch-2.14.1+cpu.dist-info"],
    );
    let proc = SyncProc::scripted(vault.path(), [cmd_ok(""), cmd_ok("")]);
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
        .expect("update with announced flip");
    LogSink::uninstall();

    assert_eq!(host.snapshot_count(), 1, "a single re-probe in U4");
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
        .unwrap_or_else(|| panic!("V-19 without the flip in its Screen: {events:?}"));
    let select_pos = events
        .iter()
        .position(|event| matches!(event, UiEvent::Select { .. }))
        .unwrap_or_else(|| panic!("no V-19 question: {events:?}"));
    assert!(
        gate_pos < select_pos,
        "the flip goes inside V-19's Screen, before the question: {events:?}"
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
        "V-19 lists the destination variant: {gate_body}"
    );
    assert!(
        gate_body.contains("reinstalled") && gate_body.contains("large download"),
        "V-19 announces the qualitative cost: {gate_body}"
    );
    let calls = proc.calls();
    assert_eq!(calls.len(), 2, "sync + import-check: {calls:?}");
    assert!(
        calls[0]
            .args
            .windows(2)
            .any(|pair| pair == ["--extra", "cu126"]),
        "U5 syncs the announced destination: {:?}",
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
        assert!(log.contains(expected), "log without `{expected}`:\n{log}");
    }

    // The real sync would leave cu126 torch and the index (I5 done): second Update
    // with no flip, no re-probe and no new sync.
    let site = vault
        .path()
        .join(".tepochcalli/venv/lib/python3.12/site-packages");
    let _ = std::fs::remove_dir_all(site.join("torch-2.14.1+cpu.dist-info"));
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
    .expect("second update with no flip");
    assert_eq!(
        host.snapshot_count(),
        1,
        "ordinary Update does not re-probe"
    );
    assert!(proc2.calls().is_empty(), "equal lock and I5 done ⇒ no sync");
    assert!(
        !ui2.panels()
            .iter()
            .any(|(_, body)| body.contains('→') || body.contains("reinstalled")),
        "second Update with no flip: {:?}",
        ui2.panels()
    );
    assert_eq!(marker(vault.path()), "cu126\n");
}

/// `config embedder` only writes TOML + marker: it never calls `run_deps_sync`
/// (not even a `uv sync`) and the marker points to the new config's extra.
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

    // Local cpu: the explicit change re-probes and records cpu; only the download.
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
    assert_eq!(calls.len(), 1, "only C2's download: {calls:?}");
    assert_eq!(calls[0].program, "uvx");
    assert!(
        !calls
            .iter()
            .any(|call| call.args.iter().any(|arg| arg == "sync")),
        "config embedder never syncs the venv: {calls:?}"
    );
    assert_eq!(marker(local.path()), "cpu\n");

    // External/API: preserves the already-installed effective one (cu126 venv), no spawn.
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
    assert!(proc.calls().is_empty(), "API does not spawn nor sync");
    assert_eq!(marker(api.path()), "cu126\n");
}

/// TD-92: `config embedder` with the gate skipped (non-interactive) must
/// never persist a `cuda` device over the CPU torch in the venv: typed
/// `PhaseFailed` before C3, TOML and marker untouched (snapshot download
/// already spent is kept, like a gate failure).
#[test]
fn config_embedder_rejects_cuda_device_over_cpu_torch_without_gate() {
    const NEW_MODEL: &str = "BAAI/bge-m3";
    const NEW_SHA: &str = "2222222222222222222222222222222222222222";
    let dir = tempfile::tempdir().expect("vault fixture");
    // Hand-edited live device (the beta.22 field shape): the pick preserves
    // the live `cuda` (ADR-015(c) in `preset_to_pick`), the venv stays CPU.
    write_rel(
        dir.path(),
        ".tepochcalli/tepochcalli.toml",
        "[embedding]\nprovider = \"local\"\nmodel = \"old\"\ndevice = \"cuda\"\n",
    );
    std::fs::create_dir_all(dir.path().join(".tepochcalli/models")).expect("models dir");
    let site = dir
        .path()
        .join(".tepochcalli/venv/lib/python3.12/site-packages");
    std::fs::create_dir_all(site.join("torch-2.14.1+cpu.dist-info")).expect("dist-info cpu");
    let before =
        std::fs::read_to_string(dir.path().join(".tepochcalli/tepochcalli.toml")).expect("toml");

    preselect_model(dir.path(), NEW_MODEL, Some(NEW_SHA), None, &host_16gb());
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
    let err = run_embedder_change(&deps, dir.path(), &ChangeOptions { confirm: true })
        .expect_err("cuda over cpu torch must fail before C3");
    assert_eq!(err, WizardError::PhaseFailed);
    assert_eq!(
        std::fs::read_to_string(dir.path().join(".tepochcalli/tepochcalli.toml")).expect("toml"),
        before,
        "config intact: the incompatible device was never persisted"
    );
    assert_eq!(read_marker(dir.path()), None, "no marker recorded");
}

/// F-1: flip decided by `config embedder` (cu126 marker, old cpu torch) with
/// equal `uv.lock` and I5 done ⇒ V-19 announces it and U5 runs the sync even though the
/// normal guard would skip it; the second Update neither re-probes nor syncs.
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
    let proc = SyncProc::scripted(vault.path(), [cmd_ok(""), cmd_ok("")]);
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
        .expect("flip with equal lock and I5 done");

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
        .unwrap_or_else(|| panic!("V-19 without flip: {events:?}"));
    let select_pos = events
        .iter()
        .position(|event| matches!(event, UiEvent::Select { .. }))
        .expect("pregunta V-19");
    assert!(flip_pos < select_pos, "flip inside V-19 before asking");
    let calls = proc.calls();
    assert_eq!(calls.len(), 2, "sync forzado + import-check: {calls:?}");
    assert!(
        calls[0]
            .args
            .windows(2)
            .any(|pair| pair == ["--extra", "cu126"]),
        "U5 charges the announced extra: {:?}",
        calls[0].args
    );
    assert_eq!(marker(vault.path()), "cu126\n");
    assert_eq!(host.snapshot_count(), 1);

    // The real sync leaves cu126 torch: second Update with no flip nor sync.
    let site = vault
        .path()
        .join(".tepochcalli/venv/lib/python3.12/site-packages");
    let _ = std::fs::remove_dir_all(site.join("torch-2.14.1+cpu.dist-info"));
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
    .expect("second update with no flip");
    assert!(
        proc2.calls().is_empty(),
        "no flip, equal lock and I5 done ⇒ U5 skips"
    );
    assert!(
        !ui2.panels().iter().any(|(_, body)| body.contains('→')),
        "no flip in the second Update: {:?}",
        ui2.panels()
    );
    assert_eq!(host.snapshot_count(), 1, "no re-probe");
    assert_eq!(marker(vault.path()), "cu126\n");
}

/// G7: subcases of `resolve_extra`/flip through Update's real flow.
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
            "no marker nor torch + CC 6.0",
            None,
            &[],
            (6, 0),
            None,
            "cu126",
        ),
        (
            "no marker + cu126 torch + CC 6.0",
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
        let proc = SyncProc::scripted(vault.path(), [cmd_ok(""), cmd_ok("")]);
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
        assert_eq!(host.snapshot_count(), 1, "{name}: one re-probe");
        let panels = ui.panels();
        match expected_flip {
            Some((from, to)) => {
                let needle = format!("{from} → {to}");
                let panel = panels
                    .iter()
                    .find(|(_, body)| body.contains(&needle))
                    .unwrap_or_else(|| panic!("{name}: no flip `{needle}`: {panels:?}"));
                assert!(
                    panel.1.contains("reinstalled") && panel.1.contains("large download"),
                    "{name}: qualitative cost in V-19: {:?}",
                    panel.1
                );
            }
            None => assert!(
                !panels.iter().any(|(_, body)| body.contains('→')),
                "{name}: no expected flip: {panels:?}"
            ),
        }
        let calls = proc.calls();
        assert!(
            calls[0]
                .args
                .windows(2)
                .any(|pair| pair == ["--extra", expected_extra]),
            "{name}: sync with --extra {expected_extra}: {:?}",
            calls[0].args
        );
        assert_eq!(read_marker(vault.path()), Some(expected_extra), "{name}");
    }
}

/// G11: Delete D3 empties the TOML but preserves marker and venv, with no sync.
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
    assert!(proc.calls().is_empty(), "delete neither syncs nor spawns");
    let body = std::fs::read_to_string(vault.path().join(".tepochcalli/tepochcalli.toml"))
        .expect("toml tras D3");
    assert!(body.contains("provider = \"none\""), "{body}");
}

/// G15: U5's failure leaves `U5 failed elapsed_ms=` in the trail (no `done`).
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
        "log without U5 failure:\n{log}"
    );
    assert!(!log.contains("U5 done"), "must not mark done:\n{log}");
}

/// Vault ready for beta.22's no-op: the destination extra's torch in the venv,
/// registered marker and `index-meta` present (I4+I5 by artifact).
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

/// beta.22 (beta.20→beta.21 regression): identical locks except the root
/// version + verified venv ⇒ no select in V‑19, no sync and with the milestone.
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
        .expect("update with no dependency changes");
    LogSink::uninstall();
    assert!(proc.calls().is_empty(), "no sync: {:?}", proc.calls());
    assert!(
        !ui.events()
            .iter()
            .any(|event| matches!(event, UiEvent::Select { .. })),
        "V-19 does not ask: {:?}",
        ui.events()
    );
    let log = sink.text();
    assert!(
        log.contains("U4 dependencies unchanged: sync skipped"),
        "skip milestone:\n{log}"
    );
}

/// beta.22: a different pin ⇒ V‑19 shows only that line and U5 syncs.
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
        .expect("update with a changed pin");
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
        "the own root is not a delta:\n{body}"
    );
    assert_eq!(
        proc.calls().len(),
        2,
        "sync + import-check: {:?}",
        proc.calls()
    );
}

/// beta.22: marker with no `torch` in the venv ⇒ there is no skip (conservative sync),
/// even if the delta is empty.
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
        .expect("conservative update with no torch in the venv");
    assert!(
        ui.events()
            .iter()
            .any(|event| matches!(event, UiEvent::Select { .. })),
        "with no skip there is a V-19 question: {:?}",
        ui.events()
    );
    assert_eq!(
        proc.calls().len(),
        2,
        "sync + import-check: {:?}",
        proc.calls()
    );
}
