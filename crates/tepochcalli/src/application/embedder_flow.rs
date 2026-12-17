//! Etapas I2/I3: menú → gate → config atómica (split de `embedder_menu.rs`,
//! S3). El buzón de preselección y el menú V-10 quedan en `embedder_menu.rs`;
//! aquí viven el plan resuelto, los remates por ruta y los gates. Se
//! re-exporta desde `embedder_menu.rs` para conservar sus caminos públicos.

use std::path::Path;

use crate::domain::{EmbedderChoice, Provider, WizardError};
use crate::ports::HostFacts;

use super::embedder_config::{
    config_text, external_config, local_config, none_config, with_trust_remote_code, write_config,
    I3_EXTERNAL_HEADER, I3_LOCAL_HEADER, I3_NONE_HEADER,
};
use super::embedder_estimate::{badge_row, download_line, probe_free_id, probe_free_id_named};
use super::embedder_gate::{gate_and_report, take_remote_code_consent, GateRequest};
use super::embedder_options::{ask_confirm, ask_non_empty, ask_secret_non_empty, select_embedder};
use super::embedder_types::{take_preselected, Phase6Deps, Phase6Report, Preselected, PresetModel};

/// Install (I2/I3): menu → gate → atomic config. Un id rechazado (`E_MODEL_INVALID` del
/// pre-filtro o del gate) vuelve al menú sin escribir nada; cualquier otro
/// fallo propaga tipado (§5.4).
pub fn run_phase6(deps: &Phase6Deps<'_>, vault: &Path) -> Result<Phase6Report, WizardError> {
    // S7: device explícito de la fila cuda:N del menú de esta llamada. Viaja
    // fuera del buzón (fila+hechos+preset) porque el buzón se consume antes.
    let mut menu_device: Option<String> = None;
    loop {
        // El re-enter por id inválido vuelve a preguntar: el buzón solo se
        // consume una vez (L5-1: un probe real por corrida).
        let preselected = match take_preselected() {
            Some(preselected) => preselected,
            None => {
                let (choice, facts, device) = select_embedder(deps.ui, deps.host)?;
                menu_device = device;
                Preselected {
                    choice,
                    facts,
                    preset: None,
                }
            }
        };
        match preselected.choice {
            EmbedderChoice::LocalCpu | EmbedderChoice::LocalCuda | EmbedderChoice::LocalRocm => {
                // La fila de V-10 decide el device: no hay segundo prompt (H9).
                // `--model` ya lo resolvió (configurado o cpu) en el buzón; la
                // fila cuda:N del menú lo trae explícito en `menu_device`.
                let owned;
                let device = match preselected.preset.as_ref() {
                    Some(preset) => preset.device.as_str(),
                    None => {
                        owned = menu_device
                            .clone()
                            .or_else(|| preselected.choice.device(None).map(str::to_string));
                        owned.as_deref().unwrap_or("cpu")
                    }
                };
                match finish_free_id(
                    deps,
                    vault,
                    device,
                    &preselected.facts,
                    preselected.preset.as_ref(),
                ) {
                    // En headless no hay menú al que volver: propagar el
                    // rechazo tipado para que el panel correctivo nombre la
                    // re-entrada.
                    Err(WizardError::ModelInvalid) if !deps.non_interactive => {
                        deps.ui.panel(
                            "E_MODEL_INVALID",
                            "The ID was rejected; returning to the menu without writing config. \
                             Re-enter with: `uvx tepochcalli config embedder`.",
                        );
                        continue;
                    }
                    Ok(mut report) => {
                        // ADR-028: el vendor de la fila viaja en el reporte
                        // (solo memoria) hasta el sync de I5.
                        report.vendor = super::embedder_options::choice_vendor(preselected.choice);
                        return Ok(report);
                    }
                    outcome => return outcome,
                }
            }
            EmbedderChoice::ExternalApi => {
                return finish_external(deps, vault, preselected.preset.as_ref())
            }
            EmbedderChoice::ConfigureLater => return finish_later(vault),
        }
    }
}

/// Escribe la config local con la constancia de la concesión (si la hubo).
/// El writer es el mismo de siempre (tmp+rename, permisos 600); la clave
/// `trust_remote_code` solo aparece tras un «Sí» explícito en interactivo.
fn write_local_config(
    vault: &Path,
    header: &str,
    model: &str,
    revision: Option<&str>,
    device: &str,
) -> Result<(), WizardError> {
    let body = local_config(header, model, revision, device);
    let body = if take_remote_code_consent() {
        with_trust_remote_code(&body)
    } else {
        body
    };
    write_config(vault, &body)
}

fn finish_free_id(
    deps: &Phase6Deps<'_>,
    vault: &Path,
    device: &str,
    facts: &HostFacts,
    preset: Option<&PresetModel>,
) -> Result<Phase6Report, WizardError> {
    let free = match preset {
        Some(preset) => probe_free_id_named(
            deps.ui,
            deps.http,
            device,
            &preset.model,
            preset.revision.as_deref(),
        )?,
        None => probe_free_id(deps.ui, deps.http, device)?,
    };
    // La clasificación va en la confirmación PREVIA a la descarga: el gate es
    // quien baja el modelo. «No» no escribe config ni materializa nada.
    deps.ui
        .panel("Model recommendation", &badge_row(&free.estimate, facts));
    // El peso a descargar (filtrado, del modelo y revisión elegidos) se dice
    // ANTES de tocar la red de descarga: entre la confirmación y el primer
    // byte. Sin metadatos ⇒ `unknown (offline)`, nunca un cero.
    deps.ui.panel("Download", &download_line(&free.estimate));
    // `--model` ya es la decisión explícita del usuario: sin confirmación.
    if preset.is_none()
        && !deps.non_interactive
        && !ask_confirm(deps.ui, "Download the model and continue?")?
    {
        return Err(WizardError::UserAborted);
    }
    let gate = gate_and_report(
        deps.ui,
        deps.proc,
        vault,
        GateRequest {
            model_id: &free.id,
            revision: Some(&free.revision),
            device: Some(&free.device),
            token: free.token.as_deref(),
            verify: true,
        },
        &deps.cancel,
        deps.non_interactive,
    )?;
    write_local_config(
        vault,
        I3_LOCAL_HEADER,
        &free.id,
        Some(&free.revision),
        &free.device,
    )?;
    let mut report = Phase6Report::pending_local(free.id, Some(free.revision), Some(free.device));
    report.dims = Some(gate.dims);
    report.rss_peak_bytes = Some(gate.rss_peak_bytes);
    Ok(report)
}

fn finish_external(
    deps: &Phase6Deps<'_>,
    vault: &Path,
    preset: Option<&PresetModel>,
) -> Result<Phase6Report, WizardError> {
    // V-12 ya respondió antes de V-05: el ID y la clave viven en el buzón y
    // no se vuelven a pedir bajo la barra (grafo del dueño).
    let (model, api_key, api_base, last_probe) = match preset {
        Some(preset) => (
            preset.model.clone(),
            preset.api_key.clone().ok_or(WizardError::UserAborted)?,
            preset.api_base.clone(),
            preset.last_probe,
        ),
        None => {
            let model = ask_non_empty(
                deps.ui,
                "External model (e.g. openai/text-embedding-3-small)",
            )?;
            // shortcut: la ruta sin buzón (scriptada) no pide base: pasa
            // `None` y la config queda como antes de beta.17; la pantalla
            // V-12 con sus tres campos es el camino del wizard.
            // shortcut: no provider-wide key check exists; a mistyped key
            // surfaces as E_API_AUTH at first embed (spec-embeddings edge table).
            let key =
                ask_secret_non_empty(deps.ui, "API key (only stored in the gitignored config)")?;
            (model, key, None, None)
        }
    };
    write_config(
        vault,
        &external_config(
            I3_EXTERNAL_HEADER,
            &model,
            &api_key,
            api_base.as_deref(),
            last_probe,
        ),
    )?;
    Ok(Phase6Report {
        provider: Provider::Api.as_str().to_string(),
        model: Some(model),
        revision: None,
        device: None,
        vendor: None,
        dims: None,
        rss_peak_bytes: None,
        api_base,
        last_probe,
    })
}

fn finish_later(vault: &Path) -> Result<Phase6Report, WizardError> {
    write_config(vault, &none_config(I3_NONE_HEADER))?;
    Ok(Phase6Report::configure_later())
}

/// Plan resuelto para I2/I3: lo que el buzón (V-14/V-11/V-12, `--model`)
/// decidió, sin volver a preguntar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallPlan {
    /// Descargar este modelo en I2 y escribirlo en I3.
    Local {
        model: String,
        revision: Option<String>,
        device: String,
        /// Vendor de la fila elegida (ADR-028): solo en memoria; el TOML
        /// guarda `device` y el sync de I5 lo lee de aquí vía el reporte.
        vendor: Option<crate::ports::GpuVendor>,
    },
    /// Sin pesos locales: I3 escribe la config con la clave, su `api_base` si
    /// el usuario la dio en V-12 (beta.17) y la evidencia del probe con éxito
    /// (S8; `None` = sin esas claves en el TOML).
    External {
        model: String,
        api_key: String,
        api_base: Option<String>,
        last_probe: Option<super::embedder_types::LastProbe>,
    },
    /// Ruta 5: config `none`, sin modelo ni gate.
    Later,
}

/// Toma el buzón UNA vez y lo devuelve como plan (`None` = buzón vacío o
/// elección local sin modelo — el caller lo diagnostica como uso, nunca
/// como degradado silencioso).
#[must_use]
pub fn take_install_plan() -> Option<InstallPlan> {
    let preselected = take_preselected()?;
    match (preselected.choice, preselected.preset) {
        (EmbedderChoice::ConfigureLater, _) => Some(InstallPlan::Later),
        (EmbedderChoice::ExternalApi, Some(preset)) => Some(InstallPlan::External {
            model: preset.model,
            api_key: preset.api_key?,
            api_base: preset.api_base,
            last_probe: preset.last_probe,
        }),
        (
            EmbedderChoice::LocalCpu | EmbedderChoice::LocalCuda | EmbedderChoice::LocalRocm,
            Some(preset),
        ) => {
            let vendor = super::embedder_options::choice_vendor(preselected.choice);
            Some(InstallPlan::Local {
                model: preset.model,
                revision: preset.revision,
                device: preset.device,
                vendor,
            })
        }
        _ => None,
    }
}

/// I3: escribe SOLO `tepochcalli.toml` desde el plan ya resuelto — sin
/// prompts, sin descarga, sin gate. La constancia `trust_remote_code` llega
/// en I5 (`apply_trust_consent`), tras el consentimiento del gate.
pub fn write_install_config(vault: &Path, plan: &InstallPlan) -> Result<(), WizardError> {
    match plan {
        InstallPlan::Local {
            model,
            revision,
            device,
            vendor: _,
        } => write_config(
            vault,
            &local_config(I3_LOCAL_HEADER, model, revision.as_deref(), device),
        ),
        InstallPlan::External {
            model,
            api_key,
            api_base,
            last_probe,
        } => write_config(
            vault,
            &external_config(
                I3_EXTERNAL_HEADER,
                model,
                api_key,
                api_base.as_deref(),
                *last_probe,
            ),
        ),
        InstallPlan::Later => write_config(vault, &none_config(I3_NONE_HEADER)),
    }
}

/// I5: gate `test-embed` sobre el venv ya construido y el snapshot que dejó
/// I2 — sin preguntar, sin escribir config. Verifica el snapshot
/// materializado y publica el panel «Embedding OK».
pub fn run_install_gate(
    deps: &Phase6Deps<'_>,
    vault: &Path,
    model: &str,
    revision: Option<&str>,
    device: &str,
    token: Option<&str>,
) -> Result<Phase6Report, WizardError> {
    let gate = gate_and_report(
        deps.ui,
        deps.proc,
        vault,
        GateRequest {
            model_id: model,
            revision,
            device: Some(device),
            token,
            verify: true,
        },
        &deps.cancel,
        deps.non_interactive,
    )?;
    Ok(Phase6Report {
        provider: Provider::Local.as_str().to_string(),
        model: Some(model.to_string()),
        revision: revision.map(str::to_string),
        device: Some(device.to_string()),
        vendor: None,
        dims: Some(gate.dims),
        rss_peak_bytes: Some(gate.rss_peak_bytes),
        api_base: None,
        last_probe: None,
    })
}

/// I5: aplica la constancia `trust_remote_code` que el gate consintió en
/// interactivo (`true` = se añadió). Sin concesión no toca la config.
pub fn apply_trust_consent(vault: &Path) -> Result<bool, WizardError> {
    if !take_remote_code_consent() {
        return Ok(false);
    }
    let body = config_text(vault).ok_or(WizardError::Internal)?;
    write_config(vault, &with_trust_remote_code(&body))?;
    Ok(true)
}
