//! El payload por defecto (sin ningún flag `--payload*`) viaja en la rueda:
//! F3 lo fusiona desde el directorio embebido y NINGÚN request llega a la base
//! de Releases. `TEPOCHCALLI_PAYLOAD_DIR` fija un fixture local; el loopback
//! registrador demodra que no hay sidecar ni GET de asset.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use tepochcalli::adapters::payload::{
    payload_asset_url_from, payload_release_tag, release_base_url_from,
};

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn tool_available(tool: &str) -> bool {
    Command::new(tool)
        .arg("--version")
        .output()
        .is_ok_and(|out| out.status.success())
}

/// Loopback HTTP server for fixed routes, recording every requested path.
/// It serves one connection at a time (the installer fetches sequentially) and
/// stops when dropped.
struct Loopback {
    base: String,
    requests: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl Loopback {
    fn serve(routes: Vec<(String, Vec<u8>)>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let port = listener.local_addr().expect("local addr").port();
        listener.set_nonblocking(true).expect("nonblocking");
        let requests = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (seen, halted) = (Arc::clone(&requests), Arc::clone(&stop));
        let handle = std::thread::spawn(move || {
            while !halted.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => handle_request(stream, &routes, &seen),
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(2));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            base: format!("http://127.0.0.1:{port}/releases/download"),
            requests,
            stop,
            handle: Some(handle),
        }
    }

    fn requested_paths(&self) -> Vec<String> {
        self.requests.lock().expect("request log").clone()
    }
}

impl Drop for Loopback {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn handle_request(
    mut stream: std::net::TcpStream,
    routes: &[(String, Vec<u8>)],
    seen: &Mutex<Vec<String>>,
) {
    let mut reader = BufReader::new(&stream);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).is_err() {
        return;
    }
    loop {
        let mut header = String::new();
        match reader.read_line(&mut header) {
            Ok(0) => break,
            Ok(_) if header.trim().is_empty() => break,
            Ok(_) => {}
            Err(_) => break,
        }
    }
    let path = request_line
        .split_whitespace()
        .nth(1)
        .unwrap_or("")
        .to_string();
    seen.lock().expect("record").push(path.clone());
    let body = routes
        .iter()
        .find(|(route, _)| *route == path)
        .map(|(_, body)| body.as_slice());
    let (status, payload) = match body {
        Some(body) => ("200 OK", body),
        None => ("404 Not Found", &[][..]),
    };
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        payload.len()
    );
    let _ = stream.write_all(payload);
    let _ = stream.flush();
}

#[test]
fn default_install_uses_the_embedded_payload_without_touching_releases() {
    if !tool_available("sh") || !tool_available("curl") {
        // The install phases shell out (uv/venv) on the real path; on an image
        // without the POSIX toolchain this e2e cannot mean anything.
        println!("skip: sh and/or curl unavailable (POSIX toolchain the install phases need)");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    // Fixture with exactly the files `embedded_payload_dir()` validates.
    let payload = dir.path().join("payload");
    std::fs::create_dir_all(payload.join(".tepochcalli/flow")).expect("flow");
    std::fs::create_dir_all(payload.join(".tepochcalli/mcp")).expect("mcp");
    std::fs::write(payload.join("AGENTS.md"), b"# vault agent rules\n").expect("AGENTS");
    std::fs::write(
        payload.join("opencode.json"),
        b"{\"mcp\": {\"servers\": {\"tepochcalli-rag\": {}}}}\n",
    )
    .expect("opencode");
    std::fs::write(payload.join(".tepochcalli/uv.lock"), b"lock").expect("uv.lock");
    // A recorder standing in for the release base: any sidecar GET or asset
    // download would show up here (and answer 404, failing the install).
    let server = Loopback::serve(vec![]);

    let vault = dir.path().join("vault");
    // F4/F5/F8 need the real network and a venv; pre-marking them done keeps
    // this run hermetic. F3 stays unmarked: it is the phase under test.
    // L3-3 artifact-first: el fixture sirve los artefactos que el probe exige.
    std::fs::create_dir_all(vault.join(".tepochcalli")).expect("state dir");
    std::fs::write(
        vault.join(".tepochcalli").join(".install-state"),
        "F1\nF2\nF4\nF5\nF8\n",
    )
    .expect("state marker");
    std::fs::create_dir_all(vault.join(".tepochcalli").join("bin")).expect("uv bin dir");
    std::fs::write(
        vault.join(".tepochcalli").join("bin").join("uv"),
        b"fake-uv",
    )
    .expect("uv artifact");
    std::fs::create_dir_all(vault.join(".tepochcalli").join("venv").join("bin"))
        .expect("venv bin dir");
    std::fs::write(
        vault
            .join(".tepochcalli")
            .join("venv")
            .join("bin")
            .join("python"),
        b"#!/bin/sh\nexit 0\n",
    )
    .expect("venv python artifact");
    let out = Command::new(env!("CARGO_BIN_EXE_tepochcalli"))
        .args([
            "install",
            "--non-interactive",
            "--skip-model",
            "--resume",
            "--vault",
        ])
        .arg(vault.to_str().expect("utf8 tmp"))
        .env("TEPOCHCALLI_PAYLOAD_DIR", &payload)
        .env("TEPOCHCALLI_RELEASE_BASE_URL", &server.base)
        .output()
        .expect("spawn install");
    let requests = server.requested_paths();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();

    assert!(
        requests.is_empty(),
        "el path embebido no puede sondear ni descargar: {requests:?}"
    );
    assert_eq!(out.status.code(), Some(0), "stderr:\n{stderr}");
    // F3 merged the tree from the local fixture, not from a tarball.
    assert_eq!(
        std::fs::read_to_string(vault.join("AGENTS.md")).expect("merged AGENTS"),
        "# vault agent rules\n"
    );
    assert_eq!(
        std::fs::read_to_string(vault.join("opencode.json")).expect("merged opencode"),
        "{\"mcp\": {\"servers\": {\"tepochcalli-rag\": {}}}}\n"
    );
    assert!(
        stderr.contains("payload: directorio embebido"),
        "the install must name the embedded payload, got:\n{stderr}"
    );
}

#[test]
fn release_base_url_defaults_to_https_and_plain_http_is_override_only() {
    // Decision, matching `installers/install.sh` (which documents
    // TEPOCHCALLI_RELEASE_BASE_URL as a mirror/loopback seam and drops the
    // https pin for a non-https base): plain http is NEVER the release base —
    // the default is https and never `latest` — but the explicit override may
    // be plain http, because 127.0.0.1 cannot present a TLS certificate and
    // the trust gate is the SHA-256 sidecar, not the transport.
    let default = release_base_url_from(None);
    assert!(
        default.starts_with("https://"),
        "the release base must be https: {default}"
    );
    assert!(
        !default.contains("latest"),
        "no floating `latest`: {default}"
    );
    let asset = payload_asset_url_from(&default, VERSION);
    assert!(asset.starts_with(&format!("{default}/")), "planned {asset}");
    assert!(
        asset.contains(VERSION) && !asset.contains("latest"),
        "planned {asset}"
    );
    // Empty counts as unset, exactly like the script's `[ -n "$BASE_URL" ]`.
    assert_eq!(release_base_url_from(Some("  ")), default);
    // The override is honoured verbatim (trailing slash trimmed), plain http
    // included — that is the loopback-mirror seam, and the only way to get it.
    let mirror = release_base_url_from(Some("http://127.0.0.1:1234/releases/download/"));
    assert_eq!(mirror, "http://127.0.0.1:1234/releases/download");
    assert!(payload_asset_url_from(&mirror, VERSION)
        .starts_with(&format!("{mirror}/{}/", payload_release_tag(VERSION))));
}
