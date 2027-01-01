//! Generic HuggingFace metadata fixtures (with no logic of any
//! flow): `hf_meta`/`http_serving`/`local_http` for the tests that probe
//! the API over fake HTTP. Consumed by the gate, the C1–C3 change and the free-id
//! prompts alike.

use std::collections::HashMap;

use super::FakeHttp;

/// HF API base of the pre-check (contract of `probe_free_id`).
pub const HF_API: &str = "https://huggingface.co/api/models/";

/// SHA-40 returned by the HF API in the fixtures: without it a local pick does not
/// escribe config (ADR-020 §4.5).
pub const HF_SHA: &str = "1111111111111111111111111111111111111111";

/// Minimal HF metadata that passes the tag pre-filter: embedding id with
/// pinnable `sha`. The id is always typed (V-11/V-12); the catalog no longer exists.
pub fn hf_meta(sha: &str) -> String {
    format!(
        "{{\"gated\":false,\"sha\":\"{sha}\",\"pipeline_tag\":\"sentence-similarity\",\
          \"tags\":[\"sentence-transformers\"],\
          \"safetensors\":{{\"parameters\":{{\"total\":50000000}}}},\
          \"siblings\":[{{\"rfilename\":\"model.safetensors\",\"size\":200000000}}]}}"
    )
}

/// `FakeHttp` serving exactly the metadata of that id. The URL carries
/// `?blobs=true`: without the flag the real API does not return `siblings[].size`.
pub fn http_serving(id: &str, body: &str) -> FakeHttp {
    FakeHttp::new(HashMap::from([(
        format!("{HF_API}{id}?blobs=true"),
        body.as_bytes().to_vec(),
    )]))
}

/// Shortcut for the local path: plausible id with its SHA-40.
pub fn local_http(id: &str) -> FakeHttp {
    http_serving(id, &hf_meta(HF_SHA))
}
