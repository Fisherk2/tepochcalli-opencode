//! R-offline-1 (T13): the preflight network probe, in-process and against
//! real loopback — no external network nor child process.
//!
//! The contract is three distinct questions: "is there network?" (`probe`: any
//! HTTP status counts, 503 included), "does the asset exist?" (`probe_asset`: only
//! 2xx) and "does transport fail?" (⇒ `NetDownload`), plus the L4-2 guard that
//! decides BEFORE the network: `https_only` rejects non-loopback `http://` with no
//! abrir socket ni consultar DNS.

use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Mutex, Once};
use std::time::{Duration, Instant};

use tepochcalli::adapters::UreqHttpClient;
use tepochcalli::ports::HttpClient;
use tepochcalli::WizardError;

/// The environment's proxies would break loopback; a single write, before
/// any test probes (the rest waits for this `Once`). Only
/// loopback is saved from the proxy: `*` would also turn off the `ALL_PROXY` the
/// L4-2 guard tests pin to prove the NON-loopback request
/// would leave without the guard (with `*` the guard would be unprovable).
fn no_proxy_for_loopback() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| std::env::set_var("NO_PROXY", "127.0.0.1,localhost"));
}

/// Serializes the pinning of `ALL_PROXY` among guard tests: if two pointed
/// at it at once, the other's assert would run against an already-closed proxy
/// and lose discriminating power.
static PROXY_ENV: Mutex<()> = Mutex::new(());

/// Reads a full HTTP request (up to the blank line): closing with
/// unread client bytes would fire RST and break determinism.
fn read_http_headers(socket: &TcpStream) {
    let mut reader = BufReader::new(socket.try_clone().expect("clone socket"));
    loop {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) if line == "\r\n" || line == "\n" => return,
            Ok(_) => {}
        }
    }
}

/// Restores `ALL_PROXY` to its previous value upon drop: `set_var` mutates the parent
/// of ALL the binary's tests, so it cannot stay stuck.
struct AllProxyGuard {
    previous: Option<std::ffi::OsString>,
}

impl Drop for AllProxyGuard {
    fn drop(&mut self) {
        match self.previous.take() {
            Some(value) => std::env::set_var("ALL_PROXY", value),
            None => std::env::remove_var("ALL_PROXY"),
        }
    }
}

/// Live http proxy on loopback + `ALL_PROXY` pointing to it: any
/// non-loopback `http://` request escaping the guard ends here and
/// gets a 200 answer. Returns the addr (to unblock an `accept` the
/// guard prevented), the server thread and the guard restoring `ALL_PROXY`.
fn live_mirror_proxy() -> (SocketAddr, std::thread::JoinHandle<()>, AllProxyGuard) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mirror proxy");
    let addr = listener.local_addr().expect("mirror proxy addr");
    let server = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().expect("accept at mirror proxy");
        // ureq 3.5 tunnels via CONNECT even with an http proxy (`is_connect`
        // is true for Http|Https): first the handshake, then the real
        // request inside the tunnel. Both reads complete (or reach EOF with the
        // dummy) before answering.
        read_http_headers(&socket);
        let _ = socket.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n");
        read_http_headers(&socket);
        let _ = socket.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n");
    });
    let previous = std::env::var_os("ALL_PROXY");
    std::env::set_var("ALL_PROXY", format!("http://{addr}"));
    (addr, server, AllProxyGuard { previous })
}

/// Full request to unblock the proxy's `accept` when the guard
/// prevented the probe from arriving (without it the `join` would hang the thread).
fn dummy_proxy_request(addr: SocketAddr) {
    if let Ok(mut stream) = TcpStream::connect(addr) {
        let _ = stream.write_all(b"GET / HTTP/1.1\r\nHost: mirror-public.test\r\n\r\n");
    }
}

/// Loopback server answering a fixed status to a single HEAD/GET request.
fn serve_status(status_line: &'static str) -> (SocketAddr, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().expect("loopback addr");
    let server = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().expect("accept probe");
        read_http_headers(&socket);
        socket
            .write_all(format!("{status_line}\r\ncontent-length: 0\r\n\r\n").as_bytes())
            .expect("write status");
    });
    (addr, server)
}

/// B1: the nonexistent asset is not "live network". `probe` keeps answering Ok to
/// any status (R-offline-1 contract); the status-aware probe must
/// distinguish it before F3 spends its 120 s timeout on the sidecar.
#[test]
fn probe_asset_404_no_existe_y_200_si() {
    no_proxy_for_loopback();
    let (addr, server) = serve_status("HTTP/1.1 404 Not Found");
    let missing = UreqHttpClient::new().probe_asset(&format!("http://{addr}/asset.sha256"));
    server.join().expect("server thread");
    assert_eq!(missing, Ok(false), "a 404 is not a present asset");

    let (addr, server) = serve_status("HTTP/1.1 200 OK");
    let present = UreqHttpClient::new().probe_asset(&format!("http://{addr}/asset.sha256"));
    server.join().expect("server thread");
    assert_eq!(present, Ok(true));
}

#[test]
fn probe_ok_con_cualquier_status() {
    no_proxy_for_loopback();
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().expect("loopback addr");
    let server = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().expect("accept probe");
        let mut reader = BufReader::new(socket.try_clone().expect("clone socket"));
        let mut line = String::new();
        let _ = reader.read_line(&mut line);
        socket
            .write_all(b"HTTP/1.1 503 Service Unavailable\r\ncontent-length: 0\r\n\r\n")
            .expect("write 503");
    });

    let result = UreqHttpClient::new().probe(&format!("http://{addr}/x"));
    server.join().expect("server thread");

    assert!(
        result.is_ok(),
        "an HTTP status counts as live network: {result:?}"
    );
}

#[test]
fn probe_sin_red_es_net_download() {
    no_proxy_for_loopback();
    // Closed port: bind + drop leaves loopback with no listener.
    let addr = TcpListener::bind("127.0.0.1:0")
        .expect("bind a port to close")
        .local_addr()
        .expect("loopback addr");

    let result = UreqHttpClient::new().probe(&format!("http://{addr}/x"));

    assert_eq!(result, Err(WizardError::NetDownload));
}

/// Gap #3 — L4-2 in `probe`: with `https_only=true` (default) a
/// non-loopback `http://` is rejected BEFORE opening a socket or consulting DNS,
/// so the result is `NetDownload` (preflight exit 20) and does not
/// depend on the network: this test's live proxy receives not even one
/// probe connection.
///
/// Regression it detects: if `probe` stopped going through the guard (or the
/// rejection mapped to another `WizardError`), the request would leave via the
/// live proxy and the assert would put the test in red. A DEAD proxy would not
/// discriminate: it would also give `Err` even without the guard.
#[test]
fn probe_http_no_loopback_se_rechaza_sin_tocar_la_red() {
    no_proxy_for_loopback();
    let _gate = PROXY_ENV
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let (proxy, server, _env) = live_mirror_proxy();

    let result = UreqHttpClient::new().probe("http://mirror-public.test/x");

    dummy_proxy_request(proxy);
    server.join().expect("mirror proxy thread");
    assert_eq!(
        result,
        Err(WizardError::NetDownload),
        "unauthorized non-loopback http ⇒ NetDownload (exit 20)"
    );
}

/// Gap #4(c) — consented http mirror path (L4-2): with
/// `https_only=false` the SAME non-loopback `http://` IS probed — the
/// authorized client reaches transport and the live proxy answers 200.
///
/// Regression it detects: if `with_https_only(false)` stopped relaxing the
/// guard (or the constructor disappeared), the early rejection would return
/// `Err(NetDownload)` instead of `Ok(())`. It shares the live proxy with the
/// guard test: the pair pins the full L4-2 contract in `probe`.
#[test]
fn probe_con_mirror_http_autorizado_sondea_ok() {
    no_proxy_for_loopback();
    let _gate = PROXY_ENV
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let (proxy, server, _env) = live_mirror_proxy();

    let result = UreqHttpClient::with_https_only(false).probe("http://mirror-public.test/x");

    dummy_proxy_request(proxy);
    server.join().expect("mirror proxy thread");
    assert_eq!(result, Ok(()), "the authorized mirror must probe");
}

/// Gap #4(a) — `probe` contract edge: it follows redirects — a 302 on
/// loopback with a live destination ends in `Ok(())`, well below the
/// `PROBE_TIMEOUT` (8 s) and with the same hop the client accepts.
///
/// Regression it detects: a `max_redirects` of 0 (or treating 3xx as a
/// failure even with `http_status_as_error(false)`) would turn the hop into
/// `NetDownload` and the test would go red.
#[test]
fn probe_sigue_un_redirect_hasta_un_200() {
    no_proxy_for_loopback();
    // Final redirect destination.
    let final_listener = TcpListener::bind("127.0.0.1:0").expect("bind final");
    let final_addr = final_listener.local_addr().expect("final addr");
    let final_server = std::thread::spawn(move || {
        let (mut socket, _) = final_listener.accept().expect("accept final");
        read_http_headers(&socket);
        socket
            .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n")
            .expect("write 200");
    });

    // Origin answering 302 towards the destination.
    let origin_listener = TcpListener::bind("127.0.0.1:0").expect("bind origin");
    let origin_addr = origin_listener.local_addr().expect("origin addr");
    let origin_server = std::thread::spawn(move || {
        let (mut socket, _) = origin_listener.accept().expect("accept origin");
        read_http_headers(&socket);
        let response = format!(
            "HTTP/1.1 302 Found\r\nlocation: http://{final_addr}/ok\r\ncontent-length: 0\r\n\r\n"
        );
        socket.write_all(response.as_bytes()).expect("write 302");
    });

    let result = UreqHttpClient::new().probe(&format!("http://{origin_addr}/x"));
    origin_server.join().expect("origin thread");
    final_server.join().expect("final thread");

    assert!(
        result.is_ok(),
        "a redirect followed to a 200 counts as live network: {result:?}"
    );
}

/// Gap #4(b) — `probe` contract edge: a loopback server accepting but NEVER
/// answering exhausts `PROBE_TIMEOUT` (8 s) ⇒ `NetDownload`. Takes ~8 s: it is
/// loopback, no real network; the thread closes with `join` after freeing the socket.
///
/// Regression it detects: without the probe timeout `probe` would hang
/// (or would fail early); the 7 s floor proves the failure came from
/// the 8 s budget and not from a premature socket close.
#[test]
fn probe_con_servidor_mudo_agota_el_timeout() {
    no_proxy_for_loopback();
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mute server");
    let addr = listener.local_addr().expect("mute addr");
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let server = std::thread::spawn(move || {
        // `_socket` lives until the end of the scope: closing it immediately
        // would make ureq fail back, not by timeout.
        let (_socket, _) = listener.accept().expect("accept probe");
        let _ = rx.recv_timeout(Duration::from_secs(20));
    });

    let start = Instant::now();
    let result = UreqHttpClient::new().probe(&format!("http://{addr}/x"));
    let elapsed = start.elapsed();
    let _ = tx.send(());
    // Unblocks an `accept` the probe never reached (if the guard also rejected
    // loopback), so the `join` never hangs.
    let _ = TcpStream::connect(addr);
    server.join().expect("mute server thread");

    assert_eq!(result, Err(WizardError::NetDownload));
    assert!(
        elapsed >= Duration::from_secs(7),
        "the failure must come from the 8 s budget, not from a premature close: {elapsed:?}"
    );
}
