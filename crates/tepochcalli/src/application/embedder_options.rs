//! Filas de V-10 y entradas de teclado de las etapas de embedder.
//!
//! El menú no ofrece modelos: ofrece **cómo ejecutar** el embedder. El orden
//! de filas es [`embedder_rows`] (datos puros) y el ID de HuggingFace se
//! teclea siempre después, en V-11/V-12. Aquí también viven los inputs con
//! re-pregunta: un script agotado es `UserAborted`, nunca una suposición.

use crate::domain::{Badge, EmbedderChoice, WizardError};
use crate::ports::{Ui, NO_DEFAULT};

/// Filas de V-10 en orden (ADR-020, enmienda 2026-12-03).
///
/// `CUDA` solo se ofrece si la sonda vio GPU: la detección ordena la lista,
/// pero nunca autoselecciona (D8.3), y un host sin GPU no ve una fila que no
/// puede correr. `Configurar después` y `Cancelar` cierran el menú siempre.
#[must_use]
pub fn embedder_rows(facts: &crate::ports::HostFacts) -> Vec<(EmbedderChoice, &'static str)> {
    let mut rows = vec![(EmbedderChoice::LocalCpu, "CPU — use the processor")];
    if facts.gpu.is_some() {
        rows.push((EmbedderChoice::LocalCuda, "CUDA — use the GPU"));
    }
    rows.push((
        EmbedderChoice::ExternalApi,
        "API Key — use OpenAI's Embeddings API",
    ));
    rows.push((
        EmbedderChoice::ConfigureLater,
        "Configure later (no index, RAG degraded)",
    ));
    rows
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
    use super::embedder_rows;
    use crate::domain::EmbedderChoice;
    use crate::ports::{GpuInfo, HostFacts};

    fn facts(gpu: bool) -> HostFacts {
        HostFacts {
            ram_total_gb: Some(16.0),
            ram_available_gb: Some(16.0),
            gpu: gpu.then(|| GpuInfo {
                name: "nvidia".to_string(),
            }),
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
    /// el resto de filas y su orden no cambian con el hardware.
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
        let con_gpu: Vec<EmbedderChoice> = embedder_rows(&facts(true))
            .into_iter()
            .map(|(choice, _)| choice)
            .collect();
        assert_eq!(
            con_gpu,
            [
                EmbedderChoice::LocalCpu,
                EmbedderChoice::LocalCuda,
                EmbedderChoice::ExternalApi,
                EmbedderChoice::ConfigureLater,
            ],
            "con GPU la fila CUDA va segunda"
        );
    }
}
