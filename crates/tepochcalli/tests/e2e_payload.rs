//! El payload por defecto (sin ningún flag `--payload*`) viaja en la rueda:
//! I1 lo fusiona desde el directorio embebido y NINGÚN request llega a la base
//! de Releases. `TEPOCHCALLI_PAYLOAD_DIR` fija un fixture local; el loopback
//! registrador demodra que no hay sidecar ni GET de asset.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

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
    // I4/I5/I2/I3 se saltean por marker + artefacto y queda hermético; I1
    // queda sin marcar: es la etapa bajo test (fusión local, sin red).
    // L3-3 artifact-first: el fixture sirve los artefactos que el probe exige.
    std::fs::create_dir_all(vault.join(".tepochcalli")).expect("state dir");
    std::fs::write(
        vault.join(".tepochcalli").join(".install-state"),
        "I2\nI3\nI4\nI5\n",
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
    // I1 merged the tree from the local fixture, not from a tarball, and
    // defined MODEL_DIR in the managed entry.
    assert_eq!(
        std::fs::read_to_string(vault.join("AGENTS.md")).expect("merged AGENTS"),
        "# vault agent rules\n"
    );
    let merged: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(vault.join("opencode.json")).expect("merged opencode"),
    )
    .expect("merged opencode parses");
    let env = &merged["mcp"]["servers"]["tepochcalli-rag"]["environment"];
    assert_eq!(env["TEPOCHCALLI_ROOT"], ".");
    assert_eq!(env["MODEL_DIR"], ".tepochcalli/models");
    assert!(
        stderr.contains("payload: embedded directory"),
        "the install must name the embedded payload, got:\n{stderr}"
    );
}
