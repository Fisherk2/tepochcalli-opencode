//! Log by levels with file and trail on screen (S7, D-018).
//!
//! Cohesive Seam (timer + format + init) with its Tier-1 secrets gate tests;
//! the writer itself lives in `domain::failure::scrub_line` (pure, shared
//! with the `write_failure_log` `append`) and is imported here so that the
//! writers and their tests are not renamed.
//!
//! Two layers on the same filter: the `run-<pid>.log` file in the
//! `state_dir()` (ADR-017) and the `[HH:MM:SS.mmm LEVEL stage]` trail that
//! is painted in the progress screens (V-06/V-09/V-13/V-15/V-16/V-18). The
//! `trail` is emitted by the progress (`adapters/ui_progress`) and painted
//! by the screen layer; the file is written by the file layer. Both layers
//! write with the SAME writer: [`crate::domain::failure::scrub_line`].
//!
//! Where the scrub is done (for `security-auditor`): here, in the
//! `MakeWriter` of each layer — before touching disk or screen — by calling
//! the single writer [`crate::domain::failure::scrub_line`] (the SAME one
//! used by the `application::failure::write_failure_log` `append`). It is
//! stricter than [`crate::domain::failure::redact`]: in addition to explicit
//! secrets it covers ALL occurrences of `hf_` and `sk-` (the chop gate
//! requires `grep -E 'hf_[A-Za-z]|sk-' <log>` = 0, and a `hf_xet` diagnostic
//! or a `flask-3.1` on the child's stderr would break that gate). The panels
//! retain their own editor and short diagnoses.
//!
//! Own UTC timer: `SystemTime` → time of day, without `LocalTime` (avoids
//! the `unsound_local_offset` from the `time` crate) and without date
//! dependencies.
//!
//! Threshold 501-700 justified (CODE_STYLE): a single topic — UTC timer,
//! trail format, writing of the two layers and the wiring of the subscriber.

use std::cell::Cell;
use std::io::{self};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use tracing::{Event, Subscriber};
use tracing_subscriber::filter::EnvFilter;
use tracing_subscriber::fmt::format::{FormatEvent, FormatFields};
use tracing_subscriber::fmt::FmtContext;
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::{fmt, prelude::*};

pub use crate::domain::failure::note_secrets;
use crate::domain::failure::scrub_now;

/// Default level depending on the version, with crate scope
/// (`tepochcalli=…`): `*beta*` ⇒ `debug`, stable ⇒ `warn`. Without scope,
/// the `debug` beta would flood the file and trail with the internal `ureq`
/// events.
#[must_use]
pub fn default_level_name(version: &str) -> &'static str {
    if version.contains("beta") {
        "tepochcalli=debug"
    } else {
        "tepochcalli=warn"
    }
}

/// Effective directive: `TEPOCHCALLI_LOG` beats `RUST_LOG`, and without
/// any commands the default version. Empty ones count as absent. Pure to
/// test precedence without touching the environment.
#[must_use]
pub fn effective_directive(
    tepochcalli_log: Option<&str>,
    rust_log: Option<&str>,
    version: &str,
) -> String {
    fn present(value: Option<&str>) -> Option<&str> {
        value.map(str::trim).filter(|v| !v.is_empty())
    }
    let present = present;
    present(tepochcalli_log)
        .or(present(rust_log))
        .map(str::to_string)
        .unwrap_or_else(|| default_level_name(version).to_string())
}

/// Subscriber filter: a poorly written directive falls to the default WITH
/// scope, never to a `warn` of all crates (which would open `ureq`/`tokio` in
/// the log). `EnvFilter` preserves the directive as is, so the fallback is
/// observable with `.to_string()` before `try_init`.
fn env_filter(directive: &str) -> EnvFilter {
    EnvFilter::try_new(directive)
        .unwrap_or_else(|_| EnvFilter::new(default_level_name(env!("CARGO_PKG_VERSION"))))
}

/// `HH:MM:SS.mmm` in UTC (the timer of the two layers).
#[must_use]
pub fn format_utc_hms_millis(unix_secs: u64, subsec_millis: u32) -> String {
    let (hours, minutes, seconds, millis) =
        crate::domain::clock::hms_millis(unix_secs, subsec_millis);
    format!("{hours:02}:{minutes:02}:{seconds:02}.{millis:03}")
}

/// Running stage (`I`/`U`/`C`/`D`/`R`): Set by `run_stages` from the
/// `ProgressSpec` and read by the trail formatter. No stage, `—`. It
/// is shared process state, not per thread: the child readers emit the
/// trail from their own threads and with `thread_local` they came out
/// as `[INFO —]` even though the operation had a fixed stage
/// (beta.12).
static TRAIL_STAGE: Mutex<Option<String>> = Mutex::new(None);

/// Sets the trail stage for the entire process.
pub fn set_stage(stage: Option<&str>) {
    if let Ok(mut cell) = TRAIL_STAGE.lock() {
        *cell = stage.map(str::to_string);
    }
}

/// Current stage label for the trail (`—` without stage).
#[must_use]
pub fn stage_tag() -> String {
    TRAIL_STAGE
        .lock()
        .ok()
        .and_then(|cell| cell.clone())
        .unwrap_or_else(|| "—".to_string())
}

/// Save that restores the previous stage upon exit (stages not nested
/// today, but the save leaves the restore by construction).
pub struct StageGuard(Option<String>);

/// Sets the stage and returns the guard that restores the
/// previous one.
#[must_use]
pub fn stage_guard(stage: Option<&str>) -> StageGuard {
    let previous = TRAIL_STAGE.lock().ok().and_then(|cell| cell.clone());
    set_stage(stage);
    StageGuard(previous)
}

impl Drop for StageGuard {
    fn drop(&mut self) {
        set_stage(self.0.as_deref());
    }
}

/// Trail format: `[HH:MM:SS.mmm LEVEL stage] message` (a single `message`
/// field, which `DefaultFields` already paints without a prefix). It is
/// used by BOTH layers (file and screen): the file is also labeled by
/// stage and with its own UTC timer, without `LocalTime`.
#[derive(Debug)]
pub struct TrailFormat;

impl<S, N> FormatEvent<S, N> for TrailFormat
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(
        &self,
        ctx: &FmtContext<'_, S, N>,
        mut writer: tracing_subscriber::fmt::format::Writer<'_>,
        event: &Event<'_>,
    ) -> std::fmt::Result {
        let (secs, millis) = crate::domain::clock::unix_now();
        write!(
            writer,
            "[{} {} {}] ",
            format_utc_hms_millis(secs, millis),
            event.metadata().level(),
            stage_tag()
        )?;
        ctx.field_format().format_fields(writer.by_ref(), event)?;
        writeln!(writer)
    }
}

/// `true` when this run initialized the subscriber (even though the
/// global was already set by another call): the senders thus decide if
/// the event will reach the file+trail or should paint directly.
static LOGGING_ACTIVE: AtomicBool = AtomicBool::new(false);

/// `true` if `init_logging` ran this process successfully.
#[must_use]
pub fn logging_active() -> bool {
    LOGGING_ACTIVE.load(Ordering::SeqCst)
}

thread_local! {
    /// Within the trail dispatch (the screen layer is already painting
    /// this line): the senders paint directly instead of re-transmitting.
    static IN_DISPATCH: Cell<bool> = const { Cell::new(false) };
}

/// `true` inside the `Write` of the screen layer.
#[must_use]
pub fn in_trail_dispatch() -> bool {
    IN_DISPATCH.with(Cell::get)
}

struct DispatchGuard;

fn dispatch_guard() -> DispatchGuard {
    IN_DISPATCH.with(|cell| cell.set(true));
    DispatchGuard
}

impl Drop for DispatchGuard {
    fn drop(&mut self) {
        IN_DISPATCH.with(|cell| cell.set(false));
    }
}

/// Unique security frontier of the trail and the file: write the line with
/// the secrets written down at this moment. The snapshot is cached by
/// `domain::failure` per thread (generation): no lock or clone per line.
fn redact_line(text: &str) -> String {
    scrub_now(text)
}

/// Drains `buf` from every COMPLETE line and the redacted delivery without
/// the trailing `\n` (each sender decides their terminator). It is used by
/// both layers (file and screen): the drain loop and the compose live in one
/// place.
fn drain_lines<F>(buf: &mut Vec<u8>, mut emit: F) -> io::Result<()>
where
    F: FnMut(&str) -> io::Result<()>,
{
    while let Some(end) = buf.iter().position(|b| *b == b'\n') {
        let line: Vec<u8> = buf.drain(..=end).collect();
        let text = String::from_utf8_lossy(&line);
        emit(&redact_line(text.trim_end_matches('\n')))?;
    }
    Ok(())
}

/// `Write` that composes each line before delivering it to the
/// inside.
pub struct ScrubWriter<W> {
    inner: W,
    buf: Vec<u8>,
}

impl<W: io::Write> ScrubWriter<W> {
    fn push(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.buf.extend_from_slice(bytes);
        let inner = &mut self.inner;
        drain_lines(&mut self.buf, |line| {
            inner.write_all(line.as_bytes())?;
            inner.write_all(b"\n")
        })
    }

    fn flush_line(&mut self) -> io::Result<()> {
        if self.buf.is_empty() {
            return Ok(());
        }
        let line = std::mem::take(&mut self.buf);
        let clean = redact_line(&String::from_utf8_lossy(&line));
        self.inner.write_all(clean.as_bytes())
    }
}

impl<W: io::Write> io::Write for ScrubWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.push(buf)?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.flush_line()?;
        self.inner.flush()
    }
}

/// `MakeWriter` that wraps another writer with makeup.
#[derive(Clone, Debug)]
pub struct ScrubMakeWriter<M> {
    inner: M,
}

impl<M> ScrubMakeWriter<M> {
    /// Envelop the inner writer with the editor.
    #[must_use]
    pub fn new(inner: M) -> Self {
        Self { inner }
    }
}

impl<'a, M> tracing_subscriber::fmt::MakeWriter<'a> for ScrubMakeWriter<M>
where
    M: tracing_subscriber::fmt::MakeWriter<'a>,
{
    type Writer = ScrubWriter<M::Writer>;

    fn make_writer(&'a self) -> Self::Writer {
        ScrubWriter {
            inner: self.inner.make_writer(),
            buf: Vec::new(),
        }
    }
}

/// Trail destination on screen: live output if there is an active bar,
/// stderr if not. It does not emit events (called the layer, which
/// already comes from an event): no recursion possible.
#[derive(Clone, Copy, Debug, Default)]
pub struct TrailMakeWriter;

pub struct TrailWriter {
    buf: Vec<u8>,
}

impl io::Write for TrailWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.buf.extend_from_slice(buf);
        drain_lines(&mut self.buf, |line| {
            let _dispatch = dispatch_guard();
            // S2: The file layer already saved the entire line; The
            // trail screen sees it truncated to MAX_LOG_COLS.
            let line = crate::ports::ui::screen_line(line);
            match crate::ports::ui::current_live_output() {
                Some(live) => live.log(&line),
                None => eprintln!("{line}"),
            }
            Ok(())
        })?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if self.buf.is_empty() {
            return Ok(());
        }
        let line = std::mem::take(&mut self.buf);
        let clean = redact_line(&String::from_utf8_lossy(&line));
        let clean = crate::ports::ui::screen_line(&clean);
        let _dispatch = dispatch_guard();
        match crate::ports::ui::current_live_output() {
            Some(live) => live.log(&clean),
            None => eprintln!("{clean}"),
        }
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for TrailMakeWriter {
    type Writer = TrailWriter;

    fn make_writer(&'a self) -> Self::Writer {
        TrailWriter { buf: Vec::new() }
    }
}

/// Emits a trail event (INFO level): the file layer saves it and the screen
/// layer paints it as `[HH:MM:SS.mmm INFO stage] message`. Without
/// subscriber initialized it is a no-op.
pub fn trail_event(message: &str) {
    tracing::info!("{message}");
}

/// Emits a trail event at WARN level: the default `tepochcalli=warn` filter
/// on stable still shows it in the file + screen. Without subscriber, no-op.
pub fn warn_event(message: &str) {
    tracing::warn!("{message}");
}

/// Log save: retaining it maintains the `WorkerGuard` (flush on exit).
/// `None` only if the state dir could not be opened; if the global was
/// already set it is reused (the new guard retains its own flush).
pub struct LoggingGuard {
    _guard: tracing_appender::non_blocking::WorkerGuard,
}

/// Initialize the log by levels: `run-<pid>.log` file in the `state_dir`
/// and trail on the screen, with `TEPOCHCALLI_LOG` > `RUST_LOG` > version
/// default.
///
/// Half-way idempotent: the second `try_init` does not step on
/// the global.
#[must_use]
pub fn init_logging() -> Option<LoggingGuard> {
    init_logging_in(&crate::application::failure::state_dir())
}

/// Same as [`init_logging`] based explicitly (tests: does not touch the
/// current state dir). The name is still `run-<pid>.log` (S7).
#[must_use]
pub fn init_logging_in(base: &std::path::Path) -> Option<LoggingGuard> {
    let dir = base.to_path_buf();
    crate::application::failure::ensure_private_dir(&dir).ok()?;
    let path = crate::application::failure::run_log_path_in(&dir, std::process::id());
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .ok()?;
    let (file_writer, guard) = tracing_appender::non_blocking(file);
    let directive = effective_directive(
        std::env::var("TEPOCHCALLI_LOG").ok().as_deref(),
        std::env::var("RUST_LOG").ok().as_deref(),
        env!("CARGO_PKG_VERSION"),
    );
    let filter = env_filter(&directive);
    let file_layer = fmt::layer()
        .with_writer(ScrubMakeWriter::new(file_writer))
        .with_ansi(false)
        .with_target(false)
        .event_format(TrailFormat);
    let trail_layer = fmt::layer()
        .with_writer(TrailMakeWriter)
        .with_ansi(false)
        .with_target(false)
        .event_format(TrailFormat);
    tracing_subscriber::registry()
        .with(filter)
        .with(file_layer)
        .with(trail_layer)
        .try_init()
        .ok();
    LOGGING_ACTIVE.store(true, Ordering::SeqCst);
    Some(LoggingGuard { _guard: guard })
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::domain::failure::{scrub_line, REDACTED};

    /// The trail stage is process state (F4): tests pinning it
    /// are serialized among themselves so as not to step on each other in parallel.
    static STAGE_TEST_LOCK: Mutex<()> = Mutex::new(());

    /// The gate requires zero occurrences in the file: the writer covers EVERYTHING
    /// `hf_`/`sk-`, including short diagnostics (`hf_xet`) and words with
    /// the infix (`disk-space`, `flask-3.1`) the panel redactor lets
    /// through on purpose.
    #[test]
    fn el_escritor_tapa_todo_hf_y_sk_para_el_gate_del_grep() {
        let dirty = "hf_xet: auth failed with hf_aBcDeF1234567890XyZ and sk-live-key plus disk-space flask-3.1";
        let clean = scrub_line(dirty, &[]);
        assert!(!clean.contains("hf_"), "resto hf_: {clean}");
        assert!(!clean.contains("sk-"), "resto sk-: {clean}");
        assert_eq!(clean.matches(REDACTED).count(), 5, "{clean}");
        assert!(clean.contains("auth failed with"), "{clean}");
    }

    #[test]
    fn el_escritor_aplica_los_secretos_explicitos_ademas_del_patron() {
        let secret = "mi-clave-sin-prefijo-123";
        let clean = scrub_line(&format!("key={secret} ok"), &[secret]);
        assert!(!clean.contains(secret), "{clean}");
        assert_eq!(clean, "key=[redacted] ok");
        assert_eq!(scrub_line("hf_", &[]), REDACTED, "bare prefix too");
        assert_eq!(
            scrub_line("nada que tapar", &[]),
            "nada que tapar",
            "clean text intact"
        );
    }

    /// S7 M-1: a prefix-less key noted with `note_secrets` never reaches
    /// the destination even in a partial line (no `\n`, via `flush`).
    #[test]
    fn la_clave_anotada_sin_prefijo_no_llega_al_destino_ni_en_parcial() {
        use tracing_subscriber::fmt::MakeWriter as _;
        let secret = "m1-clave-viva-sin-prefijo-7q2x";
        note_secrets(&[secret]);
        let maker = ScrubMakeWriter::new(TestSink::default);
        let mut writer = maker.make_writer();
        use io::Write as _;
        writer
            .write_all(format!("api {secret} fin").as_bytes())
            .expect("partial with no newline");
        writer.flush().expect("flush dumps the partial");
        let text = writer.inner.text.lock().expect("text").clone();
        assert!(!text.contains(secret), "leaked key: {text}");
        assert!(text.contains(REDACTED), "{text}");
    }

    /// S7 M-2: `TrailWriter::flush` dumps the redacted partial instead of
    /// discarding it (replica of `ScrubWriter::flush_line`).
    #[test]
    fn el_flush_del_trail_vuelca_la_parcial_redactada() {
        use std::sync::Arc;
        use std::time::Duration;

        use crate::ports::LiveOutput;

        #[derive(Default)]
        struct Capture {
            lines: Mutex<Vec<String>>,
        }

        impl LiveOutput for Capture {
            fn log(&self, line: &str) {
                self.lines.lock().expect("lines").push(line.to_string());
            }
            fn progress(&self, _line: &str) {}
            fn stage(&self, _label: Option<&str>) {}
            fn milestone(&self, _label: &str, _elapsed: Duration) {}
        }

        let secret = "m2-parcial-sin-prefijo-9k4w";
        note_secrets(&[secret]);
        let sink = Arc::new(Capture::default());
        crate::ports::ui::set_live_output(Some(Arc::clone(&sink) as Arc<dyn LiveOutput>));
        let mut writer = TrailWriter { buf: Vec::new() };
        use io::Write as _;
        writer
            .write_all(format!("corte {secret}").as_bytes())
            .expect("partial with no newline");
        writer.flush().expect("flush");
        crate::ports::ui::set_live_output(None);
        assert!(writer.buf.is_empty(), "nothing pending after the flush");
        let lines = sink.lines.lock().expect("lines").clone();
        assert_eq!(lines.len(), 1, "a single dumped line: {lines:?}");
        assert!(!lines[0].contains(secret), "clave filtrada: {lines:?}");
        assert!(lines[0].contains(REDACTED), "{lines:?}");
    }

    /// Beta ⇒ `tepochcalli=debug`, estable ⇒ `tepochcalli=warn` (criterio S7,
    /// with scope so as not to flood with `ureq`).
    #[test]
    fn el_default_de_nivel_sale_de_la_version() {
        assert_eq!(default_level_name("0.1.0-beta.10"), "tepochcalli=debug");
        assert_eq!(default_level_name("1.4-beta.2"), "tepochcalli=debug");
        assert_eq!(default_level_name("0.1.0"), "tepochcalli=warn");
        assert_eq!(default_level_name("1.0.0"), "tepochcalli=warn");
    }

    /// `TEPOCHCALLI_LOG` > `RUST_LOG` > default; empty = absent.
    #[test]
    fn la_precedencia_es_tepochcalli_sobre_rust_sobre_default() {
        assert_eq!(
            effective_directive(Some("info"), Some("trace"), "0.1.0-beta.1"),
            "info"
        );
        assert_eq!(
            effective_directive(None, Some("trace"), "0.1.0-beta.1"),
            "trace"
        );
        assert_eq!(
            effective_directive(None, None, "0.1.0-beta.1"),
            "tepochcalli=debug"
        );
        assert_eq!(effective_directive(None, None, "0.1.0"), "tepochcalli=warn");
        assert_eq!(
            effective_directive(Some("  "), Some("debug"), "0.1.0"),
            "debug",
            "empty counts as absent"
        );
        assert_eq!(
            effective_directive(Some(" warn "), None, "0.1.0-beta.1"),
            "warn",
            "se recorta"
        );
    }

    /// An invalid directive (e.g. a nonexistent level) cannot open
    /// `warn` of all crates: the fallback is the default WITH scope, the
    /// same as with no variables.
    #[test]
    fn una_directiva_invalida_cae_al_default_con_scope() {
        let invalid = "tepochcalli=no-es-un-nivel";
        assert!(
            EnvFilter::try_new(invalid).is_err(),
            "the test's directive must be invalid"
        );
        let default = EnvFilter::new(default_level_name(env!("CARGO_PKG_VERSION")));
        assert_eq!(env_filter(invalid).to_string(), default.to_string());
        assert_ne!(
            default.to_string(),
            EnvFilter::new("warn").to_string(),
            "the fallback preserves the `tepochcalli=…` scope"
        );
    }

    /// UTC midnight, an hour with millis and day wrap-around (pure).
    #[test]
    fn el_timer_utc_formatea_hh_mm_ss_mmm_sin_zona() {
        assert_eq!(format_utc_hms_millis(0, 0), "00:00:00.000");
        assert_eq!(format_utc_hms_millis(45_296, 789), "12:34:56.789");
        assert_eq!(format_utc_hms_millis(86_400 + 1, 7), "00:00:01.007");
    }

    /// With no pinned stage the trail labels `—`; the guard restores.
    #[test]
    fn la_etapa_del_trail_es_compartida_y_se_restaura() {
        let _lock = STAGE_TEST_LOCK.lock().expect("serializar etapa");
        assert_eq!(stage_tag(), "—");
        set_stage(Some("U"));
        assert_eq!(stage_tag(), "U");
        {
            let _guard = stage_guard(Some("C"));
            assert_eq!(stage_tag(), "C");
        }
        assert_eq!(stage_tag(), "U", "the guard restores the previous one");
        set_stage(None);
        assert_eq!(stage_tag(), "—");
    }

    /// F4 (beta.13): the child's readers emit the trail from their threads;
    /// with the shared stage they read the same label `run_stages` pinned
    /// on the main thread (before: `[INFO —]` always).
    #[test]
    fn la_etapa_fijada_en_main_se_lee_desde_otro_hilo() {
        let _lock = STAGE_TEST_LOCK.lock().expect("serializar etapa");
        set_stage(Some("C"));
        let seen = std::thread::spawn(stage_tag).join().expect("hilo lector");
        set_stage(None);
        assert_eq!(seen, "C", "the reader thread sees the operation's stage");
    }

    /// The `MakeWriter` redactor covers in the `Write` (via file).
    #[test]
    fn el_make_writer_redactor_tapa_en_cada_linea() {
        use tracing_subscriber::fmt::MakeWriter as _;
        let maker = ScrubMakeWriter::new(TestSink::default);
        let mut writer = maker.make_writer();
        use io::Write as _;
        writeln!(writer, "ok hf_secreto123").expect("line with a token");
        writeln!(writer, "limpia").expect("clean line");
        writer.flush().expect("flush");
        let text = writer.inner.text.lock().expect("text").clone();
        assert!(!text.contains("hf_"), "{text}");
        assert!(text.contains("limpia"), "{text}");
    }

    /// S7 end-to-end in process: `run_stages` pins the spec's stage,
    /// startup travels to the file with `[HH:MM:SS.mmm INFO I]` and the guard
    /// restores it upon exit.
    #[test]
    fn run_stages_etiqueta_el_trail_con_la_etapa_del_spec() {
        let _lock = STAGE_TEST_LOCK.lock().expect("serializar etapa");
        use crate::ports::{Progress, ProgressSpec};
        use std::time::Duration;

        // The filter comes from the environment: pin `info` explicitly so the
        // startup event does not depend on an inherited `RUST_LOG` from the
        // runner nor on the version default (beta ⇒ debug, stable ⇒ warn).
        let saved_tepochcalli = std::env::var("TEPOCHCALLI_LOG").ok();
        let saved_rust = std::env::var("RUST_LOG").ok();
        std::env::set_var("TEPOCHCALLI_LOG", "tepochcalli=info");
        std::env::remove_var("RUST_LOG");

        let dir = tempfile::tempdir().expect("log base");
        let _guard = init_logging_in(dir.path()).expect("init in tempdir");
        // Other tests of the process do not create `ActiveOutput`: the global does not
        // change their behaviour (they paint directly or use fakes).
        let spec = ProgressSpec {
            title: "etapa I".to_string(),
            steps: 1,
            eta: Option::<Duration>::None,
            stage: Some("I"),
            header: None,
            banner: "",
        };
        let cancel = crate::domain::CancelToken::new();
        crate::adapters::ui_progress::run_stages(&spec, &cancel, &mut |progress: &Progress| {
            progress.advance();
        });
        assert_eq!(stage_tag(), "—", "no stage remains upon exit");

        // The `WorkerGuard` flushes when dropped: without `drop` reading from
        // the background thread would be a race.
        drop(_guard);

        if let Some(value) = saved_tepochcalli {
            std::env::set_var("TEPOCHCALLI_LOG", value);
        } else {
            std::env::remove_var("TEPOCHCALLI_LOG");
        }
        if let Some(value) = saved_rust {
            std::env::set_var("RUST_LOG", value);
        }

        let entries: Vec<_> = std::fs::read_dir(dir.path())
            .expect("leer base")
            .flatten()
            .collect();
        assert_eq!(entries.len(), 1, "a single run-<pid>.log: {entries:?}");
        let name = entries[0].file_name().to_string_lossy().into_owned();
        assert!(
            name.starts_with("run-") && name.ends_with(".log"),
            "run-<pid>.log name, got: {name}"
        );
        // Single path: `init_logging_in` opens exactly `run_log_path_in`.
        let expected = crate::application::failure::run_log_path_in(dir.path(), std::process::id());
        assert_eq!(
            entries[0].path(),
            expected,
            "init_logging_in must open run_log_path_in"
        );
        let body = std::fs::read_to_string(entries[0].path()).expect("log legible");
        assert!(
            body.contains("INFO I] started: etapa I"),
            "startup labelled with the stage: {body}"
        );
    }

    #[derive(Default)]
    struct TestSink {
        text: std::sync::Mutex<String>,
    }

    impl io::Write for TestSink {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.text
                .lock()
                .expect("text")
                .push_str(&String::from_utf8_lossy(buf));
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
}
