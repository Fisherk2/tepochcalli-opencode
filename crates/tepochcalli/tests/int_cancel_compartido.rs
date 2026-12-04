//! T2 — cancelación compartida del install (F3/F4/F5/F7 + refresh).
//!
//! El orquestador `run_phases` vive en el binario (`src/cli/`, binary-private)
//! y devuelve `u8`, así que no es llamable desde un target de integración:
//! aquí se fijan las costuras observables (mismo token, siete hitos y refresh
//! cancelable) y el comportamiento tipado se ejerce en el test Tier 1 de
//! `src/cli/install_phases.rs`. Espejo de `int_architecture.rs`: guard textual,
//! sin processes.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use tepochcalli::adapters::UreqHttpClient;
use tepochcalli::application::flow_contract::spawn_refresh_with_cancel;
use tepochcalli::domain::{CancelToken, WizardError};
use tepochcalli::ports::{CommandOutput, CommandRunner, HttpClient};

fn src(rel: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

fn between<'a>(text: &'a str, start: &str, end: &str) -> &'a str {
    let from = text
        .find(start)
        .unwrap_or_else(|| panic!("sin inicio {start:?}"));
    let tail = &text[from..];
    let to = tail[start.len()..]
        .find(end)
        .unwrap_or_else(|| panic!("sin fin {end:?}"));
    &tail[..start.len() + to + end.len()]
}

fn count(text: &str, needle: &str) -> usize {
    text.matches(needle).count()
}

#[test]
fn int_cancel_compartido_las_cuatro_fases_comparten_el_token() {
    let install = src("src/cli/install.rs");
    let phases = src("src/cli/install_phases.rs");

    let composition = between(
        &install,
        "pub(crate) fn run_install(",
        "fn prepare_install(",
    );
    assert!(
        composition.contains("let prompt = CancelToken::new();"),
        "el alcance prompt tiene su propio token: {composition}"
    );
    assert!(
        composition.contains("&prompt"),
        "el token del prompt se sondea antes del primer write"
    );
    let runner = between(
        &install,
        "fn run_phases_and_rollback(",
        "fn announce_rollback(",
    );
    assert!(
        runner.contains("let cancel = CancelToken::new()") && runner.contains("run_phases("),
        "el alcance fase crea el token compartido con run_phases: {runner}"
    );

    let phases_body = between(
        &phases,
        "pub(crate) fn run_phases(",
        "fn run_phases_stages(",
    );
    assert!(
        phases_body.contains("cancel: &CancelToken"),
        "run_phases recibe el token de run_install"
    );
    assert_eq!(
        count(&install, "CancelToken::new()"),
        2,
        "dos alcances, un token cada uno: prompt y fase (V-18 ya no absorbe)"
    );
    let orchestration = between(
        &phases,
        "pub(crate) fn run_phases(",
        "fn install_progress_spec(",
    );
    assert_eq!(
        count(orchestration, "CancelToken::new()"),
        0,
        "la orquestación nunca crea un token propio (el test Tier 1 sí)"
    );
    let f3_f8 = between(
        &phases,
        "fn run_phases_stages(",
        "fn install_progress_spec(",
    );
    // Una sola costura: F3/F4/F5/F7 corren su trabajo bajo `run_cancellable`
    // con el mismo token; el sondeo vive en `cancelled`, no duplicado.
    let seam = between(&phases, "fn run_phase_step<T>(", "/// Cierra un hito");
    assert_eq!(
        count(&phases, "ui.run_cancellable("),
        1,
        "una sola pantalla de cancelación compartida: {seam}"
    );
    assert!(
        seam.contains("ui.run_cancellable(&title, cancel,")
            && seam.contains("cancelled(ui, path, phase, cancel)"),
        "la costura recibe el token compartido y sondea la cancelación: {seam}"
    );
    assert_eq!(
        count(&phases, "cancelled(ui, path,"),
        2,
        "un solo sondeo, usado por la costura de fase y por el hito"
    );
    for phase in ["F3", "F4", "F5", "F7"] {
        assert!(
            f3_f8.contains(&format!("run_phase_step(ui, path, Phase::{phase}, cancel,")),
            "{phase} pasa por la costura con el token compartido"
        );
    }
    assert_eq!(
        count(f3_f8, "milestone(ui, path,"),
        7,
        "los siete hitos de la barra siguen intactos y sondean la cancelación"
    );
    assert_eq!(
        count(&phases, "advance_active_stage();"),
        1,
        "el avance de la barra vive solo en `milestone`"
    );
}

#[test]
fn int_cancel_compartido_el_refresh_recibe_el_token() {
    let contract = src("src/application/flow_contract.rs");
    let swap = src("src/application/swap.rs");
    let phases = src("src/cli/install_phases.rs");

    assert!(
        contract.contains("Some(cancel)") && contract.contains("REFRESH_TIMEOUT"),
        "el trunk del refresh reenvía el token a run_flow_cli"
    );
    assert!(
        swap.contains("run_refresh(deps.proc, vault, &deps.cancel)"),
        "el swap pasa su token al refresh"
    );
    let f7 = between(
        &phases,
        "// F7: the index metadata only",
        "// hito 6/7: F7 índice",
    );
    assert!(
        f7.contains("cancel") && !f7.contains("CancelToken::new()"),
        "F7 usa el token compartido, nunca uno nuevo: {f7}"
    );
    assert!(
        !f7.contains("run_flow_cli(")
            && !f7.contains("spawn_refresh")
            && f7.contains("run_phase7("),
        "F7 ya no lanza Python: solo escribe la metadata: {f7}"
    );
}

#[test]
fn int_cancel_compartido_la_descarga_http_de_f3_y_f4_recibe_el_token() {
    let phases = src("src/cli/install_phases.rs");
    let payload = src("src/adapters/payload.rs");
    let port = src("src/ports/net.rs");
    let http = src("src/adapters/http.rs");

    let f3 = between(
        &phases,
        "run_phase_step(ui, path, Phase::F3,",
        "hito 1/7: F3 payload",
    );
    assert!(
        f3.contains("ReleasePayload::new(url, sha).with_cancel(cancel)"),
        "el override --payload-url adhiere el token a su descarga: {f3}"
    );
    assert!(
        f3.contains("embedded_payload_dir().and_then(|dir|"),
        "el default lee el payload embebido sin descargar nada: {f3}"
    );
    // El resolvedor de sidecar de Releases (`fetch_release_payload*`) se retiró
    // (ADR-014, dueño 2026-12-03): el default de F3 ya solo lee el payload
    // embebido (assert positivo arriba), así que no queda ruta remota que negar.
    let f4 = between(&phases, "let skip_f4", "hito 2/7: F4 uv");
    assert!(
        f4.contains("run_phase4(&aware_http,"),
        "F4 descarga `uv` por el puerto con token compartido: {f4}"
    );
    assert!(
        port.contains("fn download_cancellable("),
        "el puerto HttpClient ofrece la variante cancelable"
    );
    assert!(
        payload.contains("http.download_cancellable("),
        "stage_and_merge sondea el token durante la descarga"
    );
    assert!(
        http.contains("FetchError::Cancelled => WizardError::UserAborted"),
        "cancelar la descarga es la salida tipada 41"
    );
}

/// Runner que falla el test si alguien intenta spawn con el token disparado.
struct NeverSpawn;

impl CommandRunner for NeverSpawn {
    fn run(
        &self,
        _program: &str,
        _args: &[&str],
        _cwd: &Path,
        _env: &[(&str, &str)],
    ) -> Result<CommandOutput, WizardError> {
        panic!("el refresh cancelado no debe llegar al spawn");
    }
}

#[test]
fn int_cancel_compartido_refresh_cancelado_no_llega_al_spawn() {
    let vault = tempfile::tempdir().expect("tempdir del fixture");
    let python = vault.path().join(".tepochcalli/venv/bin/python");
    std::fs::create_dir_all(python.parent().expect("padre del intérprete")).expect("venv fixture");
    std::fs::write(&python, b"fake-python").expect("intérprete fixture");
    let cancel = CancelToken::new();
    cancel.cancel();
    assert_eq!(
        spawn_refresh_with_cancel(&NeverSpawn, vault.path(), &cancel),
        Err(WizardError::UserAborted),
        "el refresh honra el mismo token antes de tocar el hijo"
    );
}

/// Servidor loopback que envía las cabeceras y luego un byte cada 100 ms:
/// la lectura avanza, pero el body nunca termina dentro del plazo del test.
fn slow_loopback() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind en loopback");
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

/// La ruta de F3/F4 bajo cancelación es la variante del puerto `HttpClient`.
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
    let dir = tempfile::tempdir().expect("tempdir del asset");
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
        .expect("la descarga debe terminar, no aguardar el timeout de red");
    let elapsed = started.elapsed();
    worker.join().expect("hilo de descarga");
    assert_eq!(outcome, Err(WizardError::UserAborted));
    assert!(
        elapsed < Duration::from_secs(5),
        "Esc debe abortar en <5 s, tardó {elapsed:?}"
    );
    assert!(!dest.exists(), "una descarga cancelada no deja fichero");
}
