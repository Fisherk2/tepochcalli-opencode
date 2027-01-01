//! Loopback coverage for the surviving payload surfaces: host classification
//! (`is_loopback_base`/`mirror_http_non_loopback`, gates used in production)
//! and the explicit `--payload-url` asset path (`ReleasePayload::new` +
//! SHA-256).
//!
//! The automatic sidecar/version resolution was retired (ADR-014, owner
//! 2026-12-03): only the explicit URL remains, so these tests never resolve a
//! release asset or a `latest`.

// Shared helpers: `sha256_hex`.
mod common;

use std::io::{Read, Write};
use std::net::TcpListener;

use common::helpers::sha256_hex;
use tepochcalli::adapters::{is_loopback_base, mirror_http_non_loopback, ReleasePayload};

/// L4-2: host classification — loopback (127/::1/localhost) and non-loopback http
/// mirror.
#[test]
fn loopback_and_mirror_classification() {
    assert!(is_loopback_base("http://127.0.0.1:9/dl"));
    assert!(is_loopback_base("http://localhost:1234/dl"));
    assert!(is_loopback_base("https://[::1]/dl"));
    assert!(!is_loopback_base("https://github.com/x"));
    assert!(!is_loopback_base("http://mirror-public.test/x"));
    assert!(mirror_http_non_loopback("http://mirror-public.test/x"));
    assert!(!mirror_http_non_loopback("https://mirror-public.test/x"));
    assert!(!mirror_http_non_loopback("http://127.0.0.1:9/x"));
}

/// Serve `body` once on 127.0.0.1; returns the URL to GET.
fn serve_bytes_once(body: Vec<u8>) -> (String, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let port = listener.local_addr().expect("local addr").port();
    let handle = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept one conn");
        let mut buf = vec![0u8; 8192];
        let _ = stream.read(&mut buf);
        let header = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        stream.write_all(header.as_bytes()).expect("write header");
        stream.write_all(&body).expect("write body");
    });
    (format!("http://127.0.0.1:{port}/asset"), handle)
}

fn tar_gz(files: &[(&str, &[u8])]) -> Vec<u8> {
    use std::io::Write as _;
    let mut tar_buf = Vec::new();
    {
        let mut builder = tar::Builder::new(&mut tar_buf);
        for (name, body) in files {
            let mut header = tar::Header::new_gnu();
            header.set_size(body.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            builder
                .append_data(&mut header, name, *body)
                .expect("tar fixture");
        }
        builder.into_inner().expect("finish tar");
    }
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(&tar_buf).expect("gzip fixture");
    encoder.finish().expect("finish gzip")
}

/// `--payload-url`: an explicit URL + SHA over loopback materializes the asset
/// into the vault (transport is the URL, the checksum is trust).
#[test]
fn release_payload_new_materializes_over_loopback() {
    use tepochcalli::ports::PayloadSource as _;
    let asset = tar_gz(&[("notes.md", b"# from release\n")]);
    let hex = sha256_hex(&asset);
    let (url, handle) = serve_bytes_once(asset);
    let release = ReleasePayload::new(&url, &hex);

    let vault = tempfile::tempdir().expect("tempdir");
    let written = release
        .materialize_report(vault.path())
        .expect("loopback asset")
        .written;
    handle.join().expect("server thread");
    assert_eq!(
        std::fs::read_to_string(vault.path().join("notes.md")).expect("read back"),
        "# from release\n"
    );
    assert!(written.iter().any(|p| p.ends_with("notes.md")));
}
