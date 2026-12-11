//! Estimación pre-descarga vía API de HF (D8.1).
//!
//! El wizard NUNCA presenta una estimación como promesa: `Provenance` califica
//! la cifra y el gate sigue siendo la verdad de campo. La API no es solo una
//! cifra: de ella sale el SHA-40 que se pinea, así que sin respuesta no hay
//! pick local (el error se propaga tipado, nunca se escribe `local` sin pin).

use serde_json::Value;

use crate::domain::{is_sha40_revision, Badge, ResourceFacts, WizardError};
use crate::ports::{HostFacts, HttpClient, Ui};

use super::embedder_options::ask_non_empty;
use super::embedder_types::Provenance;
use super::text::is_plausible_hf_id;

/// HF API base for pre-download estimates (D8.1).
pub(super) const HF_API_BASE: &str = "https://huggingface.co/api/models/";

/// URL de metadatos del repo. `?blobs=true` es obligatorio: sin el flag la
/// API no devuelve `siblings[].size` (medido 2026-12-03).
fn metadata_url(id: &str) -> String {
    format!("{HF_API_BASE}{id}?blobs=true")
}

/// fp32 resident estimate: params × 4 B × 1.3 overhead, shown in MB.
const BYTES_PER_PARAM: f64 = 4.0;
const RESIDENT_OVERHEAD: f64 = 1.3;
pub(super) const BYTES_PER_MB: f64 = 1_000_000.0;

/// Bytes → MB enteros (truncado). Una sola fórmula para todos los paneles:
/// I2/I3 e id libre muestran la MISMA cifra para el mismo RSS medido.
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

/// Sufijos de los ficheros de pesos que aproximan los parámetros publicados.
const WEIGHT_SUFFIXES: &[&str] = &[".safetensors", ".bin", ".pt", ".ckpt", ".pth"];

/// Formatos alternativos que la descarga real NO baja (globs en minúsculas).
/// Espejo de `model_store.py::_HEAVY_FORMAT_GLOBS` (incluye el fix pendiente
/// `openvino_model.*`): la cifra del panel es la descarga FILTRADA, no el total
/// del repo. Los pesos `model.safetensors`/`pytorch_model.bin` sí entran.
const HEAVY_FORMAT_GLOBS: &[&str] = &[
    "onnx/*",
    "openvino/*",
    "openvino_model.*",
    "*.h5",
    "*.onnx",
    "*.msgpack",
];

/// `fnmatch` mínimo (solo `*`, que casa cualquier secuencia incluido `/`),
/// suficiente para los globs de [`HEAVY_FORMAT_GLOBS`] sin añadir dependencia.
fn glob_match(pattern: &str, name: &str) -> bool {
    let pat: Vec<char> = pattern.chars().collect();
    let txt: Vec<char> = name.chars().collect();
    let (mut p, mut n, mut star, mut mark) = (0usize, 0usize, None::<usize>, 0usize);
    while n < txt.len() {
        if p < pat.len() && pat[p] == '*' {
            star = Some(p);
            mark = n;
            p += 1;
        } else if p < pat.len() && pat[p] == txt[n] {
            p += 1;
            n += 1;
        } else if let Some(s) = star {
            p = s + 1;
            mark += 1;
            n = mark;
        } else {
            return false;
        }
    }
    while p < pat.len() && pat[p] == '*' {
        p += 1;
    }
    p == pat.len()
}

/// `true` para onnx/openvino/tf(`.h5`)/flax(`.msgpack`): no se descargan.
fn is_heavy_format(path: &str) -> bool {
    let lowered = path.to_ascii_lowercase();
    HEAVY_FORMAT_GLOBS
        .iter()
        .any(|pattern| glob_match(pattern, &lowered))
}

/// HF metadata reading for the free-id estimate (D8.1). `embedding_tag` is
/// `None` when the metadata carries no tag signal at all (the gate then
/// decides); `Some(false)` with a positive tag signal rejects before any
/// download. Missing fetch degrades to "sin dato", never an install failure.
pub(super) struct HfEstimate {
    pub(super) gated: bool,
    pub(super) embedding_tag: Option<bool>,
    /// SHA de la revisión que sirve HF para este repo: el pin que I2 pasa al
    /// gate y escribe en `[embedding].revision` (D59).
    pub(super) sha: Option<String>,
    ram_mb: Option<u64>,
    disk_mb: Option<u64>,
    /// Nº de ficheros que la descarga filtrada baja (los con `size`).
    files: Option<u64>,
}

fn sibling_size(sibling: &Value) -> Option<u64> {
    sibling.get("size").and_then(Value::as_u64)
}

/// Suma y número de los `siblings` que la descarga real incluye (excluye
/// [`is_heavy_format`]); `None` si no hay ninguno con `size` conocido.
fn filtered_sizes(siblings: Option<&[Value]>) -> (Option<u64>, Option<u64>) {
    let Some(siblings) = siblings else {
        return (None, None);
    };
    let (total, files, found) =
        siblings
            .iter()
            .fold((0u64, 0u64, false), |(sum, files, found), sibling| {
                let name = sibling
                    .get("rfilename")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if is_heavy_format(name) {
                    return (sum, files, found);
                }
                match sibling_size(sibling) {
                    Some(size) => (sum + size, files + 1, true),
                    None => (sum, files, found),
                }
            });
    if found {
        (Some((total as f64 / BYTES_PER_MB) as u64), Some(files))
    } else {
        (None, None)
    }
}

/// Parámetros declarados por `safetensors.parameters.total`, si existen.
fn parameters_total(root: &Value) -> Option<f64> {
    let total = root.get("safetensors")?.get("parameters")?.get("total")?;
    total
        .as_u64()
        .map(|params| params as f64)
        .or_else(|| total.as_f64())
}

/// Fallback para repos sin `safetensors` (p. ej. `BAAI/bge-m3`): suma los pesos
/// publicados y asume fp32. Es una SOBREESTIMACIÓN deliberada (fp16 pesa la
/// mitad): para un badge que avisa «no te cabe», avisar de más es el error
/// correcto. Sin tamaños ⇒ `None`, nunca una cifra inventada.
fn weights_ram_mb(siblings: Option<&[Value]>) -> Option<u64> {
    let (total, found) = siblings?
        .iter()
        .fold((0u64, false), |(sum, found), sibling| {
            let name = sibling
                .get("rfilename")
                .and_then(Value::as_str)
                .unwrap_or_default();
            // Los formatos pesados no se cargan: tampoco cuentan como peso.
            if is_heavy_format(name) {
                return (sum, found);
            }
            let is_weight = WEIGHT_SUFFIXES.iter().any(|suffix| name.ends_with(suffix));
            match sibling_size(sibling).filter(|_| is_weight) {
                Some(size) => (sum + size, true),
                None => (sum, found),
            }
        });
    found.then_some((total as f64 * RESIDENT_OVERHEAD / BYTES_PER_MB) as u64)
}

/// Lee la respuesta de la API de HF con `serde_json` (un solo parseo). Un
/// cuerpo malformado o de otra forma deja todos los campos en `None`: nunca
/// un pánico ni una cifra inventada.
pub(super) fn parse_hf_metadata(body: &[u8]) -> HfEstimate {
    let Ok(root) = serde_json::from_slice::<Value>(body) else {
        return HfEstimate {
            gated: false,
            embedding_tag: None,
            sha: None,
            ram_mb: None,
            disk_mb: None,
            files: None,
        };
    };
    let gated = match root.get("gated") {
        Some(Value::Bool(value)) => *value,
        Some(Value::String(_)) => true,
        _ => false,
    };
    let tags = root.get("tags").and_then(Value::as_array);
    let pipeline_tag = root.get("pipeline_tag").and_then(Value::as_str);
    let matches_tag = tags.is_some_and(|tags| {
        tags.iter()
            .filter_map(Value::as_str)
            .any(|tag| EMBEDDING_TAGS.contains(&tag))
    }) || pipeline_tag.is_some_and(|tag| EMBEDDING_TAGS.contains(&tag));
    let embedding_tag = if matches_tag {
        Some(true)
    } else if tags.is_some() || pipeline_tag.is_some() {
        Some(false)
    } else {
        None
    };
    let siblings = root
        .get("siblings")
        .and_then(Value::as_array)
        .map(Vec::as_slice);
    let ram_mb = parameters_total(&root)
        .map(|params| (params * BYTES_PER_PARAM * RESIDENT_OVERHEAD / BYTES_PER_MB) as u64)
        .or_else(|| weights_ram_mb(siblings));
    let (disk_mb, files) = filtered_sizes(siblings);
    HfEstimate {
        gated,
        embedding_tag,
        sha: root.get("sha").and_then(Value::as_str).map(str::to_string),
        ram_mb,
        disk_mb,
        files,
    }
}

pub(super) fn estimate_row(estimate: &HfEstimate) -> String {
    let known = estimate.ram_mb.is_some() || estimate.disk_mb.is_some();
    let provenance = if known {
        Provenance::Estimated.label()
    } else {
        "unknown"
    };
    let disk = estimate
        .disk_mb
        .map(|mb| format!("{mb}MB"))
        .unwrap_or_else(|| "unknown".to_string());
    let ram = estimate
        .ram_mb
        .map(|mb| format!("{mb}MB"))
        .unwrap_or_else(|| "unknown".to_string());
    format!("💾 {disk} ({provenance}) · 🧠 {ram} ({provenance}) · 🎮 unknown")
}

/// Bytes → "635 MB" (<1000) o "1.3 GB" (≥1000, un decimal). Una sola escala
/// para la descarga y el espacio libre, como el ejemplo del contrato.
fn human_size(mb: u64) -> String {
    if mb >= 1000 {
        format!("{:.1} GB", mb as f64 / 1000.0)
    } else {
        format!("{mb} MB")
    }
}

/// Línea de descarga mostrada ANTES de que empiece la descarga: cifra
/// FILTRADA (misma respuesta HF que el plan ya parsea — sin segunda red) y
/// espacio libre exigido (2× la descarga para extracción + snapshot). Sin
/// `size` conocido ⇒ `unknown (offline)`, nunca un cero inventado.
#[must_use]
pub(super) fn download_line(estimate: &HfEstimate) -> String {
    let Some(disk_mb) = estimate.disk_mb else {
        return "Download: unknown (offline)".to_string();
    };
    let files = estimate.files.unwrap_or(0);
    let unit = if files == 1 { "file" } else { "files" };
    let free_mb = disk_mb.saturating_mul(2);
    format!(
        "Download: {} ({files} {unit}) · free space needed: {}",
        human_size(disk_mb),
        human_size(free_mb)
    )
}

/// Sonda los metadatos del modelo ya tecleado en V-11 y devuelve la línea de
/// descarga para mostrarla ANTES de confirmar. Usa el presupuesto corto del
/// puerto (`get_bounded`); sin respuesta ⇒ `unknown (offline)`, nunca un cero.
#[must_use]
pub(super) fn probe_download_line(http: &dyn HttpClient, id: &str) -> String {
    match http.get_bounded(&metadata_url(id)) {
        Ok(body) => download_line(&parse_hf_metadata(&body)),
        Err(_) => "Download: unknown (offline)".to_string(),
    }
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
    if gpu_recommended && !facts.has_gpu() {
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
        .map(|mb| format!("~{mb}MB resident"))
        .unwrap_or_else(|| "resident weight unknown".to_string());
    let reason = match badge {
        Badge::Recommended | Badge::Viable => match avail {
            Some(gb) => format!("{ram} vs {gb:.1} GB available"),
            None => format!("{ram} (host RAM unknown)"),
        },
        Badge::NotRecommended => {
            let exceeds_host_ram = facts
                .ram_total_gb
                .zip(resource.ram_mb)
                .is_some_and(|(total, mb)| mb as f64 / 1024.0 > total);
            if exceeds_host_ram && !facts.has_gpu() {
                format!(
                    "{ram}: does not fit host RAM and no GPU detected \
                     (warning, not a block — D8.3)"
                )
            } else {
                match avail {
                    Some(gb) => format!("{ram} vs {gb:.1} GB available"),
                    None => format!("{ram} (host RAM unknown)"),
                }
            }
        }
        Badge::Unknown => "no model or host RAM data: not classified".to_string(),
    };
    format!(
        "Recommendation: {} {} — {reason}",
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

/// Única implementación de la política del id libre, compartida por I2 y el
/// cambio (C1): plausible → estimación HF → pin SHA-40 → rechazo no-embeddings →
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
            "Invalid model ID",
            "A HuggingFace id looks like org/model, with no URL or spaces.",
        );
        return Err(WizardError::ModelInvalid);
    }
    probe_free_id_named(ui, http, device, &id, None)
}

/// Igual que [`probe_free_id`] con el id ya decidido por `--model`: sin prompt.
/// V-11 no valida en el borde; los builders revalidan id y revisión. `--revision`
/// gana al SHA de la API; sin ella, la metadata debe traer un SHA-40 o no se escribe config.
pub(super) fn probe_free_id_named(
    ui: &dyn Ui,
    http: &dyn HttpClient,
    device: &str,
    id: &str,
    revision: Option<&str>,
) -> Result<FreeId, WizardError> {
    // La revisión pineada es el `sha` del repo (provenance del snapshot). Sin
    // API no hay SHA de reserva: escribir `local` sin `revision` degradaba el
    // read path a `none` mientras el panel decía `local` (ADR-020 §4.1/C5.5),
    // así que la causa de red se propaga tipada en vez de seguir sin pin.
    let estimate = match http.get(&metadata_url(id)) {
        Ok(body) => parse_hf_metadata(&body),
        Err(err) => {
            if revision.is_none() {
                ui.panel(
                    "No revision",
                    "The HF API is not responding: without a 40-hex SHA the revision \
                     cannot be pinned and no config is written (ADR-020 §4.5).",
                );
                return Err(err);
            }
            // `--revision` explícita: la API no hacía falta para el pin; el
            // badge se queda «sin dato» y el gate sigue siendo la verdad.
            HfEstimate {
                gated: false,
                embedding_tag: None,
                sha: None,
                ram_mb: None,
                disk_mb: None,
                files: None,
            }
        }
    };
    let pinned = revision
        .map(str::to_string)
        .or_else(|| estimate.sha.clone().filter(|sha| is_sha40_revision(sha)));
    let Some(revision) = pinned else {
        // Guarda antes del gate (primer connect de descarga): un sha que no
        // sea commit de 40 hex vuelve sin spawn (ADR-020 §4.5).
        ui.panel(
            "Revision not pinnable",
            "The HF API did not return a 40-hex SHA: rejected before connecting (ADR-020 §4.5).",
        );
        return Err(WizardError::ModelInvalid);
    };
    let mut token: Option<String> = None;
    if estimate.embedding_tag == Some(false) {
        ui.panel(
            "Not an embedding model",
            "The HF tags do not declare an embedding model (ADR-020 §4.4).",
        );
        return Err(WizardError::ModelInvalid);
    }
    ui.panel("HuggingFace estimate", &estimate_row(&estimate));
    if estimate.gated {
        ui.panel(
            "Gated model",
            "The API marks this repo as gated: the download will ask for HF_TOKEN.",
        );
        let raw = ui.input_secret("HF_TOKEN (optional, only for this download)")?;
        let value = raw.trim().to_string();
        token = if value.is_empty() { None } else { Some(value) };
    }
    Ok(FreeId {
        id: id.to_string(),
        revision,
        token,
        device: device.to_string(),
        estimate,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        badge_for_estimate, badge_row, download_line, estimate_row, parse_hf_metadata, HfEstimate,
    };
    use crate::domain::{Badge, ResourceFacts};
    use crate::ports::{GpuInfo, GpuVendor, HostFacts};

    fn host(total: f64, avail: f64, gpu: bool) -> HostFacts {
        HostFacts {
            ram_total_gb: Some(total),
            ram_available_gb: Some(avail),
            gpus: if gpu {
                vec![GpuInfo {
                    name: "nvidia".to_string(),
                    vendor: GpuVendor::Nvidia,
                    compute_capability: None,
                    gfx_arch: None,
                }]
            } else {
                Vec::new()
            },
        }
    }

    fn estimate(ram_mb: Option<u64>) -> HfEstimate {
        HfEstimate {
            gated: false,
            embedding_tag: Some(true),
            sha: Some("1".repeat(40)),
            ram_mb,
            disk_mb: Some(470),
            files: Some(1),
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
            row.contains("❔") && row.contains("not classified"),
            "row: {row}"
        );
        assert!(!row.contains("resident"), "no se inventa cifra: {row}");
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
            row.contains("no GPU detected") && row.contains("warning"),
            "D8.3: aviso, no bloqueo: {row}"
        );
        let with_gpu = badge_row(&est, &host(16.0, 16.0, true));
        assert!(!with_gpu.contains("no GPU detected"), "{with_gpu}");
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
        assert!(row.contains("estimated"), "row: {row}");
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
    /// distinto de `false` significa repo gated (el retirado swap leía el
    /// literal `"gated":true` y no ofrecía token en esos ids).
    #[test]
    fn hf_metadata_marks_auto_gated_repos() {
        assert!(parse_hf_metadata(br#"{"gated":"auto","tags":["text-generation"]}"#).gated);
        assert!(parse_hf_metadata(br#"{"gated":"manual","tags":["text-generation"]}"#).gated);
    }

    /// La respuesta real trae `cardData` antes que `safetensors`; un lector por
    /// substring tomaba el primer `"total"` y daba 0 MB.
    #[test]
    fn card_data_parameters_do_not_shadow_safetensors_total() {
        let estimate = parse_hf_metadata(
            br#"{"cardData":{"parameters":{"total":1}},
                "safetensors":{"parameters":{"total":7000000000}}}"#,
        );
        assert_eq!(
            estimate.ram_mb,
            Some(36400),
            "la cifra sale de safetensors, no de cardData"
        );
    }

    /// Nombres de fichero con `[` y `]`: el lector por substring cortaba el
    /// array en el primer `]` del nombre y perdía el `size`.
    #[test]
    fn sibling_filename_brackets_do_not_truncate_the_size_list() {
        let estimate =
            parse_hf_metadata(br#"{"siblings":[{"rfilename":"a[1].bin","size":1000000000}]}"#);
        assert_eq!(estimate.disk_mb, Some(1000));
    }

    /// bge-m3 no publica `safetensors`: el fallback suma los pesos publicados y
    /// asume fp32, así que SOBREESTIMA a propósito (fp16 pesa la mitad).
    #[test]
    fn ram_falls_back_to_published_weights_when_safetensors_is_absent() {
        let weights = parse_hf_metadata(
            br#"{"tags":["sentence-transformers"],"siblings":[
                {"rfilename":"pytorch_model.bin","size":2270000000},
                {"rfilename":"tokenizer.json","size":17000000}]}"#,
        );
        assert_eq!(weights.ram_mb, Some(2951), "2270000000 × 1.3 / 1e6");
        let no_sizes = parse_hf_metadata(br#"{"siblings":[{"rfilename":"pytorch_model.bin"}]}"#);
        assert_eq!(no_sizes.ram_mb, None, "sin tamaño no se inventa cifra");
    }

    /// Un cuerpo malformado deja todos los campos sin dato: ni pánico ni
    /// cifra inventada.
    #[test]
    fn malformed_metadata_degrades_to_no_data() {
        let est = parse_hf_metadata(b"{not json");
        assert!(!est.gated);
        assert_eq!(est.embedding_tag, None);
        assert_eq!(est.sha, None);
        assert_eq!(est.ram_mb, None);
        assert_eq!(est.disk_mb, None);
        assert_eq!(est.files, None);
    }

    /// La cifra mostrada es la descarga FILTRADA (espejo de
    /// `model_store.py::_HEAVY_FORMAT_GLOBS`), no el total del repo: onnx y
    /// openvino NO se bajan, los pesos sí.
    #[test]
    fn download_size_is_the_filtered_download_not_the_whole_repo() {
        let est = parse_hf_metadata(
            br#"{"siblings":[
                {"rfilename":"model.safetensors","size":600000000},
                {"rfilename":"config.json","size":2000},
                {"rfilename":"tokenizer.json","size":17000000},
                {"rfilename":"openvino_model.bin","size":700000000},
                {"rfilename":"openvino_model.xml","size":3000000},
                {"rfilename":"onnx/model.onnx","size":650000000}
            ]}"#,
        );
        // 600e6 + 2000 + 17e6 = 617_002_000 bytes ⇒ 617 MB, 3 ficheros.
        assert_eq!(est.disk_mb, Some(617));
        assert_eq!(est.files, Some(3));
        let line = download_line(&est);
        assert!(line.contains("617 MB"), "{line}");
        assert!(line.contains("3 files"), "{line}");
        assert!(
            !line.contains("700") && !line.contains("650"),
            "excluye: {line}"
        );
    }

    /// El peso cambia con el modelo elegido: nunca una constante. Dos repos
    /// sintéticos distintos (≈300 MB y 2 GB, uno con `openvino_model.*` en la
    /// raíz) dan cifras distintas y correctas; sin `size` ⇒ `unknown (offline)`.
    #[test]
    fn download_line_is_per_model_and_never_a_constant() {
        let a = parse_hf_metadata(
            br#"{"siblings":[
                {"rfilename":"model.safetensors","size":290000000},
                {"rfilename":"config.json","size":1000000},
                {"rfilename":"openvino_model.bin","size":400000000},
                {"rfilename":"openvino_model.xml","size":9000000}
            ]}"#,
        );
        let b = parse_hf_metadata(
            br#"{"siblings":[{"rfilename":"model.safetensors","size":2000000000}]}"#,
        );
        let la = download_line(&a);
        let lb = download_line(&b);
        // A: 291 MB en 2 ficheros, 582 MB de espacio (2×).
        assert!(la.contains("291 MB") && la.contains("2 files"), "{la}");
        assert!(la.contains("582 MB"), "{la}");
        // B: 2.0 GB en 1 fichero, 4.0 GB de espacio.
        assert!(lb.contains("2.0 GB") && lb.contains("1 file"), "{lb}");
        assert!(lb.contains("4.0 GB"), "{lb}");
        assert_ne!(
            la, lb,
            "dos modelos distintos ⇒ cifras distintas, no una constante"
        );
        // Sin tamaños ⇒ unknown, nunca un cero inventado.
        let c = parse_hf_metadata(br#"{"siblings":[{"rfilename":"model.safetensors"}]}"#);
        assert_eq!(download_line(&c), "Download: unknown (offline)");
    }

    /// Sin `?blobs=true` la API no devuelve `siblings[].size` (medido
    /// 2026-12-03): `disk_mb` quedaría siempre `None`.
    #[test]
    fn metadata_url_asks_for_blob_sizes() {
        assert!(
            super::metadata_url("BAAI/bge-m3").ends_with("?blobs=true"),
            "sin ?blobs=true no llega ningún tamaño de fichero"
        );
    }
}
