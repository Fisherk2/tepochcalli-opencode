//! Filas de V-10 y entradas de teclado de las etapas de embedder.
//!
//! El menú no ofrece modelos: ofrece **cómo ejecutar** el embedder. El orden
//! de filas es [`embedder_rows`] (datos puros) y el ID de HuggingFace se
//! teclea siempre después, en V-11/V-12. Aquí también viven los inputs con
//! re-pregunta: un script agotado es `UserAborted`, nunca una suposición.

use crate::domain::{Badge, EmbedderChoice, WizardError};
use crate::ports::{HostFacts, HostProbe, Ui, NO_DEFAULT};

/// Filas de V-10 en orden (ADR-020, enmienda 2026-12-03; S7 añade cuda:N).
///
/// `CUDA` solo se ofrece si la sonda vio GPU: la detección ordena la lista,
/// pero nunca autoselecciona (D8.3), y un host sin GPU no ve una fila que no
/// puede correr. `Configurar después` y `Cancelar` cierran el menú siempre.
/// La fila `cuda:N` mapea al MISMO [`EmbedderChoice::LocalCuda`] (el dominio
/// no cambia): el llamador distingue la fila con [`is_cuda_n_row`] y pide el
/// índice con [`ask_cuda_device`].
#[must_use]
pub fn embedder_rows(facts: &crate::ports::HostFacts) -> Vec<(EmbedderChoice, String)> {
    let mut rows = vec![(
        EmbedderChoice::LocalCpu,
        "CPU — use the processor".to_string(),
    )];
    if let Some(gpu) = &facts.gpu {
        let suffix = cuda_cc_suffix(gpu.compute_capability);
        rows.push((
            EmbedderChoice::LocalCuda,
            format!("CUDA — use the GPU{suffix}"),
        ));
        rows.push((EmbedderChoice::LocalCuda, CUDA_N_LABEL.to_string()));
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
    let mut options: Vec<&str> = rows.iter().map(|(_, label)| label.as_str()).collect();
    options.push(CANCEL_LABEL);
    let index = ui.select("Embedding provider", &options, NO_DEFAULT)?;
    // La última fila (y cualquier índice fuera de rango) cancela: no hay
    // elección que escribir. La fila cuda:N pide su índice (S7).
    let (choice, is_cuda_n) = match rows.get(index) {
        Some((choice, _)) => (*choice, is_cuda_n_row(&rows, index)),
        None => return Err(WizardError::UserAborted),
    };
    let device = if is_cuda_n {
        Some(ask_cuda_device(ui)?)
    } else {
        None
    };
    Ok((choice, facts, device))
}

/// Etiqueta de la fila cuda:N de V-10/V-14 (S7): GPU concreta, sin autoselección.
pub const CUDA_N_LABEL: &str = "cuda:N — use a specific GPU (type N)";

/// `true` si el índice elegido es la fila cuda:N (misma `EmbedderChoice`
/// que `CUDA`, pero con índice que teclear).
#[must_use]
pub fn is_cuda_n_row(rows: &[(EmbedderChoice, String)], index: usize) -> bool {
    rows.get(index).is_some_and(|(choice, label)| {
        *choice == EmbedderChoice::LocalCuda && label == CUDA_N_LABEL
    })
}

/// Pide el índice N para `cuda:N` (V-08/V-10/V-14, S7): re-pregunta hasta un
/// número no vacío; un script agotado aborta tipado, nunca se inventa.
pub fn ask_cuda_device(ui: &dyn Ui) -> Result<String, WizardError> {
    loop {
        let raw = ui.input("GPU index N for cuda:N", Some("0"))?;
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
    use super::{ask_cuda_device, embedder_rows, is_cuda_n_row};
    use crate::domain::EmbedderChoice;
    use crate::ports::{GpuInfo, HostFacts};

    fn facts(gpu: bool) -> HostFacts {
        HostFacts {
            ram_total_gb: Some(16.0),
            ram_available_gb: Some(16.0),
            gpu: gpu.then(|| GpuInfo {
                name: "nvidia".to_string(),
                compute_capability: None,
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

    /// ADR-027: la fila CUDA muestra el CC medido; bajo 7.5 añade la rueda
    /// cu126 (la única que compila esas arch). Sin CC, la etiqueta histórica.
    #[test]
    fn cuda_row_shows_the_measured_cc() {
        let with_cc = |cc: Option<(u8, u8)>| HostFacts {
            ram_total_gb: Some(16.0),
            ram_available_gb: Some(16.0),
            gpu: Some(GpuInfo {
                name: "nvidia".to_string(),
                compute_capability: cc,
            }),
        };
        let cuda_label = |cc: Option<(u8, u8)>| {
            embedder_rows(&with_cc(cc))
                .into_iter()
                .map(|(_, label)| label)
                .find(|label| label.starts_with("CUDA"))
                .expect("con GPU hay fila CUDA")
        };
        assert_eq!(
            cuda_label(Some((6, 1))),
            "CUDA — use the GPU (cc 6.1, cu126 wheel)"
        );
        assert_eq!(cuda_label(Some((8, 6))), "CUDA — use the GPU (cc 8.6)");
        assert_eq!(cuda_label(None), "CUDA — use the GPU");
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
