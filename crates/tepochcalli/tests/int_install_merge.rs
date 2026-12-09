//! ADR-024 §3: I1 repara las 3 entradas gestionadas (gana el payload) y deja
//! intacto lo demás; `opencode.json` sigue fusionándose por clave.
//!
//! Tier `int_`: árbol de payload local + FS real (`tempfile`), sin proceso.

use std::path::Path;

use tepochcalli::adapters::LocalPayload;
use tepochcalli::application::installer::run_phase3;
use tepochcalli::application::merge_mcp_config;

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().expect("tempdir")
}

fn write(root: &Path, rel: &str, body: &str) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
    std::fs::write(path, body).expect("file");
}

fn read(root: &Path, rel: &str) -> String {
    std::fs::read_to_string(root.join(rel)).expect("read")
}

/// Re-Instalar repara `.opencode/**` con el payload, pero no toca extras del
/// usuario ni `AGENTS.md`/`00-resources/`.
#[test]
fn reinstall_repairs_managed_payload_and_keeps_user_content() {
    let payload = tmp();
    write(payload.path(), ".opencode/agents/x.md", "# payload\n");
    write(payload.path(), "AGENTS.md", "# payload agents\n");
    write(payload.path(), "00-resources/nota.md", "# payload note\n");
    let vault = tmp();
    write(
        vault.path(),
        ".opencode/agents/x.md",
        "# edited by the user\n",
    );
    write(vault.path(), ".opencode/mi-skill/SKILL.md", "# my skill\n");
    write(vault.path(), "AGENTS.md", "# my agents\n");
    write(vault.path(), "00-resources/nota.md", "# my note\n");

    run_phase3(&LocalPayload::new(payload.path()), vault.path()).expect("re-install");

    assert_eq!(
        read(vault.path(), ".opencode/agents/x.md"),
        "# payload\n",
        "una entrada gestionada editada se repara con el payload"
    );
    assert_eq!(
        read(vault.path(), ".opencode/mi-skill/SKILL.md"),
        "# my skill\n",
        "un extra del usuario sin contrafigura en el payload sobrevive"
    );
    assert_eq!(read(vault.path(), "AGENTS.md"), "# my agents\n");
    assert_eq!(read(vault.path(), "00-resources/nota.md"), "# my note\n");
}

/// El `opencode.json` del payload no pisa el del usuario: I1 lo fusiona por
/// clave y solo cambia `mcp.servers.tepochcalli-rag`.
#[test]
fn reinstall_merges_opencode_json_instead_of_clobbering_it() {
    let payload = tmp();
    write(payload.path(), "opencode.json", "{\"payload\":true}\n");
    let vault = tmp();
    let user = "{\"model\":\"opencode/big-pickle\",\"mcp\":{\"servers\":{\
                \"excel\":{\"type\":\"local\",\"command\":[\"uvx\",\"excel-mcp-server\"]}}}}\n";
    write(vault.path(), "opencode.json", user);

    run_phase3(&LocalPayload::new(payload.path()), vault.path()).expect("re-install");
    assert_eq!(
        read(vault.path(), "opencode.json"),
        user,
        "el publish no toca el opencode.json del usuario"
    );

    merge_mcp_config(vault.path(), None).expect("I1 merge");
    let doc: serde_json::Value =
        serde_json::from_str(&read(vault.path(), "opencode.json")).expect("parse");
    assert_eq!(doc["model"], "opencode/big-pickle");
    assert!(doc["mcp"]["servers"]["excel"].is_object());
    assert_eq!(doc["mcp"]["servers"]["tepochcalli-rag"]["type"], "local");
}
