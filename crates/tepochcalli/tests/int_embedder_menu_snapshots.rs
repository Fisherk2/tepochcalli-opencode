//! S3b/S3c: V-14/V-11 mailbox rows, V-08 device change and the persisted
//! `cuda*` annotation (ADR-020/023/028/036 Amendments 2026-12-29).
//!
//! No child and no network: real `tempfile` (D26), local fakes (`TapUi`,
//! `FakeHost`).

// Shared fakes: this target reuses several of them.
mod common;

use common::{host_16gb, TapUi};
use tepochcalli::application::embedder_menu::{
    preselect_choice, preselect_embedder, preselect_external_model, preselect_local_model,
    set_embedder_device, take_preselected,
};
use tepochcalli::application::{snapshot_rows, v11_options};
use tepochcalli::domain::{EmbedderChoice, WizardError};
use tepochcalli::ports::{
    cuda_unavailable_note, hardware_lines, GpuInfo, GpuProbeOutcome, GpuVendor, HostFacts,
};

/// V-10 row with no GPU: Configure later.
const ROW_LATER: usize = 2;

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().expect("tempdir for C5 fixtures")
}

/// `--resume` with F6 done does not call `preselect_embedder`: the mailbox stays
/// empty and no headless-queue row is consumed on the embedder's behalf.
#[test]
fn preselected_mailbox_is_single_read() {
    let ui = TapUi::new(vec![ROW_LATER], vec![]);
    let host = host_16gb();
    assert!(take_preselected().is_none(), "empty mailbox at start");
    preselect_embedder(&ui, &host).expect("'configure later' preselected");
    assert!(take_preselected().is_some(), "F6 takes the choice");
    assert!(take_preselected().is_none(), "a single read");
}

/// V-14/V-11/V-12 answered BEFORE V-05: the mailbox stores the decision with no
/// re-asking and writing nothing to the vault.
#[test]
fn v14_v11_v12_llenan_el_buzon_sin_escribir_config() {
    let host = host_16gb();
    let ui = TapUi::new(vec![], vec![]);

    assert!(take_preselected().is_none(), "empty mailbox at start");
    preselect_choice(EmbedderChoice::ConfigureLater, &host);
    let later = take_preselected().expect("V-14 'configure later'");
    assert_eq!(later.choice, EmbedderChoice::ConfigureLater);

    preselect_local_model("org/embed", "cpu", EmbedderChoice::LocalCpu, &host);
    let local = take_preselected().expect("V-11 respondida");
    assert_eq!(local.choice, EmbedderChoice::LocalCpu);
    let preset = local.preset.expect("local ID already decided");
    assert_eq!(preset.model, "org/embed");
    assert_eq!(preset.device, "cpu");
    assert!(preset.api_key.is_none(), "the local carries no key");
    assert!(preset.api_base.is_none(), "the local carries no base");
    assert!(preset.last_probe.is_none(), "the local carries no evidence");

    preselect_external_model(
        "go-embed",
        Some("https://opencode.ai/inference/go/openai/v1"),
        "clave-de-prueba",
        Some(tepochcalli::application::LastProbe {
            dims: 384,
            latency_ms: 42,
        }),
        &host,
    );
    let api = take_preselected().expect("V-12 respondida");
    assert_eq!(api.choice, EmbedderChoice::ExternalApi);
    let preset = api.preset.expect("ID and key already decided");
    assert_eq!(preset.model, "go-embed");
    assert_eq!(
        preset.api_base.as_deref(),
        Some("https://opencode.ai/inference/go/openai/v1"),
        "the base travels in the mailbox"
    );
    assert_eq!(preset.api_key.as_deref(), Some("clave-de-prueba"));
    assert_eq!(
        preset.last_probe,
        Some(tepochcalli::application::LastProbe {
            dims: 384,
            latency_ms: 42
        }),
        "the probe evidence travels in the mailbox"
    );
    assert!(
        ui.events().is_empty(),
        "none of these three functions asks the UI"
    );
}

/// TD-92 (V-08): a `cuda*` device over a CPU torch venv is rejected typed
/// and the config stays byte-identical; with a GPU torch dist-info the
/// same change passes (fake capable).
#[test]
fn v08_rechaza_cuda_sobre_torch_cpu_y_acepta_sobre_torch_gpu() {
    let vault_with = |dist: &str| {
        let vault = tmp();
        let site = vault
            .path()
            .join(".tepochcalli/venv/lib/python3.12/site-packages");
        std::fs::create_dir_all(site.join(dist)).expect("dist-info");
        let config = vault.path().join(".tepochcalli/tepochcalli.toml");
        std::fs::write(
            &config,
            "[embedding]\nprovider = \"local\"\nmodel = \"org/embed\"\ndevice = \"cpu\"\n",
        )
        .expect("config fixture");
        (vault, config)
    };
    let (vault, config) = vault_with("torch-2.14.1+cpu.dist-info");
    let before = std::fs::read_to_string(&config).expect("config");
    assert_eq!(
        set_embedder_device(vault.path(), "cuda:0"),
        Err(WizardError::PhaseFailed),
        "cuda over cpu torch never persists"
    );
    assert_eq!(
        std::fs::read_to_string(&config).expect("config intacta"),
        before,
        "config untouched on rejection"
    );
    let (vault, config) = vault_with("torch-2.14.1+cu130.dist-info");
    set_embedder_device(vault.path(), "cuda:0").expect("cuda over cu130 torch passes (fake)");
    assert!(std::fs::read_to_string(&config)
        .expect("config")
        .contains("device = \"cuda:0\""));
}

/// V-08: changing the device does not download, does not re-index and preserves the rest of
/// the config (model and key) with 600 permissions.
#[test]
fn v08_cambia_solo_el_device_y_conserva_la_config() {
    let vault = tmp();
    let runtime = vault.path().join(".tepochcalli");
    std::fs::create_dir_all(&runtime).expect("runtime dir");
    let config = runtime.join("tepochcalli.toml");
    std::fs::write(
        &config,
        "[embedding]\nprovider = \"local\"\nmodel = \"org/embed\"\ndevice = \"cpu\"\napi_key = \"clave-de-prueba\"\n",
    )
    .expect("config fixture");

    set_embedder_device(vault.path(), "cuda:0").expect("device reescrito");
    let body = std::fs::read_to_string(&config).expect("config tras V-08");
    assert!(body.contains("device = \"cuda:0\""), "{body}");
    assert!(body.contains("model = \"org/embed\""), "{body}");
    assert!(body.contains("api_key = \"clave-de-prueba\""), "{body}");
    assert_eq!(body.matches("device =").count(), 1, "no duplicated rows");
    assert_eq!(
        set_embedder_device(vault.path(), "cuda:0"),
        Ok(()),
        "idempotente"
    );
    assert_eq!(
        set_embedder_device(vault.path(), "gpu"),
        Err(WizardError::ModelInvalid),
        "an invented device is rejected at the edge"
    );

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&config)
            .expect("metadata config")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "the config stays at 600");
    }
}

/// S3b/S3c (ADR-020/023/036 Amendments 2026-12-29): V-11 rows render
/// `<hf-id> @ <sha7> (<weight>) [(active)]` with the preferred-format
/// weight labelled "Weights" (duplicate formats never count), `NO_DEFAULT`
/// (no preselection wording), plus the typed/cancel rows.
#[test]
fn v11_rows_render_preferred_weights_active_and_no_default() {
    let vault = tmp();
    let models = vault.path().join(".tepochcalli/models");
    let sha_new = "2222222222222222222222222222222222222222";
    let sha_old = "1111111111111111111111111111111111111111";
    for (slug, sha, safetensors, bin) in [
        ("BAAI__bge-m3", sha_new, 1_500_000usize, 9_999usize),
        ("paraphrase-multilingual-MiniLM-L12-v2", sha_old, 10, 0),
    ] {
        let dir = models.join(format!("{slug}@{sha}"));
        std::fs::create_dir_all(&dir).expect("snapshot fixture");
        std::fs::write(dir.join("config.json"), b"{}").expect("config fixture");
        std::fs::write(dir.join("model.safetensors"), vec![7u8; safetensors])
            .expect("weights fixture");
        if bin > 0 {
            std::fs::write(dir.join("pytorch_model.bin"), vec![7u8; bin])
                .expect("duplicate-format fixture");
        }
    }
    let entries = tepochcalli::application::list_snapshots(&models);
    let rows = snapshot_rows(&entries, Some("BAAI/bge-m3"), Some(sha_new));
    assert_eq!(
        rows,
        [
            "BAAI/bge-m3 @ 2222222 (Weights 1.43 MiB) (active)",
            "paraphrase-multilingual-MiniLM-L12-v2 @ 1111111 (Weights 10 B)",
        ],
        "preferred weight only (1.43 MiB, never the raw sum with pytorch_model.bin)"
    );
    assert!(
        rows.iter().all(|row| row.contains("Weights")),
        "labelled Weights: {rows:?}"
    );
    assert!(
        rows.iter()
            .all(|row| !row.to_lowercase().contains("default")),
        "NO_DEFAULT: {rows:?}"
    );
    let options = v11_options(&entries, Some("BAAI/bge-m3"), Some(sha_new));
    assert_eq!(options.len(), 4);
    assert_eq!(options[2], "Type a new HuggingFace ID");
    assert_eq!(options[3], "Cancel");
}

/// S3c: a persisted `cuda*` device with no NVIDIA GPU is annotated
/// unavailable (visible text, reason shown); `gpu_probe` tool-absent vs
/// probe-failed render honestly and never both claim "no GPU detected".
#[test]
fn cuda_persisted_without_nvidia_is_annotated_and_probe_outcomes_are_honest() {
    let no_gpu = HostFacts {
        ram_total_gb: Some(16.0),
        ram_available_gb: Some(16.0),
        ..Default::default()
    };
    assert_eq!(
        cuda_unavailable_note("cuda:0", &no_gpu).as_deref(),
        Some("cuda:0 unavailable: no NVIDIA GPU detected")
    );
    assert_eq!(cuda_unavailable_note("cpu", &no_gpu), None);
    let with_nvidia = HostFacts {
        gpus: vec![GpuInfo {
            name: "nvidia".to_string(),
            vendor: GpuVendor::Nvidia,
            compute_capability: None,
            gfx_arch: None,
        }],
        ..no_gpu.clone()
    };
    assert_eq!(cuda_unavailable_note("cuda:0", &with_nvidia), None);
    let with_amd = HostFacts {
        gpus: vec![GpuInfo {
            name: "amd".to_string(),
            vendor: GpuVendor::Amd,
            compute_capability: None,
            gfx_arch: Some("gfx1100".to_string()),
        }],
        gpu_probe_outcome: GpuProbeOutcome::Detected,
        ..no_gpu.clone()
    };
    assert_eq!(
        cuda_unavailable_note("cuda:0", &with_amd),
        None,
        "ROCm persists `cuda` (ADR-028): an AMD GPU backs the device"
    );

    let failed = HostFacts {
        gpu_probe_outcome: GpuProbeOutcome::Failed,
        ..no_gpu.clone()
    };
    assert_eq!(
        cuda_unavailable_note("cuda:0", &failed).as_deref(),
        Some(
            "cuda:0 unavailable: GPU probe failed \
             (nvidia-smi/rocm-smi present but no usable output)"
        ),
        "a failed probe is never reported as no NVIDIA GPU"
    );
    let failed_lines = hardware_lines(&failed).join("\n");
    assert!(
        failed_lines.contains("GPU probe failed"),
        "honest failure:\n{failed_lines}"
    );
    assert!(
        !failed_lines.contains("no GPU detected"),
        "a failed probe never claims no GPU:\n{failed_lines}"
    );
    let absent_lines = hardware_lines(&no_gpu).join("\n");
    assert!(
        absent_lines.contains("VRAM: no GPU detected"),
        "absent tool:\n{absent_lines}"
    );
}
