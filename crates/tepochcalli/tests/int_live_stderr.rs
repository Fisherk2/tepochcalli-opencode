//! El stderr (y ahora también el stdout) del hijo llega a la salida viva
//! ANTES de que el proceso termine: ambos pipes se drenan en hilos paralelos
//! línea a línea (el orden viejo —stdout hasta el EOF y solo después stderr—
//! dejaba la barra tqdm muda hasta el final).

use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use tepochcalli::adapters::StdCommandRunner;
use tepochcalli::ports::{set_live_output, CommandRunner, LiveOutput};

/// Salida viva de test: reenvía lo vivo por un canal y guarda cada clase.
#[derive(Default)]
struct Sink {
    tx: Mutex<Option<mpsc::Sender<String>>>,
    progress: Mutex<Vec<String>>,
    logs: Mutex<Vec<String>>,
}

impl LiveOutput for Sink {
    fn log(&self, line: &str) {
        if let Ok(mut logs) = self.logs.lock() {
            logs.push(line.to_string());
        }
    }

    fn progress(&self, line: &str) {
        if let Ok(mut progress) = self.progress.lock() {
            progress.push(line.to_string());
        }
        if let Ok(tx) = self.tx.lock() {
            if let Some(tx) = tx.as_ref() {
                let _ = tx.send(line.to_string());
            }
        }
    }

    fn stage(&self, _label: Option<&str>) {}

    fn milestone(&self, _label: &str, _elapsed: Duration) {}
}

#[test]
fn el_stderr_del_hijo_llega_en_vivo_y_el_tqdm_va_a_la_barra() {
    let (tx, rx) = mpsc::channel::<String>();
    let sink = Arc::new(Sink::default());
    *sink.tx.lock().expect("canal del sink") = Some(tx);
    set_live_output(Some(Arc::clone(&sink) as Arc<dyn LiveOutput>));

    let dir = tempfile::tempdir().expect("tempdir del hijo");
    let cwd = dir.path().to_path_buf();
    let runner = StdCommandRunner;
    let script = "printf 'downloading 43%% 1/2\\r' >&2; \
                  printf '\\033[31mrojo\\033[0m\\n' >&2; \
                  sleep 1.2; printf '{\"ok\":true}'";

    // El observador espera medio segundo: si la línea llega, lo hizo mientras
    // el hijo seguía durmiendo (el runner no vuelve antes de 1,2 s).
    let observer = std::thread::spawn(move || rx.recv_timeout(Duration::from_millis(600)).ok());
    let started = Instant::now();
    let out = runner
        .run_with_timeout("sh", &["-c", script], &cwd, &[], Duration::from_secs(10))
        .expect("spawn sh");
    let elapsed = started.elapsed();
    let live = observer
        .join()
        .expect("hilo observador")
        .expect("el stderr llegó en vivo, no al final");
    set_live_output(None);

    assert!(
        elapsed >= Duration::from_millis(1_000),
        "el hijo debía seguir vivo al llegar la línea: {elapsed:?}"
    );
    assert!(live.contains("downloading 43% 1/2"), "línea viva: {live}");
    let progress = sink.progress.lock().expect("progreso vivo");
    assert_eq!(
        progress.as_slice(),
        ["downloading 43% 1/2"],
        "la línea tqdm va a la barra, no al log"
    );
    let logs = sink.logs.lock().expect("logs vivos");
    // El stdout del hijo también viaja en vivo como línea de log (ya no
    // espera al volcado final, que queda solo para corridas sin pantalla).
    assert_eq!(
        logs.as_slice(),
        ["rojo", "{\"ok\":true}"],
        "log sin ANSI, stdout incluido: {logs:?}"
    );

    assert_eq!(out.status, 0);
    assert_eq!(out.stdout, "{\"ok\":true}", "stdout completo al llamador");
    assert!(
        out.stderr.contains("downloading 43% 1/2") && out.stderr.contains('\u{1b}'),
        "el stderr completo se conserva tal cual: {:?}",
        out.stderr
    );
}
