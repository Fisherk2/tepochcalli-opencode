//! Estimación pre-descarga vía API de HF (D8.1).
//!
//! El wizard NUNCA presenta una estimación como promesa: `Provenance` califica
//! la cifra y el gate sigue siendo la verdad de campo. Una API caída degrada a
//! «sin dato», jamás a un fallo de instalación.

use crate::domain::{is_sha40_revision, WizardError};
use crate::ports::{HostFacts, HttpClient, Ui};

use super::embedder_menu::Provenance;
use super::embedder_options::{ask_non_empty, choose_device};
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

/// Datos que establece un id libre antes del gate (ADR-020 §4.4-4.5): modelo,
/// revisión pineada, token de una descarga `gated` (solo al env del hijo) y
/// dispositivo elegido. El gate y su consentimiento quedan en el caller.
pub(super) struct FreeId {
    pub(super) id: String,
    pub(super) revision: Option<String>,
    pub(super) token: Option<String>,
    pub(super) device: String,
}

/// Única implementación de la política del id libre, compartida por F6 y el
/// swap: plausible → estimación HF → pin SHA-40 → rechazo no-embeddings →
/// panel `gated`/token → device. Un `ModelInvalid` vuelve sin tocar disco; el
/// caller decide si añade su panel de re-entrada.
pub(super) fn probe_free_id(
    ui: &dyn Ui,
    http: &dyn HttpClient,
    facts: &HostFacts,
    existing_device: Option<&str>,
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
    let estimate = match http.get(&format!("{HF_API_BASE}{id}")) {
        Ok(body) => Some(parse_hf_metadata(&body)),
        Err(_) => {
            ui.panel(
                "Sin estimación",
                "La API de HF no responde (sin red): se intenta la descarga directa.",
            );
            None
        }
    };
    // La revisión pineada es el `sha` del repo (provenance del snapshot); sin
    // API es `None` y el CLI hereda el default del vault (como el read path).
    let revision = estimate.as_ref().and_then(|estimate| estimate.sha.clone());
    // Guarda antes del gate (primer connect de descarga): un sha que no sea
    // commit de 40 hex vuelve sin spawn (ADR-020 §4.5).
    if revision
        .as_deref()
        .is_some_and(|revision| !is_sha40_revision(revision))
    {
        ui.panel(
            "Revisión no pineable",
            "La API de HF no devolvió un SHA de 40 hex: se rechaza antes de conectar (ADR-020 §4.5).",
        );
        return Err(WizardError::ModelInvalid);
    }
    let mut token: Option<String> = None;
    if let Some(estimate) = &estimate {
        if estimate.embedding_tag == Some(false) {
            ui.panel(
                "No es un modelo de embeddings",
                "Las etiquetas de HF no declaran un modelo de embeddings (ADR-020 §4.4).",
            );
            return Err(WizardError::ModelInvalid);
        }
        let row = estimate_row(estimate);
        ui.panel("Estimación HuggingFace", &row);
        if estimate.gated {
            ui.panel(
                "Modelo gated",
                "La API marca este repo como gated: la descarga pedirá HF_TOKEN.",
            );
            let raw = ui.input_secret("HF_TOKEN (opcional, solo para esta descarga)")?;
            let value = raw.trim().to_string();
            token = if value.is_empty() { None } else { Some(value) };
        }
    }
    // El dispositivo se pregunta tras validar el id y antes de descargar: un
    // `cuda` elegido en un host sin GPU falla al cargar el modelo, no al
    // configurar (D8.3).
    let device = choose_device(ui, facts, existing_device.unwrap_or("cpu"))?;
    Ok(FreeId {
        id,
        revision,
        token,
        device,
    })
}

#[cfg(test)]
mod tests {
    use super::{estimate_row, parse_hf_metadata};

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
