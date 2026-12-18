//! T2 — shared cancellation of the install (I1/I2/I4/I5).
//!
//! The `run_phases` orchestrator lives in the binary (`src/cli/`, binary-private)
//! and returns `u8`, so it is not callable from an integration target:
//! here the observable seams are pinned (same token, five milestones and cancellable
//! gate) and the typed behaviour is exercised in the Tier 1 test of
//! `src/cli/install_phases.rs`. Espejo de `int_architecture.rs`: guard textual,
//! no processes.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use tepochcalli::adapters::UreqHttpClient;
use tepochcalli::domain::{CancelToken, WizardError};
use tepochcalli::ports::HttpClient;

fn src(rel: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

fn between<'a>(text: &'a str, start: &str, end: &str) -> &'a str {
    let from = text
        .find(start)
        .unwrap_or_else(|| panic!("no start {start:?}"));
    let tail = &text[from..];
    let to = tail[start.len()..]
        .find(end)
        .unwrap_or_else(|| panic!("no end {end:?}"));
    &tail[..start.len() + to + end.len()]
}

fn count(text: &str, needle: &str) -> usize {
    text.matches(needle).count()
}

#[test]
fn int_cancel_compartido_las_cuatro_fases_comparten_el_token() {
    let install = src("src/cli/install.rs");
    let lifecycle = src("src/cli/install_lifecycle.rs");
    let phases = src("src/cli/install_phases.rs");
    let tree = src("src/cli/install_tree.rs");
    let model = src("src/cli/install_model.rs");
    let venv_deps = src("src/cli/install_venv_deps.rs");

    let composition = between(
        &install,
        "pub(crate) fn run_install(",
        "fn prepare_install(",
    );
    assert!(
        composition.contains("let prompt = CancelToken::new();"),
        "the prompt scope has its own token: {composition}"
    );
    assert!(
        composition.contains("&prompt"),
        "the prompt token is polled before the first write"
    );
    assert!(
        composition.contains("run_phases_and_rollback("),
        "the prompt scope hands over to the lifecycle: {composition}"
    );
    let runner = between(
        &lifecycle,
        "pub(crate) fn run_phases_and_rollback(",
        "fn announce_rollback(",
    );
    assert!(
        runner.contains("let cancel = CancelToken::new()") && runner.contains("run_phases("),
        "the phase scope creates the shared token with run_phases: {runner}"
    );

    let phases_body = between(
        &phases,
        "pub(crate) fn run_phases(",
        "fn run_phases_stages(",
    );
    assert!(
        phases_body.contains("cancel: &CancelToken"),
        "run_phases receives the token from run_install"
    );
    assert_eq!(
        count(&install, "CancelToken::new()"),
        1,
        "the prompt has its own token: {install}"
    );
    assert_eq!(
        count(&lifecycle, "CancelToken::new()"),
        2,
        "the phase has its own and the V-18 bar an INERT one (run_stages does not poll it; the forced exit remains record 130): {lifecycle}"
    );
    let orchestration = between(
        &phases,
        "pub(crate) fn run_phases(",
        "fn install_progress_spec(",
    );
    assert_eq!(
        count(orchestration, "CancelToken::new()"),
        0,
        "the orchestration never creates its own token (the Tier 1 test does)"
    );
    let f3_f8 = between(
        &phases,
        "fn run_phases_stages(",
        "fn install_progress_spec(",
    );
    // The five bar milestones stay intact and poll cancellation.
    assert_eq!(
        count(f3_f8, "milestone(ui, path,"),
        5,
        "the five bar milestones stay intact and poll cancellation"
    );
    // A single seam: I1/I4/I5 run their work under `run_cancellable`
    // with the same token; I2 downloads with the same token with no screen of its own.
    // The polling lives in `cancelled`, not duplicated.
    let seam = between(&phases, "fn run_phase_step<T>(", "/// Closes a `Step`");
    assert_eq!(
        count(&phases, "ui.run_cancellable("),
        1,
        "a single shared cancellation screen: {seam}"
    );
    assert!(
        seam.contains("ui.run_cancellable(&title, cancel,")
            && seam.contains("cancelled(ui, path, stage, cancel)"),
        "the seam receives the shared token and polls cancellation: {seam}"
    );
    assert_eq!(
        count(&phases, "cancelled(ui, path,"),
        2,
        "a single polling, used by the phase seam and by the milestone"
    );
    for (stage, module) in [("I1", &tree), ("I4", &venv_deps), ("I5", &venv_deps)] {
        assert!(
            module.contains(&format!("run_phase_step(ui, path, Stage::{stage},")),
            "{stage} goes through the seam with the shared token"
        );
    }
    assert!(
        model.contains("resolve_and_download(") && model.contains(", cancel, flags.offline)"),
        "I2 downloads the model with the shared token"
    );
    assert!(
        !model.contains("CancelToken::new()"),
        "I2 creates no token of its own"
    );
    assert_eq!(
        count(&phases, "advance_active_stage();"),
        1,
        "bar progress lives only in `milestone`"
    );
}

#[test]
fn int_cancel_compartido_el_cambio_pasa_su_token_a_la_descarga() {
    let stages = src("src/application/embedder_stages.rs");
    let venv_deps = src("src/cli/install_venv_deps.rs");

    assert!(
        stages.contains("run_download(") && stages.contains("&deps.cancel"),
        "the C2 change passes its token to the subprocess download"
    );
    assert!(
        venv_deps.contains("cancel") && !venv_deps.contains("CancelToken::new()"),
        "I5 uses the shared token, never a new one"
    );
    assert!(
        !venv_deps.contains("run_flow_cli(")
            && !venv_deps.contains("spawn_refresh")
            && venv_deps.contains("run_phase7("),
        "I5 no longer launches Python directly: deps, gate, sidecar and verification"
    );
}

#[test]
fn int_cancel_compartido_la_descarga_http_de_i1_y_el_uv_recibe_el_token() {
    let tree = src("src/cli/install_tree.rs");
    let venv_deps = src("src/cli/install_venv_deps.rs");
    let payload = src("src/adapters/payload.rs");
    let port = src("src/ports/net.rs");
    let http = src("src/adapters/http.rs");

    assert!(
        tree.contains("ReleasePayload::new(url, sha).with_cancel(cancel)"),
        "the --payload-url override adheres the token to its download"
    );
    assert!(
        tree.contains("embedded_payload_dir()"),
        "the default reads the embedded payload downloading nothing"
    );
    // The Releases sidecar resolver (`fetch_release_payload*`) was retired
    // (ADR-014, owner 2026-12-03): the I1 default now only reads the embedded
    // payload (positive assert above), so no remote path remains to deny.
    assert!(
        venv_deps.contains("let skip_i4") && venv_deps.contains("run_phase4(aware_http,"),
        "I4 downloads `uv` through the port with a shared token"
    );
    assert!(
        port.contains("fn download_cancellable("),
        "the HttpClient port offers the cancellable variant"
    );
    assert!(
        payload.contains("http.download_cancellable("),
        "stage_and_merge polls the token during download"
    );
    assert!(
        http.contains("FetchError::Cancelled => WizardError::UserAborted"),
        "cancelling the download is the typed exit 41"
    );
}

/// Loopback server sending the headers and then one byte every 100 ms:
/// the read advances, but the body never ends within the test deadline.
fn slow_loopback() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("loopback bind");
    let url = format!("http://{}", listener.local_addr().expect("local_addr"));
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept");
        let mut request = [0u8; 2048];
        let _ = stream.read(&mut request);
        let headers = b"HTTP/1.1 200 OK\r\nContent-Length: 1000000\r\nConnection: close\r\n\r\n";
        stream.write_all(headers).expect("cabeceras");
        for _ in 0..100 {
            thread::sleep(Duration::from_millis(100));
            if stream.write_all(b"x").is_err() {
                break;
            }
        }
    });
    url
}

/// The I1/I4 path under cancellation is the `HttpClient` port variant.
fn descarga_bajo_token(
    http: &UreqHttpClient,
    url: &str,
    dest: &Path,
    sha: &str,
    cancel: &CancelToken,
) -> Result<(), WizardError> {
    http.download_cancellable(url, dest, sha, cancel)
}

#[test]
fn int_cancel_compartido_descarga_http_lenta_devuelve_user_aborted_en_menos_de_5s() {
    let url = slow_loopback();
    let dir = tempfile::tempdir().expect("asset tempdir");
    let dest = dir.path().join("asset.tar.gz");
    let cancel = CancelToken::new();
    let worker_token = cancel.clone();
    let worker_url = url.clone();
    let dest_for_worker = dest.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    let worker = thread::spawn(move || {
        let outcome = descarga_bajo_token(
            &UreqHttpClient::new(),
            &worker_url,
            &dest_for_worker,
            &"0".repeat(64),
            &worker_token,
        );
        let _ = tx.send(outcome);
    });
    thread::sleep(Duration::from_millis(100));
    cancel.cancel();
    let started = Instant::now();
    let outcome = rx
        .recv_timeout(Duration::from_secs(8))
        .expect("the download must finish, not wait for the network timeout");
    let elapsed = started.elapsed();
    worker.join().expect("download thread");
    assert_eq!(outcome, Err(WizardError::UserAborted));
    assert!(
        elapsed < Duration::from_secs(5),
        "Esc must abort in <5 s, took {elapsed:?}"
    );
    assert!(!dest.exists(), "a cancelled download leaves no file");
}
