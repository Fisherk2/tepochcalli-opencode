//! Rows of V-10 and keyboard inputs of the embedder stages.
//!
//! The menu does not offer models: it offers **how to run** the embedder.
//! The order of rows is [`embedder_rows`] (pure data) and the HuggingFace ID
//! is always typed after, in V-11/V-12. Re-questioned inputs also live here:
//! an exhausted script is `UserAborted`, never a guess.

use crate::domain::{Badge, EmbedderChoice, WizardError};
use crate::ports::{GpuVendor, HostFacts, HostProbe, Ui, NO_DEFAULT};

/// V-10 rows in order (ADR-020, amendment 2026-12-03; S7 adds cuda:N;
/// ADR-028 adds ROCm block by vendor).
///
/// Each GPU row is only offered if the probe saw that vendor: detection
/// sorts the list, but never auto-selects (D8.3), and a non-GPU host does
/// not see a row that it cannot run. The wrong vendor does not appear
/// here: it is advertised as blocked in the body
/// ([`blocked_vendor_lines`], never selectable). The `cuda:N` row maps to
/// SAME [`EmbedderChoice::LocalCuda`] and the `rocm:N` to
/// [`EmbedderChoice::LocalRocm`]: the caller distinguishes the row with
/// [`is_cuda_n_row`]/[`is_rocm_n_row`] and asks for the index.
#[must_use]
pub fn embedder_rows(facts: &crate::ports::HostFacts) -> Vec<(EmbedderChoice, String)> {
    let mut rows = vec![(
        EmbedderChoice::LocalCpu,
        "CPU — use the processor".to_string(),
    )];
    if let Some(gpu) = facts.gpu_for(GpuVendor::Nvidia) {
        let suffix = cuda_cc_suffix(gpu.compute_capability);
        rows.push((
            EmbedderChoice::LocalCuda,
            format!("CUDA [NVIDIA] — use the GPU{suffix}"),
        ));
        rows.push((EmbedderChoice::LocalCuda, CUDA_N_LABEL.to_string()));
    }
    if let Some(gpu) = facts.gpu_for(GpuVendor::Amd) {
        let suffix = rocm_gfx_suffix(gpu.gfx_arch.as_deref());
        rows.push((
            EmbedderChoice::LocalRocm,
            format!("ROCm [AMD] — use the GPU{suffix}"),
        ));
        rows.push((EmbedderChoice::LocalRocm, ROCM_N_LABEL.to_string()));
    }
    rows.push((
        EmbedderChoice::ExternalApi,
        "API Key — use OpenAI's Embeddings API".to_string(),
    ));
    rows.push((
        EmbedderChoice::ConfigureLater,
        "Configure later (no index, RAG degraded)".to_string(),
    ));
    rows
}

/// Suffix `({gfx}, rocm7.14 wheel)` from row ROCm (ADR-028); without
/// gfx probe, just the wheel. Mirror of [`cuda_cc_suffix`].
pub(crate) fn rocm_gfx_suffix(gfx: Option<&str>) -> String {
    match gfx {
        Some(gfx) => format!(" ({gfx}, rocm7.14 wheel)"),
        None => " (rocm7.14 wheel)".to_string(),
    }
}

/// Wrong vendor lines BLOCKED (ADR-028): visible in the body of the
/// selection screen, **never** in the `Select` options (before the main
/// menu: the reason is painted and the row is not offered). One per vendor
/// not detected while the other is; With both vendors or without any there
/// are no lines.
#[must_use]
pub fn blocked_vendor_lines(facts: &crate::ports::HostFacts) -> Vec<String> {
    let nvidia = facts.gpu_for(GpuVendor::Nvidia);
    let amd = facts.gpu_for(GpuVendor::Amd);
    match (nvidia, amd) {
        (None, Some(amd)) => {
            let gfx = amd
                .gfx_arch
                .as_deref()
                .map(|gfx| format!(", {gfx}"))
                .unwrap_or_default();
            vec![format!(
                "CUDA [NVIDIA] — not for your AMD GPU (detected: {}{gfx}) [Blocked option]",
                amd.name
            )]
        }
        (Some(nvidia), None) => {
            let cc = nvidia
                .compute_capability
                .map(|(major, minor)| format!(", cc {major}.{minor}"))
                .unwrap_or_default();
            vec![format!(
                "ROCm [AMD] — not for your NVIDIA GPU (detected: {}{cc}) [Blocked option]",
                nvidia.name
            )]
        }
        _ => Vec::new(),
    }
}

/// Execution Vendor that fixes a chosen row (ADR-028): it is the thread
/// that carries the user's choice to the sync extra without re-probing.
/// CPU/API/deferred do not carry GPU vendor.
#[must_use]
pub fn choice_vendor(choice: EmbedderChoice) -> Option<GpuVendor> {
    match choice {
        EmbedderChoice::LocalCuda => Some(GpuVendor::Nvidia),
        EmbedderChoice::LocalRocm => Some(GpuVendor::Amd),
        EmbedderChoice::LocalCpu | EmbedderChoice::ExternalApi | EmbedderChoice::ConfigureLater => {
            None
        }
    }
}

/// Suffix `(cc X.Y)` of the CUDA rows (ADR-027), only one for V-10/V-08:
/// with a known CC the measured one is shown; in the range that only
/// compiles the cu126 wheel (5.0 ≤ CC < 7.5) the `cu126 wheel` entry is
/// added. Without CC, nothing.
pub(crate) fn cuda_cc_suffix(cc: Option<(u8, u8)>) -> String {
    match cc {
        None => String::new(),
        Some((major, minor)) => {
            let code = u16::from(major) * 10 + u16::from(minor);
            if (50..75).contains(&code) {
                format!(" (cc {major}.{minor}, cu126 wheel)")
            } else {
                format!(" (cc {major}.{minor})")
            }
        }
    }
}

/// The choice of the embedder, separate from the gate: it is asked when starting
/// the install (before I1) under the single `run_stages` bar, and I2/I3 reuse it
/// when the venv already exists. One host probe per run (L5-1). The C1–C3 change
/// also reuses it (`super::embedder_stages`). S7: row cuda:N returns explicit
/// device (`Some("cuda:N")`); the other rows, `None`.
pub(crate) fn select_embedder(
    ui: &dyn Ui,
    host: &dyn HostProbe,
) -> Result<(EmbedderChoice, HostFacts, Option<String>), WizardError> {
    // A single snapshot per run (L5-1): feeds model rows and
    // classification into the download commit.
    let facts = host.snapshot();
    let rows = embedder_rows(&facts);
    // ADR-028: the wrong vendor is announced blocked BEFORE choosing
    // (panel in this seam; on V-10/V-14 screens it goes on the body).
    let blocked = blocked_vendor_lines(&facts);
    if !blocked.is_empty() {
        ui.panel("GPU execution", &blocked.join("\n"));
    }
    let mut options: Vec<&str> = rows.iter().map(|(_, label)| label.as_str()).collect();
    options.push(CANCEL_LABEL);
    let index = ui.select("Embedding provider", &options, NO_DEFAULT)?;
    // The last row (and any out-of-range index) cancels: there is no
    // choice to write. The :N rows ask for their index (S7/ADR-028).
    let (choice, is_cuda_n, is_rocm_n) = match rows.get(index) {
        Some((choice, _)) => (
            *choice,
            is_cuda_n_row(&rows, index),
            is_rocm_n_row(&rows, index),
        ),
        None => return Err(WizardError::UserAborted),
    };
    let device = if is_cuda_n {
        Some(ask_cuda_device(ui)?)
    } else if is_rocm_n {
        Some(ask_rocm_device(ui)?)
    } else {
        None
    };
    Ok((choice, facts, device))
}

/// V-10/V-14 cuda row label:N (S7, badge ADR-028): NVIDIA concrete
/// GPU, without auto-selection. `cuda:N` persists.
pub const CUDA_N_LABEL: &str = "cuda:N [NVIDIA] — use a specific GPU (type N)";
/// V-10/V-14 (ADR-028) row rocm:N label: AMD concrete GPU. Persists
/// `cuda:N` anyway (shim HIP: index is the same device ordinal that
/// torch sees).
pub const ROCM_N_LABEL: &str = "rocm:N [AMD] — use a specific GPU (type N)";

/// `true` if the chosen index is the row cuda:N (same `EmbedderChoice`
/// as `CUDA`, but with an index to type).
#[must_use]
pub fn is_cuda_n_row(rows: &[(EmbedderChoice, String)], index: usize) -> bool {
    rows.get(index).is_some_and(|(choice, label)| {
        *choice == EmbedderChoice::LocalCuda && label == CUDA_N_LABEL
    })
}

/// `true` if the chosen index is the row rocm:N (same `EmbedderChoice`
/// as `ROCm`, but with index to type; `cuda:N` persists).
#[must_use]
pub fn is_rocm_n_row(rows: &[(EmbedderChoice, String)], index: usize) -> bool {
    rows.get(index).is_some_and(|(choice, label)| {
        *choice == EmbedderChoice::LocalRocm && label == ROCM_N_LABEL
    })
}

/// Ask for index N for `cuda:N` (V-08/V-10/V-14, S7): re-query up to a
/// non-empty number; an exhausted script aborts typing, it is never
/// invented.
pub fn ask_cuda_device(ui: &dyn Ui) -> Result<String, WizardError> {
    ask_gpu_index(ui, "cuda:N")
}

/// Request index N for row rocm:N (ADR-028): the prompt names the row ROCm
/// but the persisted device is still `cuda:N` (shim HIP).
pub fn ask_rocm_device(ui: &dyn Ui) -> Result<String, WizardError> {
    ask_gpu_index(ui, "rocm:N")
}

fn ask_gpu_index(ui: &dyn Ui, row: &str) -> Result<String, WizardError> {
    loop {
        let raw = ui.input(&format!("GPU index N for {row}"), Some("0"))?;
        let value = raw.trim();
        if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) {
            return Ok(format!("cuda:{value}"));
        }
        ui.panel(
            "Invalid GPU index",
            "Type a GPU number (e.g. 0 for cuda:0); Esc goes back to the menu.",
        );
    }
}

/// Last row of V-10: Cancel does not choose anything (`UserAborted`), so it
/// is not a variant of [`EmbedderChoice`].
pub const CANCEL_LABEL: &str = "Cancel";

/// Text of the badge that the user sees (D8.2), one per
/// state.
pub(super) fn badge_label(badge: Badge) -> &'static str {
    match badge {
        Badge::Recommended => "recommended",
        Badge::Viable => "viable",
        Badge::NotRecommended => "not recommended",
        Badge::Unknown => "unknown",
    }
}

/// Visual marker of the badge: the one that opens the recommendation
/// line.
pub(super) fn recommendation_marker(badge: Badge) -> &'static str {
    match badge {
        Badge::Recommended => "✅",
        Badge::Viable => "⚠️",
        Badge::NotRecommended => "⛔",
        Badge::Unknown => "❔",
    }
}

/// Two-way confirmation on existing port (ADR-019 §4.2 does not have
/// `confirm`): row 0 = "Yes". `No`, Esc or an exhausted script abort typing.
pub(super) fn ask_confirm(ui: &dyn Ui, prompt: &str) -> Result<bool, WizardError> {
    let index = ui.select(prompt, &["Yes", "No"], NO_DEFAULT)?;
    Ok(index == 0)
}

/// Re-ask until the answer is non-blank; an exhausted script surfaces
/// `UserAborted` (never a guess).
pub(super) fn ask_non_empty(ui: &dyn Ui, prompt: &str) -> Result<String, WizardError> {
    loop {
        let raw = ui.input(prompt, None)?;
        let value = raw.trim().to_string();
        if !value.is_empty() {
            return Ok(value);
        }
        ui.panel(
            "Missing value",
            "The value cannot be empty; press Esc to go back to the menu.",
        );
    }
}

/// `ask_non_empty` no echo: key/token via `input_secret` (L2-7). The key
/// cannot be reset to zero on a terminal (headless or real).
pub(super) fn ask_secret_non_empty(ui: &dyn Ui, prompt: &str) -> Result<String, WizardError> {
    loop {
        let raw = ui.input_secret(prompt)?;
        let value = raw.trim().to_string();
        if !value.is_empty() {
            return Ok(value);
        }
        ui.panel(
            "Missing value",
            "The value cannot be empty; press Esc to go back to the menu.",
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ask_cuda_device, ask_rocm_device, blocked_vendor_lines, embedder_rows, is_cuda_n_row,
        is_rocm_n_row,
    };
    use crate::domain::EmbedderChoice;
    use crate::ports::{GpuInfo, GpuProbeOutcome, GpuVendor, HostFacts};

    fn nvidia(cc: Option<(u8, u8)>) -> GpuInfo {
        GpuInfo {
            name: "nvidia".to_string(),
            vendor: GpuVendor::Nvidia,
            compute_capability: cc,
            gfx_arch: None,
        }
    }

    fn amd(gfx: Option<&str>) -> GpuInfo {
        GpuInfo {
            name: "amd".to_string(),
            vendor: GpuVendor::Amd,
            compute_capability: None,
            gfx_arch: gfx.map(str::to_string),
        }
    }

    fn facts(gpu: bool) -> HostFacts {
        HostFacts {
            ram_total_gb: Some(16.0),
            ram_available_gb: Some(16.0),
            gpu_probe_outcome: if gpu {
                GpuProbeOutcome::Detected
            } else {
                GpuProbeOutcome::ToolAbsent
            },
            gpus: if gpu { vec![nvidia(None)] } else { Vec::new() },
        }
    }

    fn facts_with(gpus: Vec<GpuInfo>) -> HostFacts {
        let gpu_probe_outcome = if gpus.is_empty() {
            GpuProbeOutcome::ToolAbsent
        } else {
            GpuProbeOutcome::Detected
        };
        HostFacts {
            ram_total_gb: Some(16.0),
            ram_available_gb: Some(16.0),
            gpus,
            gpu_probe_outcome,
        }
    }

    /// D8.2: the four states have a fixed marker and text — they are what
    /// the user sees in the pre-download confirmation.
    #[test]
    fn badge_markers_and_labels_are_stable() {
        use super::{badge_label, recommendation_marker};
        use crate::domain::Badge;
        for (badge, marker, label) in [
            (Badge::Recommended, "✅", "recommended"),
            (Badge::Viable, "⚠️", "viable"),
            (Badge::NotRecommended, "⛔", "not recommended"),
            (Badge::Unknown, "❔", "unknown"),
        ] {
            assert_eq!(recommendation_marker(badge), marker);
            assert_eq!(badge_label(badge), label);
        }
    }

    /// ADR-020 (amendment 2026-12-03): CUDA only exists if the probe saw a GPU;
    /// the rest of the rows and their order do not change with the hardware. S7: after
    /// CUDA goes the cuda:N row (same choice, with an index to type).
    #[test]
    fn cuda_row_exists_only_when_the_probe_saw_a_gpu() {
        let sin_gpu: Vec<EmbedderChoice> = embedder_rows(&facts(false))
            .into_iter()
            .map(|(choice, _)| choice)
            .collect();
        assert_eq!(
            sin_gpu,
            [
                EmbedderChoice::LocalCpu,
                EmbedderChoice::ExternalApi,
                EmbedderChoice::ConfigureLater,
            ],
            "with no GPU there is no CUDA row"
        );
        let con_gpu: Vec<(EmbedderChoice, String)> = embedder_rows(&facts(true));
        let choices: Vec<EmbedderChoice> = con_gpu.iter().map(|(choice, _)| *choice).collect();
        assert_eq!(
            choices,
            [
                EmbedderChoice::LocalCpu,
                EmbedderChoice::LocalCuda,
                EmbedderChoice::LocalCuda,
                EmbedderChoice::ExternalApi,
                EmbedderChoice::ConfigureLater,
            ],
            "with a GPU the CUDA row goes second and cuda:N third"
        );
        assert!(is_cuda_n_row(&con_gpu, 2), "the third row is cuda:N");
        assert!(!is_cuda_n_row(&con_gpu, 1), "CUDA is not cuda:N");
        assert!(!is_cuda_n_row(&con_gpu, 99), "out of range is not cuda:N");
    }

    /// ADR-027/028: the CUDA row shows badge + measured CC; below 7.5 it adds
    /// the cu126 wheel (the only one compiling those archs). With no CC, badge only.
    #[test]
    fn cuda_row_shows_the_measured_cc() {
        let cuda_label = |cc: Option<(u8, u8)>| {
            embedder_rows(&facts_with(vec![nvidia(cc)]))
                .into_iter()
                .map(|(_, label)| label)
                .find(|label| label.starts_with("CUDA"))
                .expect("with a GPU there is a CUDA row")
        };
        assert_eq!(
            cuda_label(Some((6, 1))),
            "CUDA [NVIDIA] — use the GPU (cc 6.1, cu126 wheel)"
        );
        assert_eq!(
            cuda_label(Some((8, 6))),
            "CUDA [NVIDIA] — use the GPU (cc 8.6)"
        );
        assert_eq!(cuda_label(None), "CUDA [NVIDIA] — use the GPU");
    }

    /// ADR-028: matrix per vendor — each detected vendor offers its block
    /// (row + :N row with badge); the wrong vendor is NEVER a selectable option
    /// and its blocked line names the detected GPU.
    #[test]
    fn rows_are_vendor_gated_with_blocked_lines_for_the_other_vendor() {
        // AMD only: CPU + ROCm + rocm:N + API + Later; blocked CUDA.
        let amd_only = facts_with(vec![amd(Some("gfx1100"))]);
        let rows = embedder_rows(&amd_only);
        let labels: Vec<&str> = rows.iter().map(|(_, label)| label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "CPU — use the processor",
                "ROCm [AMD] — use the GPU (gfx1100, rocm7.14 wheel)",
                "rocm:N [AMD] — use a specific GPU (type N)",
                "API Key — use OpenAI's Embeddings API",
                "Configure later (no index, RAG degraded)",
            ]
        );
        assert!(
            labels.iter().all(|label| !label.starts_with("CUDA")),
            "CUDA is never selectable on an AMD host: {labels:?}"
        );
        assert!(is_rocm_n_row(&rows, 2), "third row is rocm:N");
        assert!(!is_rocm_n_row(&rows, 1));
        assert_eq!(
            blocked_vendor_lines(&amd_only),
            ["CUDA [NVIDIA] — not for your AMD GPU (detected: amd, gfx1100) [Blocked option]"]
        );
        // With no gfx probe, the blocked line omits the gfx detail.
        assert_eq!(
            blocked_vendor_lines(&facts_with(vec![amd(None)])),
            ["CUDA [NVIDIA] — not for your AMD GPU (detected: amd) [Blocked option]"]
        );

        // NVIDIA only: symmetric, with CC in the blocked line.
        let nv_only = facts_with(vec![nvidia(Some((8, 6)))]);
        let rows = embedder_rows(&nv_only);
        assert!(
            rows.iter()
                .all(|(choice, _)| *choice != EmbedderChoice::LocalRocm),
            "ROCm is never selectable on an NVIDIA host: {rows:?}"
        );
        assert_eq!(
            blocked_vendor_lines(&nv_only),
            ["ROCm [AMD] — not for your NVIDIA GPU (detected: nvidia, cc 8.6) [Blocked option]"]
        );

        // Both vendors: the two blocks, no blocked lines.
        let both = facts_with(vec![nvidia(Some((8, 6))), amd(Some("gfx1100"))]);
        let rows = embedder_rows(&both);
        let choices: Vec<EmbedderChoice> = rows.iter().map(|(choice, _)| *choice).collect();
        assert_eq!(
            choices,
            [
                EmbedderChoice::LocalCpu,
                EmbedderChoice::LocalCuda,
                EmbedderChoice::LocalCuda,
                EmbedderChoice::LocalRocm,
                EmbedderChoice::LocalRocm,
                EmbedderChoice::ExternalApi,
                EmbedderChoice::ConfigureLater,
            ]
        );
        assert!(blocked_vendor_lines(&both).is_empty());

        // Neither: no GPU rows nor blocked ones (historical AC-d).
        assert!(blocked_vendor_lines(&facts(false)).is_empty());
    }

    /// ADR-028: the rocm:N row persists `cuda:N` (HIP shim), like cuda:N.
    #[test]
    fn ask_rocm_device_persists_cuda_index() {
        use crate::domain::{MenuAction, WizardError};
        use crate::ports::{MenuView, Ui};
        use std::cell::RefCell;
        use std::collections::VecDeque;

        struct OneInput {
            inputs: RefCell<VecDeque<String>>,
        }

        impl Ui for OneInput {
            fn select(
                &self,
                _prompt: &str,
                _options: &[&str],
                _default_index: usize,
            ) -> Result<usize, WizardError> {
                Err(WizardError::UserAborted)
            }

            fn input(&self, _prompt: &str, _default: Option<&str>) -> Result<String, WizardError> {
                self.inputs
                    .borrow_mut()
                    .pop_front()
                    .ok_or(WizardError::UserAborted)
            }

            fn input_secret(&self, _prompt: &str) -> Result<String, WizardError> {
                Err(WizardError::UserAborted)
            }

            fn panel(&self, _title: &str, _body: &str) {}

            fn menu(&self, _view: &MenuView<'_>) -> Result<MenuAction, WizardError> {
                Err(WizardError::UserAborted)
            }
        }

        let ui = OneInput {
            inputs: RefCell::new(VecDeque::from(["3".to_string()])),
        };
        assert_eq!(
            ask_rocm_device(&ui).expect("valid index"),
            "cuda:3",
            "rocm:N persiste cuda:N (HIP)"
        );
    }

    /// S7: index N is typed (default 0); empty or letters re-ask,
    /// an exhausted script aborts in a typed way.
    #[test]
    fn ask_cuda_device_repite_hasta_un_indice_numerico() {
        use crate::domain::{MenuAction, WizardError};
        use crate::ports::{MenuView, Ui};
        use std::cell::RefCell;
        use std::collections::VecDeque;

        struct Scripted {
            inputs: RefCell<VecDeque<String>>,
        }

        impl Ui for Scripted {
            fn select(
                &self,
                _prompt: &str,
                _options: &[&str],
                _default_index: usize,
            ) -> Result<usize, WizardError> {
                Err(WizardError::UserAborted)
            }

            fn input(&self, _prompt: &str, _default: Option<&str>) -> Result<String, WizardError> {
                self.inputs
                    .borrow_mut()
                    .pop_front()
                    .ok_or(WizardError::UserAborted)
            }

            fn input_secret(&self, _prompt: &str) -> Result<String, WizardError> {
                Err(WizardError::UserAborted)
            }

            fn panel(&self, _title: &str, _body: &str) {}

            fn menu(&self, _view: &MenuView<'_>) -> Result<MenuAction, WizardError> {
                Err(WizardError::UserAborted)
            }
        }

        let ui = Scripted {
            inputs: RefCell::new(VecDeque::from([
                String::new(),
                "x".to_string(),
                "2".to_string(),
            ])),
        };
        assert_eq!(
            ask_cuda_device(&ui).expect("tras dos reintentos vale"),
            "cuda:2"
        );
        let empty = Scripted {
            inputs: RefCell::new(VecDeque::new()),
        };
        assert_eq!(
            ask_cuda_device(&empty),
            Err(WizardError::UserAborted),
            "script agotado ⇒ aborto tipado"
        );
    }
}
