//! R-offline-1 (T13) e2e: with no network the wizard exits in a typed way BEFORE touching the
//! vault — zero files, nor `.tepochcalli/`.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::process::Command;
use std::time::{Duration, Instant};

use tepochcalli::WizardError;

/// A closed loopback port as releases base: no real network, no DNS.
fn dead_base_url() -> String {
    let port = TcpListener::bind("127.0.0.1:0")
        .expect("bind a port to close")
        .local_addr()
        .expect("loopback addr")
        .port();
    format!("http://127.0.0.1:{port}")
}

/// The environment's proxies must not intercept the tests' loopback
/// (same rule as this file's sibling tests, as a helper):
/// `NO_PROXY` covers everything and the rest of `*PROXY` is removed from the child.
fn scrub_proxies(cmd: &mut Command) {
    cmd.env("NO_PROXY", "*");
    for var in [
        "ALL_PROXY",
        "all_proxy",
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
    ] {
        cmd.env_remove(var);
    }
}

#[test]
fn install_sin_red_no_escribe_nada() {
    let dir = tempfile::tempdir().expect("tempdir");
    let vault = dir.path().join("vault");
    std::fs::create_dir_all(&vault).expect("empty vault");
    // The default no longer touches the network (embedded payload): the dead-network case is
    // exercised with the `--payload-url` override, the only probing branch.
    let base = dead_base_url();
    let url = format!("{base}/p.tar.gz");
    let sha = "0".repeat(64);

    let mut cmd = Command::new(env!("CARGO_BIN_EXE_tepochcalli"));
    cmd.args([
        "install",
        "--non-interactive",
        "--vault",
        vault.to_str().expect("utf8 tmp"),
        "--payload-url",
        &url,
        "--payload-sha256",
        &sha,
    ])
    .env("TEPOCHCALLI_RELEASE_BASE_URL", &base);
    // The environment's proxies must not intercept the dead loopback.
    scrub_proxies(&mut cmd);
    let out = cmd.output().expect("spawn install");

    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(i32::from(WizardError::NetDownload.exit_code())),
        "stderr:\n{stderr}"
    );
    assert!(
        stderr.contains("preflight") && stderr.contains("download failed"),
        "the failure must name the preflight and the network cause, got:\n{stderr}"
    );
    let entries = std::fs::read_dir(&vault).expect("vault readable").count();
    assert_eq!(
        entries, 0,
        "with no network nothing is written: neither .tepochcalli/ nor markers, got {entries} entries"
    );
}

/// R-offline-1 (T13) in H7: the `--payload-url` override is the only branch of
/// update with no de facto preflight, so its probe cuts before the write.
#[test]
fn update_sin_red_no_escribe_nada() {
    let dir = tempfile::tempdir().expect("tempdir");
    let vault = dir.path().join("vault");
    std::fs::create_dir_all(&vault).expect("empty vault");
    // H7 only updates an installed workspace: the runtime is the usage gate.
    std::fs::create_dir_all(vault.join(".tepochcalli")).expect("runtime");
    std::fs::write(
        vault.join(".tepochcalli/pyproject.toml"),
        "version = \"0.0.9\"\n",
    )
    .expect("runtime fixture");
    let url = format!("{}/p.tar.gz", dead_base_url());
    let sha = "0".repeat(64);

    let mut cmd = Command::new(env!("CARGO_BIN_EXE_tepochcalli"));
    cmd.args([
        "update",
        "--non-interactive",
        "--vault",
        vault.to_str().expect("utf8 tmp"),
        "--payload-url",
        &url,
        "--payload-sha256",
        &sha,
    ]);
    scrub_proxies(&mut cmd);
    let out = cmd.output().expect("spawn update");

    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(i32::from(WizardError::NetDownload.exit_code())),
        "stderr:\n{stderr}"
    );
    assert!(
        stderr.contains("preflight") && stderr.contains("download failed"),
        "the failure must name the preflight and the network cause, got:\n{stderr}"
    );
    let entries = std::fs::read_dir(&vault).expect("vault readable").count();
    assert_eq!(
        entries, 1,
        "with no network the update writes nothing: neither staging, nor .opencode/, nor opencode.json; \
         got {entries} entries"
    );
    assert!(
        !vault.join(tepochcalli::STAGING_DIR).exists(),
        "the preflight cuts before creating the staging"
    );
    assert!(!vault.join(".gitignore").exists());
}

/// Gap #2 — R-offline-1 (T13) in H6: the `--payload-url` override is the
/// `install` branch that would reach its first write with no network the other way,
/// so its probe cuts in the preflight BEFORE touching the vault.
///
/// Regression it detects: if H6's preflight wiring disappeared
/// (or `payload_endpoint` stopped returning the override), the failure would arrive
/// in I1 with `stage I1` context — not `preflight` — after having entered
/// the writing stage. Exit 20 alone is not enough: I1 would die with the
/// same code.
#[test]
fn install_con_payload_url_muerto_corta_en_preflight_sin_tocar_el_vault() {
    let dir = tempfile::tempdir().expect("tempdir");
    let vault = dir.path().join("vault");
    std::fs::create_dir_all(&vault).expect("empty vault");
    let url = format!("{}/p.tar.gz", dead_base_url());
    let sha = "0".repeat(64);

    let mut cmd = Command::new(env!("CARGO_BIN_EXE_tepochcalli"));
    cmd.args([
        "install",
        "--non-interactive",
        "--vault",
        vault.to_str().expect("utf8 tmp"),
        "--payload-url",
        &url,
        "--payload-sha256",
        &sha,
    ]);
    scrub_proxies(&mut cmd);
    let out = cmd.output().expect("spawn install");

    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(i32::from(WizardError::NetDownload.exit_code())),
        "stderr:\n{stderr}"
    );
    assert!(
        stderr.contains("preflight") && stderr.contains("download failed"),
        "the failure must name the preflight and the network cause, got:\n{stderr}"
    );
    let entries = std::fs::read_dir(&vault).expect("vault readable").count();
    assert_eq!(
        entries, 0,
        "with no network the install writes nothing: neither .tepochcalli/ nor markers, got {entries} entries"
    );
}

/// Gap #11(a) — R-offline-1 (T13) in H7: a local `--payload` does NOT probe —
/// update applies the payload with the network fully down (dead releases
/// releases apuntando a un puerto muerto + proxies muertos).
///
/// Regression it detects: if the local branch of `update` started resolving
/// the release payload (or probing with the release URL), it would die in the
/// preflight (`preflight` context, exit 20) instead of applying the payload;
/// the dead releases base makes any network attempt deterministic
/// failing instead of passing by accident on a networked machine.
///
/// Contract S4 (ADR-024 §4.1): `AGENTS.md` no longer travels in Update — the
/// local payload is applied in the 3 managed entries (here
/// `.opencode/`) and the U1 backup is created with no network.
#[test]
fn update_con_payload_local_y_red_muerta_lo_aplica() {
    let dir = tempfile::tempdir().expect("tempdir");
    let vault = dir.path().join("vault");
    let payload = dir.path().join("payload");
    std::fs::create_dir_all(&vault).expect("vault");
    std::fs::create_dir_all(&payload).expect("payload");
    // H7 only updates an installed workspace: the runtime is the usage gate.
    std::fs::create_dir_all(vault.join(".tepochcalli")).expect("runtime");
    std::fs::write(
        vault.join(".tepochcalli/pyproject.toml"),
        "version = \"0.0.9\"\n",
    )
    .expect("runtime fixture");
    // U4/U5 skip by artifact (venv + `none` TOML): no network nor real venv.
    // beta.22: the no-op also requires the empty delta with equal real locks,
    // the venv's cpu `torch`, the MCP package and the green verification.
    std::fs::create_dir_all(vault.join(".tepochcalli/venv/bin")).expect("venv");
    std::fs::write(vault.join(".tepochcalli/venv/bin/python"), b"python").expect("venv python");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(
            vault.join(".tepochcalli/venv/bin/python"),
            std::fs::Permissions::from_mode(0o755),
        )
        .expect("python ejecutable");
    }
    let site = vault.join(".tepochcalli/venv/lib/python3.12/site-packages");
    std::fs::create_dir_all(site.join("tepochcalli_mcp")).expect("paquete mcp");
    std::fs::create_dir_all(site.join("torch-2.15.0+cpu.dist-info")).expect("torch cpu");
    std::fs::write(
        vault.join(".tepochcalli/tepochcalli.toml"),
        "[embedding]\nprovider = \"none\"\n",
    )
    .expect("runtime config");
    std::fs::write(vault.join(".tepochcalli/.installed-extra"), b"cpu\n").expect("marker extra");
    let lock = "version = 1\n\n[[package]]\nname = \"tepochcalli-flow\"\nversion = \"0.1.0\"\nsource = { editable = \".\" }\n\n[[package]]\nname = \"huggingface-hub\"\nversion = \"2.6.9\"\n\n[[package]]\nname = \"torch\"\nversion = \"2.15.0+cpu\"\n";
    std::fs::write(vault.join(".tepochcalli/uv.lock"), lock).expect("uv lock");
    std::fs::write(vault.join("AGENTS.md"), "# AGENTS viejo\n").expect("vault fixture");
    std::fs::write(payload.join("AGENTS.md"), "# AGENTS nuevo\n").expect("payload fixture");
    std::fs::create_dir_all(payload.join(".tepochcalli")).expect("payload runtime");
    std::fs::write(payload.join(".tepochcalli/uv.lock"), lock).expect("payload lock");
    std::fs::create_dir_all(payload.join(".opencode")).expect("payload scope");
    std::fs::write(payload.join(".opencode/nuevo.md"), "# nuevo\n").expect("payload fixture");

    let mut cmd = Command::new(env!("CARGO_BIN_EXE_tepochcalli"));
    cmd.args([
        "update",
        "--non-interactive",
        "--vault",
        vault.to_str().expect("utf8 tmp"),
        "--payload",
        payload.to_str().expect("utf8 tmp"),
    ])
    .env("TEPOCHCALLI_RELEASE_BASE_URL", dead_base_url());
    scrub_proxies(&mut cmd);
    let out = cmd.output().expect("spawn update");

    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(0),
        "a local payload needs no network, stderr:\n{stderr}"
    );
    assert!(
        !stderr.contains("preflight"),
        "the local branch must not probe, got:\n{stderr}"
    );
    assert_eq!(
        std::fs::read_to_string(vault.join(".opencode/nuevo.md")).expect("alcance aplicado"),
        "# nuevo\n",
        "the local payload is applied even with the network down"
    );
    assert_eq!(
        std::fs::read_to_string(vault.join("AGENTS.md")).expect("AGENTS intacto"),
        "# AGENTS viejo\n",
        "AGENTS.md stayed out of the S4 scope"
    );
    assert!(
        !vault.join("AGENTS.md.bak").exists(),
        "update creates no .bak (staging + rename)"
    );
    assert!(
        !vault.join(tepochcalli::STAGING_DIR).exists(),
        "the staging is deleted after publishing"
    );
    assert_eq!(
        std::fs::read_dir(&vault)
            .expect("vault readable")
            .filter_map(Result::ok)
            .filter(|entry| entry
                .file_name()
                .to_string_lossy()
                .starts_with(".tepochcalli-backup-"))
            .count(),
        1,
        "the U1 backup is created with no network"
    );
}

/// Gap #1 — R-offline-1 (T13): `--offline` SKIPS the probe. The window
/// with an `Some` endpoint is an `--offline --resume` with a `--payload-url`
/// override whose I1 is artifact-resolved: the endpoint is the dead URL, the
/// guard passes via the resume arm and the install completes at 0.
///
/// Regression it detects: if the `!offline` term disappeared from the
/// preflight condition (`cli/install.rs`), the probe would kill the install
/// with `preflight` context and exit 20 instead of ending at 0 — with the
/// dead URL the failure would be deterministic.
///
/// Fixture: that of `offline_resume_with_litellm_config_does_not_veto`
/// (`e2e_install_atomicity.rs`) — litellm + artefactos I1–I5 ⇒ guard en
/// green and all phases skip.
#[test]
fn install_offline_con_override_de_url_no_sondea() {
    let dir = tempfile::tempdir().expect("tempdir");
    let vault = dir.path().join("vault");
    let rt = vault.join(".tepochcalli");
    std::fs::create_dir_all(&rt).expect("config dir");
    std::fs::create_dir_all(rt.join("db")).expect("db dir");
    std::fs::create_dir_all(rt.join("bin")).expect("bin dir");
    std::fs::create_dir_all(rt.join("venv").join("bin")).expect("venv bin dir");
    std::fs::write(rt.join("bin").join("uv"), b"fake-uv").expect("uv artifact");
    std::fs::write(
        rt.join("venv").join("bin").join("python"),
        b"#!/bin/sh\nexit 0\n",
    )
    .expect("venv artifact");
    std::fs::write(rt.join(".install-intent"), b"AGENTS.md\n").expect("intent artifact");
    std::fs::write(
        rt.join("tepochcalli.toml"),
        "[embedding]\nprovider = \"litellm\"\nmodel = \"openai/emb\"\napi_key = \"sk-fake\"\n",
    )
    .expect("config artifact");
    std::fs::write(
        rt.join("db").join("index-meta.json"),
        b"{\"model\":\"openai/emb\",\"dims\":null}\n",
    )
    .expect("meta artifact");
    std::fs::write(
        vault.join("opencode.json"),
        b"{\"mcp\": {\"servers\": {\"tepochcalli-rag\": {}}}}\n",
    )
    .expect("I1 artifact");
    assert!(
        !rt.join("models").exists(),
        "the pin requires models/ absent"
    );

    let dead = dead_base_url();
    let url = format!("{dead}/p.tar.gz");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_tepochcalli"));
    cmd.args([
        "install",
        "--non-interactive",
        "--offline",
        "--resume",
        "--vault",
        vault.to_str().expect("utf8 tmp"),
        "--payload-url",
        &url,
        "--payload-sha256",
        &"0".repeat(64),
    ])
    // Endpoint = override URL: if the probe ran, it would die here.
    .env("TEPOCHCALLI_RELEASE_BASE_URL", &dead);
    scrub_proxies(&mut cmd);
    let out = cmd.output().expect("spawn install --offline --resume");

    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(0),
        "--offline with the green guard cannot fail, stderr:\n{stderr}"
    );
    assert!(
        !stderr.contains("preflight"),
        "`--offline` must skip the probe, got:\n{stderr}"
    );
    assert!(
        stderr.contains("resume: I1 already done"),
        "I1 by artifact ⇒ override with URL but no probe, got:\n{stderr}"
    );
}

/// B1 (now only for `--payload-url`): a 404 of the override asset is
/// "the asset does not exist", not a transport problem. The status-aware
/// preflight cuts in ~ms (HEAD with an 8 s budget), before the first
/// write; I1 never enters the scene. The embedded default has no sidecar.
#[test]
fn install_con_asset_404_falla_rapido_y_sin_escribir() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let base = format!("http://{}", listener.local_addr().expect("addr"));
    let url = format!("{base}/p.tar.gz");
    let server = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().expect("accept preflight HEAD");
        let mut reader = BufReader::new(socket.try_clone().expect("clone socket"));
        let mut line = String::new();
        let _ = reader.read_line(&mut line);
        loop {
            let mut header = String::new();
            match reader.read_line(&mut header) {
                Ok(0) | Err(_) => break,
                Ok(_) if header.trim().is_empty() => break,
                Ok(_) => {}
            }
        }
        socket
            .write_all(b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
            .expect("write 404");
    });

    let dir = tempfile::tempdir().expect("tempdir");
    let vault = dir.path().join("vault");
    std::fs::create_dir_all(&vault).expect("empty vault");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_tepochcalli"));
    cmd.args([
        "install",
        "--non-interactive",
        "--vault",
        vault.to_str().expect("utf8 tmp"),
        "--payload-url",
        &url,
        "--payload-sha256",
        &"0".repeat(64),
    ])
    .env("TEPOCHCALLI_RELEASE_BASE_URL", &base);
    scrub_proxies(&mut cmd);

    let start = Instant::now();
    let out = cmd.output().expect("spawn install");
    let elapsed = start.elapsed();
    server.join().expect("server thread");
    let stderr = String::from_utf8_lossy(&out.stderr);

    assert_eq!(
        out.status.code(),
        Some(i32::from(WizardError::NetDownload.exit_code())),
        "stderr:\n{stderr}"
    );
    assert!(
        stderr.contains("no asset exists for this version"),
        "the failure must name the cause, not only `download failed`: {stderr}"
    );
    assert!(
        stderr.contains(&url),
        "the panel must show the absent asset URL: {stderr}"
    );
    assert!(
        elapsed <= Duration::from_secs(8),
        "the status-aware preflight must fail within the 8 s budget, took {elapsed:?}"
    );
    assert_eq!(
        std::fs::read_dir(&vault).expect("vault readable").count(),
        0,
        "with no asset nothing is written: neither .tepochcalli/ nor markers"
    );
}
