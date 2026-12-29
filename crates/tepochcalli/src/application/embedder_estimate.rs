//! Pre-discharge estimation via HF API (D8.1).
//!
//! The wizard NEVER presents an estimate as a promise: `Provenance` qualifies
//! the figure and the gate remains the ground truth. The API is not just a
//! cipher: it outputs the SHA-40 that is pinned, so without a response there
//! is no local pick (the error is propagated by type, `local` is never written
//! without a pin).

use serde_json::Value;

use crate::domain::{is_sha40_revision, Badge, ResourceFacts, WizardError};
use crate::ports::{HostFacts, HttpClient, Ui};

use super::embedder_options::ask_non_empty;
use super::embedder_types::Provenance;
use super::text::is_plausible_hf_id;

/// HF API base for pre-download estimates (D8.1).
pub(super) const HF_API_BASE: &str = "https://huggingface.co/api/models/";

/// Repo metadata URL. `?blobs=true` is required: without the flag the API
/// does not return `siblings[].size` (measured 2026-12-03).
fn metadata_url(id: &str) -> String {
    format!("{HF_API_BASE}{id}?blobs=true")
}

/// fp32 resident estimate: params × 4 B × 1.3 overhead, shown in MB.
const BYTES_PER_PARAM: f64 = 4.0;
const RESIDENT_OVERHEAD: f64 = 1.3;
pub(super) const BYTES_PER_MB: f64 = 1_000_000.0;

/// Bytes → Whole MB (truncated). A single formula for all panels: I2/I3
/// and free id show the SAME figure for the same measured RSS.
pub(super) fn measured_mb(bytes: u64) -> u64 {
    (bytes as f64 / BYTES_PER_MB) as u64
}
/// Tags that mark an HF repo as an embedding model (D8.1 pre-filter).
const EMBEDDING_TAGS: &[&str] = &[
    "sentence-similarity",
    "feature-extraction",
    "sentence-transformers",
    // ADR-020 §4.4: V-11 HINT filter, no safety guard.
    "embeddings",
    "text-embeddings-inference",
    "text-embeddings",
    "embedding",
];

/// Suffixes of the weight files that approximate the published parameters.
const WEIGHT_SUFFIXES: &[&str] = &[".safetensors", ".bin", ".pt", ".ckpt", ".pth"];

/// Alternative formats that the current download does NOT download (lowercase
/// globs). Mirror of `model_store.py::_HEAVY_FORMAT_GLOBS` (includes pending
/// fix `openvino_model.*`): the figure in the panel is the LEAKED download, not
/// the total repo. The `model.safetensors`/`pytorch_model.bin` weights do fit.
const HEAVY_FORMAT_GLOBS: &[&str] = &[
    "onnx/*",
    "openvino/*",
    "openvino_model.*",
    "*.h5",
    "*.onnx",
    "*.msgpack",
];

/// Minimal `fnmatch` (only `*`, which matches any sequence including `/`),
/// sufficient for [`HEAVY_FORMAT_GLOBS`] globs without adding dependency.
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

/// `true` for onnx/openvino/tf(`.h5`)/flax(`.msgpack`): not downloaded.
fn is_heavy_format(path: &str) -> bool {
    let lowered = path.to_ascii_lowercase();
    HEAVY_FORMAT_GLOBS
        .iter()
        .any(|pattern| glob_match(pattern, &lowered))
}

/// HF metadata reading for the free-id estimate (D8.1). `embedding_tag` is
/// `None` when the metadata carries no tag signal at all (the gate then
/// decides); `Some(false)` with a positive tag signal rejects before any
/// download. Missing fetch degrades to `unknown (offline)`, never an install failure.
pub(super) struct HfEstimate {
    pub(super) gated: bool,
    pub(super) embedding_tag: Option<bool>,
    /// SHA of the revision that HF serves for this repo: the pin that I2
    /// passes to the gate and writes to `[embedding].revision` (D59).
    pub(super) sha: Option<String>,
    ram_mb: Option<u64>,
    disk_mb: Option<u64>,
    /// Number of files that the filtered download lowers (those with
    /// `size`).
    files: Option<u64>,
}

fn sibling_size(sibling: &Value) -> Option<u64> {
    sibling.get("size").and_then(Value::as_u64)
}

/// Sum and number of `siblings` that the current download includes
/// (excludes [`is_heavy_format`]); `None` if there is none with known
/// `size`.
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

/// Parameters declared by `safetensors.parameters.total`, if they exist.
fn parameters_total(root: &Value) -> Option<f64> {
    let total = root.get("safetensors")?.get("parameters")?.get("total")?;
    total
        .as_u64()
        .map(|params| params as f64)
        .or_else(|| total.as_f64())
}

/// Fallback for repos without `safetensors` (e.g. `BAAI/bge-m3`): sums
/// published weights and assumes fp32. It is a deliberate OVERESTIMATION (fp16
/// weighs half): for a badge that warns "it doesn't fit", over-warning is the
/// correct mistake. No sizes ⇒ `None`, never an invented figure.
fn weights_ram_mb(siblings: Option<&[Value]>) -> Option<u64> {
    let (total, found) = siblings?
        .iter()
        .fold((0u64, false), |(sum, found), sibling| {
            let name = sibling
                .get("rfilename")
                .and_then(Value::as_str)
                .unwrap_or_default();
            // Heavy formats are not loaded: they do not count as weight
            // either.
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

/// Read the HF API response with `serde_json` (single parse). A malformed
/// or otherwise body leaves all fields set to 'None': never a panic or a
/// made-up figure.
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

/// Bytes → "635 MB" (<1000) or "1.3 GB" (≥1000, one decimal). A single
/// scale for download and free space, like the contract example.
fn human_size(mb: u64) -> String {
    if mb >= 1000 {
        format!("{:.1} GB", mb as f64 / 1000.0)
    } else {
        format!("{mb} MB")
    }
}

/// Download line shown BEFORE the download begins: LEAKED figure (same HF
/// response that the plan already parses — no second network) and free
/// space required (2× the download for extraction + snapshot). No known
/// `size` ⇒ `unknown (offline)`, never an invented zero.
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

/// Probes the metadata of the model already typed in V-11 and returns the
/// download line to display BEFORE committing. Use short port budget
/// (`get_bounded`); no answer ⇒ `unknown (offline)`, never a zero.
#[must_use]
pub(super) fn probe_download_line(http: &dyn HttpClient, id: &str) -> String {
    match http.get_bounded(&metadata_url(id)) {
        Ok(body) => download_line(&parse_hf_metadata(&body)),
        Err(_) => "Download: unknown (offline)".to_string(),
    }
}

/// Ranks the **estimated** model against the host hardware (D8.2). Same
/// thresholds as the retired catalog: ≥1.5× the resident weight ⇒
/// `Recommended`, ≥1× ⇒ `Viable`, otherwise `NotRecommended`; no RAM number ⇒
/// `Unknown` (never a made-up number). A model that does not fit into the
/// total RAM of the host is `NotRecommended` without GPU — warning, not
/// blocking (D8.3).
#[must_use]
pub(super) fn badge_for_estimate(
    estimate: &HfEstimate,
    facts: &HostFacts,
) -> (Badge, ResourceFacts) {
    let resource = ResourceFacts {
        disk_mb: estimate.disk_mb,
        ram_mb: estimate.ram_mb,
    };
    // `rec_ram_gb` exits the estimated resident weight: the model no longer
    // declares a minimum, so the measured figure is the only real budget.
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

/// A line for confirmation prior to download: marker, label and motif with
/// the figures that are known (never an invented one).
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

/// Data that establishes a free id before the gate (ADR-020 §4.4-4.5): model,
/// pinned revision, token of a `gated` download (only to the child env) and
/// device already decided by the V-10 queue. The gate and its consent remain
/// in the caller.
pub(super) struct FreeId {
    pub(super) id: String,
    /// SHA-40 that HF is used for this repo: it is the only `revision`
    /// that can be written (`None` does not exist — without a catalog there
    /// is no backup SHA).
    pub(super) revision: String,
    pub(super) token: Option<String>,
    pub(super) device: String,
    /// Metadata read from HF: feeds pre-download classification.
    pub(super) estimate: HfEstimate,
}

/// Only implementation of the free id policy, shared by I2 and change (C1):
/// plausible → HF estimation → SHA-40 pin → no-embeddings rejection →
/// `gated`/token panel. The device arrives determined (V-10: no further
/// question). A `ModelInvalid` returns without touching disk; The caller decides
/// whether to add his re-entry panel.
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
        // The reason is declared by the person who diagnoses it; The caller only
        // declares the consequence (one cause per panel, without generalizing to
        // "no embeddings").
        ui.panel(
            "Invalid model ID",
            "A HuggingFace id looks like org/model, with no URL or spaces.",
        );
        return Err(WizardError::ModelInvalid);
    }
    probe_free_id_named(ui, http, device, &id, None)
}

/// Same as [`probe_free_id`] with the id already decided by `--model`: no prompt. V-11 does
/// not validate on the edge; builders revalidate id and revision. `--revision` beats the API
/// SHA; Without it, the metadata must have a SHA-40 or config will not be written.
pub(super) fn probe_free_id_named(
    ui: &dyn Ui,
    http: &dyn HttpClient,
    device: &str,
    id: &str,
    revision: Option<&str>,
) -> Result<FreeId, WizardError> {
    // The pinned revision is the `sha` of the repo (provenance of the
    // snapshot). Without API there is no fallback SHA: writing `local`
    // without `revision` degraded the read path to `none` while the panel
    // said `local` (ADR-020 §4.1/C5.5), so the network cause is propagated
    // typed instead of still unpinned.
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
            // `--revision` explicit: API was not needed for the pin; the
            // badge remains "without data" and the gate remains the truth.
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
        // Save before gate (first flush connect): a 40 hex non-commit sha
        // returns without spawn (ADR-020 §4.5).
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
    use crate::ports::{GpuInfo, GpuProbeOutcome, GpuVendor, HostFacts};

    fn host(total: f64, avail: f64, gpu: bool) -> HostFacts {
        HostFacts {
            ram_total_gb: Some(total),
            ram_available_gb: Some(avail),
            gpu_probe_outcome: if gpu {
                GpuProbeOutcome::Detected
            } else {
                GpuProbeOutcome::ToolAbsent
            },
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

    /// D8.2 with the retired catalog's thresholds, now over the estimated
    /// **weight**: 1 GiB resident in 16 GB ⇒ ✅; in 1 GB ⇒ ⚠️; in 0.5 GB ⇒ ⛔.
    #[test]
    fn badge_classifies_the_estimate_against_the_host_ram() {
        let est = estimate(Some(1024));
        assert_eq!(
            badge_for_estimate(&est, &host(16.0, 16.0, false)).0,
            Badge::Recommended,
            "roomy: ≥1.5× the resident weight"
        );
        assert_eq!(
            badge_for_estimate(&est, &host(1.0, 1.0, false)).0,
            Badge::Viable,
            "tight: fits but with no margin"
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

    /// With no model RAM figure it is neither classified nor is the number invented:
    /// `Unknown` and the facts stay `None`.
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
        assert!(!row.contains("resident"), "no figure is invented: {row}");
    }

    /// D8.3: a model that does not fit in the host RAM and with no GPU is marked ⛔ with an
    /// explicit warning, not a block (the V-10 row already decided the mode).
    #[test]
    fn badge_warns_about_a_model_larger_than_host_ram_without_gpu() {
        let est = estimate(Some(32 * 1024));
        let (badge, _) = badge_for_estimate(&est, &host(16.0, 16.0, false));
        assert_eq!(badge, Badge::NotRecommended);
        let row = badge_row(&est, &host(16.0, 16.0, false));
        assert!(
            row.contains("no GPU detected") && row.contains("warning"),
            "D8.3: warning, not a block: {row}"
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

    /// Real HF returns `"auto"`/`"manual"`, not only `true`: any value
    /// other than `false` means a gated repo (the retired swap read the
    /// literal `"gated":true` and offered no token for those ids).
    #[test]
    fn hf_metadata_marks_auto_gated_repos() {
        assert!(parse_hf_metadata(br#"{"gated":"auto","tags":["text-generation"]}"#).gated);
        assert!(parse_hf_metadata(br#"{"gated":"manual","tags":["text-generation"]}"#).gated);
    }

    /// The real answer brings `cardData` before `safetensors`; a substring reader
    /// took the first `"total"` and gave 0 MB.
    #[test]
    fn card_data_parameters_do_not_shadow_safetensors_total() {
        let estimate = parse_hf_metadata(
            br#"{"cardData":{"parameters":{"total":1}},
                "safetensors":{"parameters":{"total":7000000000}}}"#,
        );
        assert_eq!(
            estimate.ram_mb,
            Some(36400),
            "the figure comes from safetensors, not from cardData"
        );
    }

    /// File names with `[` and `]`: the substring reader cut the
    /// array at the name's first `]` and lost the `size`.
    #[test]
    fn sibling_filename_brackets_do_not_truncate_the_size_list() {
        let estimate =
            parse_hf_metadata(br#"{"siblings":[{"rfilename":"a[1].bin","size":1000000000}]}"#);
        assert_eq!(estimate.disk_mb, Some(1000));
    }

    /// bge-m3 publishes no `safetensors`: the fallback sums the published weights and
    /// assumes fp32, so it OVERESTIMATES on purpose (fp16 weighs half).
    #[test]
    fn ram_falls_back_to_published_weights_when_safetensors_is_absent() {
        let weights = parse_hf_metadata(
            br#"{"tags":["sentence-transformers"],"siblings":[
                {"rfilename":"pytorch_model.bin","size":2270000000},
                {"rfilename":"tokenizer.json","size":17000000}]}"#,
        );
        assert_eq!(weights.ram_mb, Some(2951), "2270000000 × 1.3 / 1e6");
        let no_sizes = parse_hf_metadata(br#"{"siblings":[{"rfilename":"pytorch_model.bin"}]}"#);
        assert_eq!(no_sizes.ram_mb, None, "with no size no figure is invented");
    }

    /// A malformed body leaves all fields with no data: neither panic nor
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

    /// The shown figure is the FILTERED download (mirror of
    /// `model_store.py::_HEAVY_FORMAT_GLOBS`), not the repo total: onnx and
    /// openvino are NOT downloaded, the weights are.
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
        // 600e6 + 2000 + 17e6 = 617_002_000 bytes ⇒ 617 MB, 3 files.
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

    /// The weight changes with the chosen model: never a constant. Two different
    /// synthetic repos (≈300 MB and 2 GB, one with `openvino_model.*` at the
    /// root) give different, correct figures; with no `size` ⇒ `unknown (offline)`.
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
        // A: 291 MB in 2 files, 582 MB of space (2×).
        assert!(la.contains("291 MB") && la.contains("2 files"), "{la}");
        assert!(la.contains("582 MB"), "{la}");
        // B: 2.0 GB in 1 file, 4.0 GB of space.
        assert!(lb.contains("2.0 GB") && lb.contains("1 file"), "{lb}");
        assert!(lb.contains("4.0 GB"), "{lb}");
        assert_ne!(
            la, lb,
            "two different models ⇒ different figures, not a constant"
        );
        // With no sizes ⇒ unknown, never an invented zero.
        let c = parse_hf_metadata(br#"{"siblings":[{"rfilename":"model.safetensors"}]}"#);
        assert_eq!(download_line(&c), "Download: unknown (offline)");
    }

    /// Without `?blobs=true` the API does not return `siblings[].size` (measured
    /// 2026-12-03): `disk_mb` would always stay `None`.
    #[test]
    fn metadata_url_asks_for_blob_sizes() {
        assert!(
            super::metadata_url("BAAI/bge-m3").ends_with("?blobs=true"),
            "with no ?blobs=true no file size arrives"
        );
    }
}
