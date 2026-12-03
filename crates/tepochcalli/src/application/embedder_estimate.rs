//! Estimación pre-descarga vía API de HF (D8.1).
//!
//! El wizard NUNCA presenta una estimación como promesa: `Provenance` califica
//! la cifra y el gate sigue siendo la verdad de campo. La API no es solo una
//! cifra: de ella sale el SHA-40 que se pinea, así que sin respuesta no hay
//! pick local (el error se propaga tipado, nunca se escribe `local` sin pin).

use crate::domain::{is_sha40_revision, Badge, ResourceFacts, WizardError};
use crate::ports::{HostFacts, HttpClient, Ui};

use super::embedder_menu::Provenance;
use super::embedder_options::ask_non_empty;
use super::text::{is_plausible_hf_id, json_raw, json_string};

/// HF API base for pre-download estimates (D8.1).
pub(super) const HF_API_BASE: &str = "https://huggingface.co/api/models/";
/// fp32 resident estimate: params × 4 B × 1.3 overhead, shown in MB.
const BYTES_PER_PARAM: f64 = 4.0;
const RESIDENT_OVERHEAD: f64 = 1.3;
pub(super) const BYTES_PER_MB: f64 = 1_000_000.0;

/// Bytes → MB enteros (truncado). Una sola fórmula para todos los paneles:
/// F6, id libre y swap muestran la MISMA cifra para el mismo RSS medido.
pub(super) fn measured_mb(bytes: u64) -> u64 {
    (bytes as f64 / BYTES_PER_MB) as u64
}
/// Tags that mark an HF repo as an embedding model (D8.1 pre-filter).
const EMBEDDING_TAGS: &[&str] = &[
    "sentence-similarity",
    "feature-extraction",
    "sentence-transformers",
    // ADR-020 §4.4: filtro de SUGERENCIA de V-11, no guarda de seguridad.
    "embeddings",
    "text-embeddings-inference",
    "text-embeddings",
    "embedding",
];

/// HF metadata reading for the free-id estimate (D8.1). `embedding_tag` is
/// `None` when the metadata carries no tag signal at all (the gate then
/// decides); `Some(false)` with a positive tag signal rejects before any
/// download. Missing fetch degrades to "sin dato", never an install failure.
pub(super) struct HfEstimate {
    pub(super) gated: bool,
    pub(super) embedding_tag: Option<bool>,
    /// SHA de la revisión que sirve HF para este repo: el pin que F6 pasa al
    /// gate y escribe en `[embedding].revision` (D59).
    pub(super) sha: Option<String>,
    ram_mb: Option<u64>,
    disk_mb: Option<u64>,
}

fn after<'a>(text: &'a str, marker: &str) -> Option<&'a str> {
    text.find(marker).map(|i| &text[i + marker.len()..])
}

fn json_number_after(text: &str, marker: &str) -> Option<f64> {
    let value = after(text, marker)?
        .trim_start()
        .strip_prefix(':')?
        .trim_start();
    let digits: String = value
        .chars()
        .take_while(|c| {
            c.is_ascii_digit() || *c == '.' || *c == 'e' || *c == 'E' || *c == '+' || *c == '-'
        })
        .collect();
    digits.parse().ok()
}

pub(super) fn parse_hf_metadata(body: &[u8]) -> HfEstimate {
    // shortcut: substring match on the tag block; the gate stays the ground
    // truth, so a future HF shape change only costs an extra download.
    let text = String::from_utf8_lossy(body);
    let gated = !matches!(json_raw(&text, "gated"), None | Some("false"));
    let embedding_tag = if EMBEDDING_TAGS.iter().any(|tag| text.contains(*tag)) {
        Some(true)
    } else if text.contains("\"tags\"") || text.contains("\"pipeline_tag\"") {
        Some(false)
    } else {
        None
    };
    let ram_mb = after(&text, "\"parameters\"")
        .and_then(|params| json_number_after(params, "\"total\""))
        .map(|params| (params * BYTES_PER_PARAM * RESIDENT_OVERHEAD / BYTES_PER_MB) as u64);
    let disk_mb = after(&text, "\"siblings\"").and_then(|siblings| {
        let array = siblings.split(']').next().unwrap_or_default();
        let mut total = 0u64;
        let mut found = false;
        for chunk in array.split("\"size\"").skip(1) {
            let digits: String = chunk
                .trim_start()
                .strip_prefix(':')
                .map(str::trim_start)
                .unwrap_or_default()
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if let Ok(size) = digits.parse::<u64>() {
                total += size;
                found = true;
            }
        }
        found.then_some((total as f64 / BYTES_PER_MB) as u64)
    });
    HfEstimate {
        gated,
        embedding_tag,
        sha: json_string(&text, "sha"),
        ram_mb,
        disk_mb,
    }
}

pub(super) fn estimate_row(estimate: &HfEstimate) -> String {
    let known = estimate.ram_mb.is_some() || estimate.disk_mb.is_some();
    let provenance = if known {
        Provenance::Estimated.label()
    } else {
        "sin dato"
    };
    let disk = estimate
        .disk_mb
        .map(|mb| format!("{mb}MB"))
        .unwrap_or_else(|| "sin dato".to_string());
    let ram = estimate
        .ram_mb
        .map(|mb| format!("{mb}MB"))
        .unwrap_or_else(|| "sin dato".to_string());
    format!("💾 {disk} ({provenance}) · 🧠 {ram} ({provenance}) · 🎮 sin dato")
}

/// Clasifica el modelo **estimado** contra el hardware del host (D8.2). Mismos
/// umbrales que el catálogo retirado: ≥1.5× el peso residente ⇒ `Recommended`,
/// ≥1× ⇒ `Viable`, si no `NotRecommended`; sin cifra de RAM ⇒ `Unknown` (nunca
/// una cifra inventada). Un modelo que no cabe en la RAM total del host queda
/// `NotRecommended` sin GPU — aviso, no bloqueo (D8.3).
#[must_use]
pub(super) fn badge_for_estimate(
    estimate: &HfEstimate,
    facts: &HostFacts,
) -> (Badge, ResourceFacts) {
    let resource = ResourceFacts {
        disk_mb: estimate.disk_mb,
        ram_mb: estimate.ram_mb,
    };
    // `rec_ram_gb` sale del peso residente estimado: el modelo ya no declara
    // un mínimo, así que la cifra medida es el único presupuesto real.
    let Some(ram_mb) = estimate.ram_mb else {
        return (Badge::Unknown, resource);
    };
    let rec_gb = ram_mb as f64 / 1024.0;
    let Some(avail) = facts.ram_available_gb.or(facts.ram_total_gb) else {
        return (Badge::Unknown, resource);
    };
    let gpu_recommended = facts.ram_total_gb.is_some_and(|total| rec_gb > total);
    if gpu_recommended && facts.gpu.is_none() {
        return (Badge::NotRecommended, resource);
    }
    let badge = if avail >= rec_gb * 1.5 {
        Badge::Recommended
    } else if avail >= rec_gb {
        Badge::Viable
    } else {
        Badge::NotRecommended
    };
    (badge, resource)
}

/// Una línea para la confirmación previa a la descarga: marcador, etiqueta y
/// motivo con las cifras que se conocen (nunca una inventada).
#[must_use]
pub(super) fn badge_row(estimate: &HfEstimate, facts: &HostFacts) -> String {
    use super::embedder_options::{badge_label, recommendation_marker};

    let (badge, resource) = badge_for_estimate(estimate, facts);
    let avail = facts.ram_available_gb.or(facts.ram_total_gb);
    let ram = resource
        .ram_mb
        .map(|mb| format!("~{mb}MB residentes"))
        .unwrap_or_else(|| "peso residente sin dato".to_string());
    let reason = match badge {
        Badge::Recommended | Badge::Viable => match avail {
            Some(gb) => format!("{ram} frente a {gb:.1} GB disponibles"),
            None => format!("{ram} (sin dato de RAM del host)"),
        },
        Badge::NotRecommended => {
            let exceeds_host_ram = facts
                .ram_total_gb
                .zip(resource.ram_mb)
                .is_some_and(|(total, mb)| mb as f64 / 1024.0 > total);
            if exceeds_host_ram && facts.gpu.is_none() {
                format!(
                    "{ram}: no cabe en la RAM del host y no se detectó GPU \
                     (aviso, no bloqueo — D8.3)"
                )
            } else {
                match avail {
                    Some(gb) => format!("{ram} frente a {gb:.1} GB disponibles"),
                    None => format!("{ram} (sin dato de RAM del host)"),
                }
            }
        }
        Badge::Unknown => "sin datos de RAM del modelo o del host: no se clasifica".to_string(),
    };
    format!(
        "Recomendable: {} {} — {reason}",
        recommendation_marker(badge),
        badge_label(badge)
    )
}

/// Datos que establece un id libre antes del gate (ADR-020 §4.4-4.5): modelo,
/// revisión pineada, token de una descarga `gated` (solo al env del hijo) y
/// dispositivo ya decidido por la fila de V-10. El gate y su consentimiento
/// quedan en el caller.
pub(super) struct FreeId {
    pub(super) id: String,
    /// SHA-40 que HF sirve para este repo: es el único `revision` que puede
    /// escribirse (`None` no existe — sin catálogo no hay SHA de reserva).
    pub(super) revision: String,
    pub(super) token: Option<String>,
    pub(super) device: String,
    /// Metadata leída de HF: alimenta la clasificación previa a la descarga.
    pub(super) estimate: HfEstimate,
}

/// Única implementación de la política del id libre, compartida por F6 y el
/// swap: plausible → estimación HF → pin SHA-40 → rechazo no-embeddings →
/// panel `gated`/token. El dispositivo llega decidido (V-10: no se vuelve a
/// preguntar). Un `ModelInvalid` vuelve sin tocar disco; el caller decide si
/// añade su panel de re-entrada.
pub(super) fn probe_free_id(
    ui: &dyn Ui,
    http: &dyn HttpClient,
    device: &str,
) -> Result<FreeId, WizardError> {
    let id = ask_non_empty(
        ui,
        "HuggingFace model id (recommended: ibm-granite/granite-embedding-311m-multilingual-r2)",
    )?;
    if !is_plausible_hf_id(&id) {
        // El motivo lo declara quien lo diagnostica; el caller solo declara la
        // consecuencia (una causa por panel, sin generalizar a «no embeddings»).
        ui.panel(
            "ID no plausible",
            "Un id de HF tiene la forma org/modelo, sin URL ni espacios.",
        );
        return Err(WizardError::ModelInvalid);
    }
    // La revisión pineada es el `sha` del repo (provenance del snapshot). Sin
    // API no hay SHA de reserva: escribir `local` sin `revision` degradaba el
    // read path a `none` mientras el panel decía `local` (ADR-020 §4.1/C5.5),
    // así que la causa de red se propaga tipada en vez de seguir sin pin.
    let estimate = match http.get(&format!("{HF_API_BASE}{id}")) {
        Ok(body) => parse_hf_metadata(&body),
        Err(err) => {
            ui.panel(
                "Sin revisión",
                "La API de HF no responde: sin SHA de 40 hex no se fija la revisión \
                 ni se escribe config (ADR-020 §4.5).",
            );
            return Err(err);
        }
    };
    let Some(revision) = estimate.sha.clone().filter(|sha| is_sha40_revision(sha)) else {
        // Guarda antes del gate (primer connect de descarga): un sha que no
        // sea commit de 40 hex vuelve sin spawn (ADR-020 §4.5).
        ui.panel(
            "Revisión no pineable",
            "La API de HF no devolvió un SHA de 40 hex: se rechaza antes de conectar (ADR-020 §4.5).",
        );
        return Err(WizardError::ModelInvalid);
    };
    let mut token: Option<String> = None;
    if estimate.embedding_tag == Some(false) {
        ui.panel(
            "No es un modelo de embeddings",
            "Las etiquetas de HF no declaran un modelo de embeddings (ADR-020 §4.4).",
        );
        return Err(WizardError::ModelInvalid);
    }
    ui.panel("Estimación HuggingFace", &estimate_row(&estimate));
    if estimate.gated {
        ui.panel(
            "Modelo gated",
            "La API marca este repo como gated: la descarga pedirá HF_TOKEN.",
        );
        let raw = ui.input_secret("HF_TOKEN (opcional, solo para esta descarga)")?;
        let value = raw.trim().to_string();
        token = if value.is_empty() { None } else { Some(value) };
    }
    Ok(FreeId {
        id,
        revision,
        token,
        device: device.to_string(),
        estimate,
    })
}

#[cfg(test)]
mod tests {
    use super::{badge_for_estimate, badge_row, estimate_row, parse_hf_metadata, HfEstimate};
    use crate::domain::{Badge, ResourceFacts};
    use crate::ports::{GpuInfo, HostFacts};

    fn host(total: f64, avail: f64, gpu: bool) -> HostFacts {
        HostFacts {
            ram_total_gb: Some(total),
            ram_available_gb: Some(avail),
            gpu: gpu.then(|| GpuInfo {
                name: "nvidia".to_string(),
            }),
        }
    }

    fn estimate(ram_mb: Option<u64>) -> HfEstimate {
        HfEstimate {
            gated: false,
            embedding_tag: Some(true),
            sha: Some("1".repeat(40)),
            ram_mb,
            disk_mb: Some(470),
        }
    }

    /// D8.2 con los umbrales del catálogo retirado, ahora sobre el peso
    /// **estimado**: 1 GiB residente en 16 GB ⇒ ✅; en 1 GB ⇒ ⚠️; en 0.5 GB ⇒ ⛔.
    #[test]
    fn badge_classifies_the_estimate_against_the_host_ram() {
        let est = estimate(Some(1024));
        assert_eq!(
            badge_for_estimate(&est, &host(16.0, 16.0, false)).0,
            Badge::Recommended,
            "holgado: ≥1.5× el peso residente"
        );
        assert_eq!(
            badge_for_estimate(&est, &host(1.0, 1.0, false)).0,
            Badge::Viable,
            "justo: entra pero sin margen"
        );
        assert_eq!(
            badge_for_estimate(&est, &host(0.5, 0.5, false)).0,
            Badge::NotRecommended,
            "insuficiente"
        );
        assert_eq!(
            badge_for_estimate(&est, &host(16.0, 16.0, false)).1,
            ResourceFacts {
                disk_mb: Some(470),
                ram_mb: Some(1024)
            }
        );
    }

    /// Sin cifra de RAM del modelo no se clasifica ni se inventa el número:
    /// `Unknown` y los facts quedan en `None`.
    #[test]
    fn badge_without_an_estimate_is_unknown_and_carries_no_figure() {
        let (badge, resource) = badge_for_estimate(&estimate(None), &host(16.0, 16.0, false));
        assert_eq!(badge, Badge::Unknown);
        assert_eq!(resource.ram_mb, None);
        let row = badge_row(&estimate(None), &host(16.0, 16.0, false));
        assert!(
            row.contains("❔") && row.contains("sin datos"),
            "row: {row}"
        );
        assert!(!row.contains("MB residentes"), "no se inventa cifra: {row}");
    }

    /// D8.3: un modelo que no cabe en la RAM del host y sin GPU se marca ⛔ con
    /// aviso explícito, no un bloqueo (la fila de V-10 ya decidió el modo).
    #[test]
    fn badge_warns_about_a_model_larger_than_host_ram_without_gpu() {
        let est = estimate(Some(32 * 1024));
        let (badge, _) = badge_for_estimate(&est, &host(16.0, 16.0, false));
        assert_eq!(badge, Badge::NotRecommended);
        let row = badge_row(&est, &host(16.0, 16.0, false));
        assert!(
            row.contains("no se detectó GPU") && row.contains("aviso"),
            "D8.3: aviso, no bloqueo: {row}"
        );
        let with_gpu = badge_row(&est, &host(16.0, 16.0, true));
        assert!(!with_gpu.contains("no se detectó GPU"), "{with_gpu}");
    }

    #[test]
    fn hf_metadata_yields_estimated_ram_and_gated_flag() {
        let estimate = parse_hf_metadata(
            br#"{"gated":false,"pipeline_tag":"sentence-similarity","tags":["sentence-transformers"],
                 "safetensors":{"parameters":{"total":117600000}},
                 "siblings":[{"rfilename":"model.safetensors","size":470000000}]}"#,
        );
        assert!(!estimate.gated);
        assert_eq!(estimate.embedding_tag, Some(true));
        assert_eq!(estimate.ram_mb, Some(611));
        assert_eq!(estimate.disk_mb, Some(470));
        let row = estimate_row(&estimate);
        assert!(row.contains("estimado"), "row: {row}");
        assert!(row.contains("611"), "row: {row}");
    }

    #[test]
    fn hf_metadata_detects_gated_and_non_embedding_tags() {
        let gated = parse_hf_metadata(br#"{"gated":true,"tags":["text-generation"]}"#);
        assert!(gated.gated);
        assert_eq!(gated.embedding_tag, Some(false));
        let tagless = parse_hf_metadata(br#"{"safetensors":{}}"#);
        assert_eq!(tagless.embedding_tag, None);
        assert_eq!(tagless.ram_mb, None);
    }

    /// HF real devuelve `"auto"`/`"manual"`, no solo `true`: cualquier valor
    /// distinto de `false` significa repo gated (el swap unificado leía el
    /// literal `"gated":true` y no ofrecía token en esos ids).
    #[test]
    fn hf_metadata_marks_auto_gated_repos() {
        assert!(parse_hf_metadata(br#"{"gated":"auto","tags":["text-generation"]}"#).gated);
        assert!(parse_hf_metadata(br#"{"gated":"manual","tags":["text-generation"]}"#).gated);
    }
}
