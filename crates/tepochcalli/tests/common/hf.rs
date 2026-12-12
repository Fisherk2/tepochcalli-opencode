//! Fixtures genéricos de metadata de HuggingFace (sin lógica de ningún
//! flujo): `hf_meta`/`http_serving`/`local_http` para los tests que sondean
//! la API por HTTP fake. Los consumen el gate, el cambio C1–C3 y los prompts
//! de id libre por igual.

use std::collections::HashMap;

use super::FakeHttp;

/// HF API base del pre-chequeo (contrato de `probe_free_id`).
pub const HF_API: &str = "https://huggingface.co/api/models/";

/// SHA-40 que la API de HF devuelve en los fixtures: sin él un pick local no
/// escribe config (ADR-020 §4.5).
pub const HF_SHA: &str = "1111111111111111111111111111111111111111";

/// Metadata HF mínima que pasa el pre-filtro de etiquetas: id de embeddings con
/// `sha` pineable. El id se teclea siempre (V-11/V-12); el catálogo ya no existe.
pub fn hf_meta(sha: &str) -> String {
    format!(
        "{{\"gated\":false,\"sha\":\"{sha}\",\"pipeline_tag\":\"sentence-similarity\",\
          \"tags\":[\"sentence-transformers\"],\
          \"safetensors\":{{\"parameters\":{{\"total\":50000000}}}},\
          \"siblings\":[{{\"rfilename\":\"model.safetensors\",\"size\":200000000}}]}}"
    )
}

/// `FakeHttp` sirviendo exactamente la metadata de ese id. La URL lleva
/// `?blobs=true`: sin el flag la API real no devuelve `siblings[].size`.
pub fn http_serving(id: &str, body: &str) -> FakeHttp {
    FakeHttp::new(HashMap::from([(
        format!("{HF_API}{id}?blobs=true"),
        body.as_bytes().to_vec(),
    )]))
}

/// Atajo para el camino local: id plausible con su SHA-40.
pub fn local_http(id: &str) -> FakeHttp {
    http_serving(id, &hf_meta(HF_SHA))
}
