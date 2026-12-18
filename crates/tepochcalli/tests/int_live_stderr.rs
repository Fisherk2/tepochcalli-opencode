//! The child's stderr (and now also stdout) reaches the live output
//! BEFORE the process ends: both pipes drain on parallel threads
//! line by line (the old order —stdout to EOF and only then stderr—
//! left the tqdm bar mute until the end).

use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use tepochcalli::adapters::StdCommandRunner;
use tepochcalli::ports::{set_live_output, CommandRunner, LiveOutput};

/// Test live output: forwards the live stream through a channel and stores each class.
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
    *sink.tx.lock().expect("sink channel") = Some(tx);
    set_live_output(Some(Arc::clone(&sink) as Arc<dyn LiveOutput>));

    let dir = tempfile::tempdir().expect("child tempdir");
    let cwd = dir.path().to_path_buf();
    let runner = StdCommandRunner;
    let script = "printf 'downloading 43%% 1/2\\r' >&2; \
                  printf '\\033[31mrojo\\033[0m\\n' >&2; \
                  sleep 1.2; printf '{\"ok\":true}'";

    // The observer waits half a second: if the line arrives, it did so while
    // the child was still sleeping (the runner does not return before 1.2 s).
    let observer = std::thread::spawn(move || rx.recv_timeout(Duration::from_millis(600)).ok());
    let started = Instant::now();
    let out = runner
        .run_with_timeout("sh", &["-c", script], &cwd, &[], Duration::from_secs(10))
        .expect("spawn sh");
    let elapsed = started.elapsed();
    let live = observer
        .join()
        .expect("hilo observador")
        .expect("the stderr arrived live, not at the end");
    set_live_output(None);

    assert!(
        elapsed >= Duration::from_millis(1_000),
        "the child had to still be alive when the line arrived: {elapsed:?}"
    );
    assert!(live.contains("downloading 43% 1/2"), "live line: {live}");
    let progress = sink.progress.lock().expect("progreso vivo");
    assert_eq!(
        progress.as_slice(),
        ["downloading 43% 1/2"],
        "the tqdm line goes to the bar, not to the log"
    );
    let logs = sink.logs.lock().expect("logs vivos");
    // The child's stdout also travels live as a log line (it no longer
    // waits for the final dump, which remains only for screenless runs).
    assert_eq!(
        logs.as_slice(),
        ["rojo", "{\"ok\":true}"],
        "log with no ANSI, stdout included: {logs:?}"
    );

    assert_eq!(out.status, 0);
    assert_eq!(out.stdout, "{\"ok\":true}", "full stdout to the caller");
    assert!(
        out.stderr.contains("downloading 43% 1/2") && out.stderr.contains('\u{1b}'),
        "the full stderr is preserved as-is: {:?}",
        out.stderr
    );
}
