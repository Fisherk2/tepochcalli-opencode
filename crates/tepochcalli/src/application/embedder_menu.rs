//! Etapas I2/I3: V-10 menu + test-embed gate + materialización verificada del snapshot
//! + atomic config (T11, T6/D59).
//!
//! Este módulo es el orquestador y el modelo de datos: el buzón de preselección de
//! V-14/V-11/V-12 y el cambio de device de V-08 viven aquí para que I2/I3 y el
//! cambio C1–C3 consuman la MISMA respuesta sin duplicar prompts ni estado. El plan
//! resuelto y los remates por ruta viven al lado, en `embedder_flow.rs`.
//!
//! Los `pub use` de abajo conservan los caminos que ya consumían el cambio,
//! `installer` y `main`.

use std::cell::RefCell;
use std::path::Path;

use crate::domain::{EmbedderChoice, WizardError};
use crate::ports::{HostProbe, HttpClient, Ui};

use super::embedder_types::store_preselected;
pub use super::embedder_types::{LastProbe, Preselected, PresetModel};
use super::text::config_value;

pub use super::embedder_flow::{
    apply_trust_consent, run_install_gate, run_phase6, take_install_plan, write_install_config,
    InstallPlan,
};
pub use super::embedder_types::{
    has_preselected, take_preselected, Phase6Deps, Phase6Report, Provenance,
};

use super::embedder_config::write_config;
pub use super::embedder_config::{
    compensate_phase6, config_path, litellm_config_present, read_completed_report,
};
pub use super::embedder_options::embedder_rows;
pub(crate) use super::embedder_options::select_embedder;
pub use super::embedder_options::{
    ask_cuda_device, ask_rocm_device, blocked_vendor_lines, choice_vendor, is_cuda_n_row,
    is_rocm_n_row,
};
pub(super) use super::embedder_options::{ask_non_empty, ask_secret_non_empty};
pub(crate) use super::embedder_options::{cuda_cc_suffix, rocm_gfx_suffix};

/// Primera interacción del install (V-10/V-11): elige embedder y guarda la
/// elección para I2/I3. Se ejecuta dentro de `run_stages`, antes de I1, para que
/// la barra de hitos sea la dueña de la pantalla; desde C2 no hay watcher de
/// teclas ni pantalla alternativa. V-05 es otra cosa: la confirmación previa
/// de `cli/home.rs`.
pub fn preselect_embedder(ui: &dyn Ui, host: &dyn HostProbe) -> Result<(), WizardError> {
    // S7: el override de la fila cuda:N se descarta aquí — este buzón es el
    // camino headless/scriptado (la fila interactiva se responde en V-14 y
    // viaja con su device en el preset).
    let (choice, facts, _) = select_embedder(ui, host)?;
    store_preselected(Preselected {
        choice,
        facts,
        preset: None,
    });
    Ok(())
}

/// V-14/V-10 ya respondida: guarda la fila elegida SIN volver a preguntar.
/// El llamador (CLI) es quien pintó la pantalla y recogió la tecla.
pub fn preselect_choice(choice: EmbedderChoice, host: &dyn HostProbe) {
    store_preselected(Preselected {
        choice,
        facts: host.snapshot(),
        preset: None,
    });
}

/// V-12 ya respondida: ID, clave, base opcional y evidencia del probe con
/// éxito viajan en memoria (`api_key` nunca se imprime ni se escribe antes
/// de V-05). `run_phase6` y el cambio consumen el buzón en vez de volver a
/// preguntar bajo la barra de progreso. `api_base = None` (o vacío) = sin
/// base: no se escribe la clave. `last_probe = None` = skip/fallo/sin UI:
/// el builder no escribe claves `last_probe_*`.
pub fn preselect_external_model(
    model: &str,
    api_base: Option<&str>,
    api_key: &str,
    last_probe: Option<LastProbe>,
    host: &dyn HostProbe,
) {
    store_preselected(Preselected {
        choice: EmbedderChoice::ExternalApi,
        facts: host.snapshot(),
        preset: Some(PresetModel {
            model: model.to_string(),
            revision: None,
            device: "cpu".to_string(),
            api_key: Some(api_key.to_string()),
            api_base: api_base
                .map(str::trim)
                .filter(|base| !base.is_empty())
                .map(str::to_string),
            last_probe,
        }),
    });
}

/// V-11 ya respondida: fija el ID local con el dispositivo de la fila V-14.
/// ADR-028: la fila elegida manda (`LocalRocm` persiste `device = "cuda"`
/// igual que CUDA; sin la fila, el device solo no distingue el vendor).
pub fn preselect_local_model(
    model: &str,
    device: &str,
    choice: EmbedderChoice,
    host: &dyn HostProbe,
) {
    store_preselected(Preselected {
        choice,
        facts: host.snapshot(),
        preset: Some(PresetModel {
            model: model.to_string(),
            revision: None,
            device: device.to_string(),
            api_key: None,
            api_base: None,
            last_probe: None,
        }),
    });
}

/// V-08: cambiar SOLO `[embedding].device`; sin descarga, sin re-index y sin
/// tocar el modelo ni la clave. Reescritura atómica con permisos 600.
pub fn set_embedder_device(vault: &Path, device: &str) -> Result<(), WizardError> {
    if !crate::domain::is_valid_device(device) {
        return Err(WizardError::ModelInvalid);
    }
    let path = config_path(vault);
    let body = std::fs::read_to_string(&path).map_err(|_| WizardError::Internal)?;
    let mut out = String::new();
    let mut replaced = false;
    for line in body.lines() {
        if line.trim_start().starts_with("device") && line.contains('=') {
            out.push_str(&format!("device = \"{device}\"\n"));
            replaced = true;
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    if !replaced {
        if !out.contains("[embedding]") {
            out.push_str("[embedding]\n");
        }
        out.push_str(&format!("device = \"{device}\"\n"));
    }
    write_config(vault, &out)
}

/// `--model`: fija la fila local con el device ya configurado (o `cpu`) y
/// encola el ID/revisión explícitos. S7: `--device` gana al TOML vivo cuando
/// es válido; sin él se conserva el `cuda:N` vivo (misma regla que el install).
/// No pregunta nada; el gate sigue siendo quien materializa y verifica antes
/// de escribir la config.
pub fn preselect_model(
    vault: &Path,
    model: &str,
    revision: Option<&str>,
    device: Option<&str>,
    host: &dyn HostProbe,
) {
    // Read-only: la config puede no existir todavía (install nuevo ⇒ cpu).
    let body = std::fs::read_to_string(config_path(vault)).unwrap_or_default();
    let live = config_value(&body, "device");
    let wanted = device.filter(|candidate| crate::domain::is_valid_device(candidate));
    let facts = host.snapshot();
    // ADR-028: sin fila (ruta `--model`), el vendor sale de la sonda: solo
    // AMD ⇒ LocalRocm; con NVIDIA presente manda CUDA (precedencia
    // declarada, espejo de Update/resume).
    let amd_only = facts.gpu_for(crate::ports::GpuVendor::Amd).is_some()
        && facts.gpu_for(crate::ports::GpuVendor::Nvidia).is_none();
    let (choice, device) = match wanted
        .or(live.as_deref())
        .filter(|device| device.starts_with("cuda"))
    {
        Some(device) => (
            if amd_only {
                EmbedderChoice::LocalRocm
            } else {
                EmbedderChoice::LocalCuda
            },
            device.to_string(),
        ),
        None => (EmbedderChoice::LocalCpu, "cpu".to_string()),
    };
    store_preselected(Preselected {
        choice,
        facts,
        preset: Some(PresetModel {
            model: model.to_string(),
            revision: revision.map(str::to_string),
            device,
            api_key: None,
            api_base: None,
            last_probe: None,
        }),
    });
}

thread_local! {
    /// Línea de descarga calculada en V-11/V-12 para que la confirmación V-05
    /// de la MISMA corrida la muestre sin repetir la sonda de red.
    static DOWNLOAD_PREVIEW: RefCell<Option<String>> = const {
        RefCell::new(None)
    };
}

/// Guarda la línea de descarga de V-11/V-12 para la confirmación V-05.
pub fn remember_download_preview(line: String) {
    DOWNLOAD_PREVIEW.with(|cell| *cell.borrow_mut() = Some(line));
}

/// Línea de descarga ya calculada en esta corrida, si la hay.
#[must_use]
pub fn download_preview() -> Option<String> {
    DOWNLOAD_PREVIEW.with(|cell| cell.borrow().clone())
}

/// Sonda el modelo tecleado en V-11 y devuelve su línea de descarga (filtrada,
/// del modelo y revisión elegidos) para mostrarla ANTES de confirmar.
#[must_use]
pub fn probe_download_line(http: &dyn HttpClient, model: &str) -> String {
    super::embedder_estimate::probe_download_line(http, model)
}
