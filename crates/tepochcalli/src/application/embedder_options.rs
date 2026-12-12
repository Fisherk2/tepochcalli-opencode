//! Filas de V-10 y entradas de teclado de las etapas de embedder.
//!
//! El menú no ofrece modelos: ofrece **cómo ejecutar** el embedder. El orden
//! de filas es [`embedder_rows`] (datos puros) y el ID de HuggingFace se
//! teclea siempre después, en V-11/V-12. Aquí también viven los inputs con
//! re-pregunta: un script agotado es `UserAborted`, nunca una suposición.

use crate::domain::{Badge, EmbedderChoice, WizardError};
use crate::ports::{GpuVendor, HostFacts, HostProbe, Ui, NO_DEFAULT};

/// Filas de V-10 en orden (ADR-020, enmienda 2026-12-03; S7 añade cuda:N;
/// ADR-028 añade el bloque ROCm por vendor).
///
/// Cada fila GPU solo se ofrece si la sonda vio ese vendor: la detección
/// ordena la lista, pero nunca autoselecciona (D8.3), y un host sin GPU no
/// ve una fila que no puede correr. El vendor equivocado no aparece aquí:
/// se anuncia bloqueado en el cuerpo ([`blocked_vendor_lines`], nunca
/// seleccionable). La fila `cuda:N` mapea al MISMO
/// [`EmbedderChoice::LocalCuda`] y la `rocm:N` a
/// [`EmbedderChoice::LocalRocm`]: el llamador distingue la fila con
/// [`is_cuda_n_row`]/[`is_rocm_n_row`] y pide el índice.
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

/// Sufijo `({gfx}, rocm7.14 wheel)` de la fila ROCm (ADR-028); sin gfx
/// sonda, solo la rueda. Espejo de [`cuda_cc_suffix`].
pub(crate) fn rocm_gfx_suffix(gfx: Option<&str>) -> String {
    match gfx {
        Some(gfx) => format!(" ({gfx}, rocm7.14 wheel)"),
        None => " (rocm7.14 wheel)".to_string(),
    }
}

/// Líneas de vendor equivocado BLOQUEADAS (ADR-028): visibles en el cuerpo
/// de la pantalla de selección, **jamás** en las opciones del `Select`
/// (precedente del menú principal: la razón se pinta y la fila no se
/// ofrece). Una por vendor no detectado mientras el otro sí está; con
/// ambos vendors o sin ninguno no hay líneas.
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

/// Vendor de ejecución que fija una fila elegida (ADR-028): es el hilo que
/// lleva la elección del usuario hasta el extra del sync sin re-sondar.
/// CPU/API/diferida no llevan vendor de GPU.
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

/// Sufijo `(cc X.Y)` de las filas CUDA (ADR-027), uno solo para V-10/V-08:
/// con CC conocido se muestra el medido; en el rango que solo compila la
/// rueda cu126 (5.0 ≤ CC < 7.5) se añade `cu126 wheel`. Sin CC, nada.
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

/// La elección del embedder, separada del gate: se pregunta al arrancar el
/// install (antes de I1) bajo la barra única de `run_stages`, e I2/I3 la reutilizan
/// cuando el venv ya existe. Un probe de host por corrida (L5-1). El cambio
/// C1–C3 también la reutiliza (`super::embedder_stages`). S7: la fila cuda:N
/// devuelve el device explícito (`Some("cuda:N")`); las demás filas, `None`.
pub(crate) fn select_embedder(
    ui: &dyn Ui,
    host: &dyn HostProbe,
) -> Result<(EmbedderChoice, HostFacts, Option<String>), WizardError> {
    // Un solo snapshot por corrida (L5-1): alimenta las filas y la
    // clasificación del modelo en la confirmación de descarga.
    let facts = host.snapshot();
    let rows = embedder_rows(&facts);
    // ADR-028: el vendor equivocado se anuncia bloqueado ANTES de elegir
    // (panel en esta costura; en las pantallas V-10/V-14 va en el cuerpo).
    let blocked = blocked_vendor_lines(&facts);
    if !blocked.is_empty() {
        ui.panel("GPU execution", &blocked.join("\n"));
    }
    let mut options: Vec<&str> = rows.iter().map(|(_, label)| label.as_str()).collect();
    options.push(CANCEL_LABEL);
    let index = ui.select("Embedding provider", &options, NO_DEFAULT)?;
    // La última fila (y cualquier índice fuera de rango) cancela: no hay
    // elección que escribir. Las filas :N piden su índice (S7/ADR-028).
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

/// Etiqueta de la fila cuda:N de V-10/V-14 (S7, badge ADR-028): GPU
/// concreta NVIDIA, sin autoselección. Persiste `cuda:N`.
pub const CUDA_N_LABEL: &str = "cuda:N [NVIDIA] — use a specific GPU (type N)";
/// Etiqueta de la fila rocm:N de V-10/V-14 (ADR-028): GPU concreta AMD.
/// Persiste `cuda:N` igualmente (shim HIP: el índice es el mismo ordinal
/// de dispositivo que torch ve).
pub const ROCM_N_LABEL: &str = "rocm:N [AMD] — use a specific GPU (type N)";

/// `true` si el índice elegido es la fila cuda:N (misma `EmbedderChoice`
/// que `CUDA`, pero con índice que teclear).
#[must_use]
pub fn is_cuda_n_row(rows: &[(EmbedderChoice, String)], index: usize) -> bool {
    rows.get(index).is_some_and(|(choice, label)| {
        *choice == EmbedderChoice::LocalCuda && label == CUDA_N_LABEL
    })
}

/// `true` si el índice elegido es la fila rocm:N (misma `EmbedderChoice`
/// que `ROCm`, pero con índice que teclear; persiste `cuda:N`).
#[must_use]
pub fn is_rocm_n_row(rows: &[(EmbedderChoice, String)], index: usize) -> bool {
    rows.get(index).is_some_and(|(choice, label)| {
        *choice == EmbedderChoice::LocalRocm && label == ROCM_N_LABEL
    })
}

/// Pide el índice N para `cuda:N` (V-08/V-10/V-14, S7): re-pregunta hasta un
/// número no vacío; un script agotado aborta tipado, nunca se inventa.
pub fn ask_cuda_device(ui: &dyn Ui) -> Result<String, WizardError> {
    ask_gpu_index(ui, "cuda:N")
}

/// Pide el índice N para la fila rocm:N (ADR-028): el prompt nombra la fila
/// ROCm pero el device persistido sigue siendo `cuda:N` (shim HIP).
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

/// Última fila de V-10: cancelar no elige nada (`UserAborted`), así que no es
/// una variante de [`EmbedderChoice`].
pub const CANCEL_LABEL: &str = "Cancel";

/// Texto del badge que ve el usuario (D8.2), uno por estado.
pub(super) fn badge_label(badge: Badge) -> &'static str {
    match badge {
        Badge::Recommended => "recommended",
        Badge::Viable => "viable",
        Badge::NotRecommended => "not recommended",
        Badge::Unknown => "unknown",
    }
}

/// Marcador visual del badge: el que abre la línea de recomendación.
pub(super) fn recommendation_marker(badge: Badge) -> &'static str {
    match badge {
        Badge::Recommended => "✅",
        Badge::Viable => "⚠️",
        Badge::NotRecommended => "⛔",
        Badge::Unknown => "❔",
    }
}

/// Confirmación de dos vías sobre el puerto existente (ADR-019 §4.2 no tiene
/// `confirm`): fila 0 = «Sí». `No`, Esc o un script agotado abortan tipado.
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

/// `ask_non_empty` sin eco: clave/token via `input_secret` (L2-7). La clave
/// no puede volver a cero en un terminal (headless o real).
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
    use crate::ports::{GpuInfo, GpuVendor, HostFacts};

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
            gpus: if gpu { vec![nvidia(None)] } else { Vec::new() },
        }
    }

    fn facts_with(gpus: Vec<GpuInfo>) -> HostFacts {
        HostFacts {
            ram_total_gb: Some(16.0),
            ram_available_gb: Some(16.0),
            gpus,
        }
    }

    /// D8.2: los cuatro estados tienen un marcador y un texto fijos — son los
    /// que ve el usuario en la confirmación previa a la descarga.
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

    /// ADR-020 (enmienda 2026-12-03): CUDA solo existe si la sonda vio GPU;
    /// el resto de filas y su orden no cambian con el hardware. S7: tras
    /// CUDA va la fila cuda:N (misma elección, con índice que teclear).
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
            "sin GPU no hay fila CUDA"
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
            "con GPU la fila CUDA va segunda y cuda:N tercera"
        );
        assert!(is_cuda_n_row(&con_gpu, 2), "la tercera fila es cuda:N");
        assert!(!is_cuda_n_row(&con_gpu, 1), "CUDA no es cuda:N");
        assert!(!is_cuda_n_row(&con_gpu, 99), "fuera de rango no es cuda:N");
    }

    /// ADR-027/028: la fila CUDA muestra badge + CC medido; bajo 7.5 añade
    /// la rueda cu126 (la única que compila esas arch). Sin CC, badge solo.
    #[test]
    fn cuda_row_shows_the_measured_cc() {
        let cuda_label = |cc: Option<(u8, u8)>| {
            embedder_rows(&facts_with(vec![nvidia(cc)]))
                .into_iter()
                .map(|(_, label)| label)
                .find(|label| label.starts_with("CUDA"))
                .expect("con GPU hay fila CUDA")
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

    /// ADR-028: matriz por vendor — cada vendor detectado ofrece su bloque
    /// (fila + fila :N con badge); el vendor equivocado jamás es opción
    /// seleccionable y su línea bloqueada nombra la GPU detectada.
    #[test]
    fn rows_are_vendor_gated_with_blocked_lines_for_the_other_vendor() {
        // Solo AMD: CPU + ROCm + rocm:N + API + Later; CUDA bloqueada.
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
            "CUDA jamás es seleccionable en un host AMD: {labels:?}"
        );
        assert!(is_rocm_n_row(&rows, 2), "tercera fila es rocm:N");
        assert!(!is_rocm_n_row(&rows, 1));
        assert_eq!(
            blocked_vendor_lines(&amd_only),
            ["CUDA [NVIDIA] — not for your AMD GPU (detected: amd, gfx1100) [Blocked option]"]
        );
        // Sin gfx sonda, la línea bloqueada omite el detalle gfx.
        assert_eq!(
            blocked_vendor_lines(&facts_with(vec![amd(None)])),
            ["CUDA [NVIDIA] — not for your AMD GPU (detected: amd) [Blocked option]"]
        );

        // Solo NVIDIA: simétrico, con CC en la línea bloqueada.
        let nv_only = facts_with(vec![nvidia(Some((8, 6)))]);
        let rows = embedder_rows(&nv_only);
        assert!(
            rows.iter()
                .all(|(choice, _)| *choice != EmbedderChoice::LocalRocm),
            "ROCm jamás es seleccionable en un host NVIDIA: {rows:?}"
        );
        assert_eq!(
            blocked_vendor_lines(&nv_only),
            ["ROCm [AMD] — not for your NVIDIA GPU (detected: nvidia, cc 8.6) [Blocked option]"]
        );

        // Ambos vendors: los dos bloques, sin líneas bloqueadas.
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

        // Ninguno: sin filas GPU y sin bloqueadas (AC-d histórico).
        assert!(blocked_vendor_lines(&facts(false)).is_empty());
    }

    /// ADR-028: la fila rocm:N persiste `cuda:N` (shim HIP), igual que cuda:N.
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
            ask_rocm_device(&ui).expect("índice válido"),
            "cuda:3",
            "rocm:N persiste cuda:N (HIP)"
        );
    }

    /// S7: el índice N se teclea (default 0); vacío o letras re-preguntan,
    /// un script agotado aborta tipado.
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
