//! Honest Progress: Milestones come from `Progress::done()` (bounded), the
//! clock timer, and the ETA of the estimate declared by the caller. `indicatif`
//! is only built on the TTY branch; Without TTY the same lines are printed as
//! plain text, without ANSI or spinner.
//!
//! API verified in indicatif 0.18.6: `ProgressBar`, `ProgressStyle::with_template`,
//! `enable_steady_tick`, `set_position`/`set_message` and `abandon_with_message` —
//! https://docs.rs/indicatif/0.18.6/indicatif/ and
//! https://docs.rs/indicatif/0.18.6/src/indicatif/progress_bar.rs.html

use std::io::IsTerminal;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use indicatif::{ProgressBar, ProgressDrawTarget, ProgressStyle};

use crate::domain::failure::scrub_now;
use crate::domain::CancelToken;
use crate::ports::{
    milestone_line, normalize_line, set_live_output, LiveOutput, Progress, ProgressSpec,
};

/// The bar shows the milestone and message; `{msg}` carries the line shared
/// with text mode. Without `{percent}`: the progress is real, not an
/// estimate.
const TEMPLATE: &str = "{spinner} {wide_bar} {msg}";
const POLL_INTERVAL: Duration = Duration::from_millis(200);
const TICK_INTERVAL: Duration = Duration::from_millis(100);

/// Guide verb banner line (`▏▎▍▌▋▊▉… {verb} …▊▋▌▍▎▏`): it is painted
/// once with the header of the operation, on the bar.
#[must_use]
pub fn banner_line(verb: &str) -> String {
    format!("▏▎▍▌▋▊▉▉▉▉▉▉▉▉ {verb} ▉▉▉▉▉▉▉▉▉▊▋▌▍▎▏")
}

/// Header of the milestone screen, the same in TTY and in plain text:
/// the complete operation screen of the spec (frame, keys, intro,
/// scopes, warning, logs) plus the banner line, which remains ON the
/// bar throughout the work and is repainted after the gates.
#[must_use]
pub fn stage_header(spec: &ProgressSpec) -> String {
    let mut out = spec.header.clone().unwrap_or_default();
    if !spec.banner.is_empty() {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&banner_line(spec.banner));
    }
    out
}

/// Shared status line: current milestones, stopwatch and declared ETA. `ETA
/// 00:12` is the TOTAL that the caller declared in `spec.eta`, not the
/// remaining time calculated by the library. Without declaration, `ETA —`:
/// never a percentage or a made-up figure.
#[must_use]
pub fn stage_line(spec: &ProgressSpec, done: usize, elapsed: Duration) -> String {
    let done = done.min(spec.steps);
    let eta = spec.eta.map_or_else(|| "—".to_string(), format_clock);
    format!(
        "{done}/{} · elapsed {} · ETA {eta}",
        spec.steps,
        format_clock(elapsed)
    )
}

fn format_clock(value: Duration) -> String {
    let seconds = value.as_secs();
    let hours = seconds / 3600;
    let minutes = (seconds / 60) % 60;
    let rest = seconds % 60;
    if hours == 0 {
        format!("{minutes:02}:{rest:02}")
    } else {
        format!("{hours:02}:{minutes:02}:{rest:02}")
    }
}

fn has_tty() -> bool {
    // We require both: indicatif draws on stderr, but prompts share the TTY
    // with stdout; if one is redirected, the session is not interactive.
    // `NO_COLOR` does not fit here: it disables color, not the progress bar.
    // `is_dumb` (TERM absent or `dumb`, e.g. GitHub Actions) ALSO: indicatif
    // hides the target (`ProgressDrawTarget::term()`), so the TTY path
    // wouldn't paint ANYTHING — neither slash nor lines; In dumb the session
    // is still interactive (clears and prompts), so it goes to plain text,
    // which is read.
    std::io::stdout().is_terminal()
        && std::io::stderr().is_terminal()
        && !dialoguer::console::is_dumb()
}

/// Wraps `work` with the slash (TTY) or with lines of text (non-TTY). The
/// token is not touched: it is still the only cancellation trigger. Sets
/// the trail stage (S7) and outputs the starting line; When he leaves he
/// restores it. Milestone and non-tqdm stderr travel to the trail as
/// events (file + screen); the tqdm is still just a living message.
pub fn run_stages(spec: &ProgressSpec, cancel: &CancelToken, work: &mut dyn FnMut(&Progress)) {
    let _ = cancel;
    // V-06/V-09/V-13/V-15/V-16: the operation view enters clean, without
    // the log of the previous screen (owner decision 2026-12-03).
    crate::adapters::ui_screen::clear_screen();
    // Persistent header included: painted ONCE, before creating the bar.
    // The V-19/V-20 gates repaint it after cleaning their screen (F9):
    // that is why the live output retains its text.
    let header = stage_header(spec);
    if !header.is_empty() {
        eprintln!("{header}");
    }
    let _stage = crate::adapters::logging::stage_guard(spec.stage);
    let progress = Progress::new(spec.steps);
    let watcher = Watcher::start(spec, &progress, has_tty());
    set_live_output(Some(Arc::new(ActiveOutput::new(
        progress.clone(),
        watcher.bar.clone(),
        Arc::clone(&watcher.paused),
        header,
        spec.clone(),
        watcher.started,
    ))));
    // The guard removes the live output also if the job panics.
    let _live = LiveGuard;
    crate::adapters::logging::trail_event(&format!("started: {}", spec.title));
    work(&progress);
    drop(watcher);
}

/// Remove live output when exiting `run_stages` (also with panic).
struct LiveGuard;

impl Drop for LiveGuard {
    fn drop(&mut self) {
        set_live_output(None);
    }
}

/// Live screen output: converts the child stderr into bar message (tqdm) or
/// log lines, and closes the sub-milestones with their time.
struct ActiveOutput {
    progress: Progress,
    bar: Option<ProgressBar>,
    /// Without TTY the artist prints each change: one tqdm line per second
    /// is enough to see the progress without flooding the pipe.
    last_progress: Mutex<Option<Instant>>,
    /// Pause shared with the watcher (F3): while a suspension (prompt or
    /// gate) lasts, the observer thread does not touch the bar.
    paused: Arc<AtomicBool>,
    /// Nesting of suspensions: a gate holds its own on the
    /// `with_suspended` of the `select`; only the external one
    /// resumes.
    suspend_depth: AtomicUsize,
    /// Header of the operation, to repaint it after cleaning a gate.
    header: String,
    /// Spec and screen startup: when resuming, the current message before
    /// the `tick()` is composed — without this, the tick redraws the
    /// internal message that the bar had when it was suspended (obsolete
    /// counter and suffix, e.g. the "Fetching" of C2 after gate V-20).
    spec: ProgressSpec,
    started: Instant,
}

impl ActiveOutput {
    fn new(
        progress: Progress,
        bar: Option<ProgressBar>,
        paused: Arc<AtomicBool>,
        header: String,
        spec: ProgressSpec,
        started: Instant,
    ) -> Self {
        Self {
            progress,
            bar,
            last_progress: Mutex::new(None),
            paused,
            suspend_depth: AtomicUsize::new(0),
            header,
            spec,
            started,
        }
    }

    /// Fallback without subscriber (or within the trail dispatch):
    /// looks direct, written so that an `hf_` does not arrive
    /// literally.
    fn paint(&self, line: &str) {
        let clean = scrub_now(line);
        match &self.bar {
            // `println` does not break the bar redraw (paint over).
            Some(bar) => bar.println(&clean),
            None => eprintln!("{clean}"),
        }
    }
}

impl LiveOutput for ActiveOutput {
    /// Log line (stderr that is not tqdm): to trail (file + screen with
    /// `[HH:MM:SS.mmm LEVEL stage]`); without a subscriber, or within the
    /// trail dispatch, it is painted directly so as not to lose it or
    /// recurse.
    fn log(&self, line: &str) {
        use crate::adapters::logging::{in_trail_dispatch, logging_active, trail_event};
        if logging_active() && !in_trail_dispatch() {
            trail_event(line);
            return;
        }
        self.paint(line);
    }

    /// S2: the complete line travels to the trail (the file saves it in
    /// its entirety and the screen layer truncates it when painting it);
    /// without a subscriber, the screen directly sees the truncated copy.
    fn log_full(&self, full: &str) {
        use crate::adapters::logging::{in_trail_dispatch, logging_active, trail_event};
        if logging_active() && !in_trail_dispatch() {
            trail_event(full);
            return;
        }
        if let Some(screen) = normalize_line(full) {
            self.paint(&screen);
        }
    }

    fn progress(&self, line: &str) {
        // tqdm can also drag a `hf_`: the bar goes through the same editor
        // as `log`/`milestone` before being displayed. The live line
        // travels RAW to `set_live`; the artist ANNEXES it as a suffix `·
        // {live}` to the composite message (stage · counter · clock · ETA),
        // he never puts it in its place.
        let line = scrub_now(line);
        let message = line;
        if self.bar.is_some() {
            self.progress.set_live(Some(message));
            return;
        }
        let Ok(mut last) = self.last_progress.lock() else {
            return;
        };
        if last.is_none_or(|at| at.elapsed() >= Duration::from_secs(1)) {
            *last = Some(Instant::now());
            self.progress.set_live(Some(message));
        }
    }

    /// Pause/redraw the bar around a prompt or gate: target hidden and
    /// watcher paused while `dialoguer` draws on the SAME stderr.
    /// Nestable (F9): the gate holds its suspension on the `select`, so
    /// only when the outermost one exits is it repainted.
    fn set_suspended(&self, suspended: bool) {
        if suspended {
            self.suspend_depth.fetch_add(1, Ordering::AcqRel);
            self.paused.store(true, Ordering::Release);
            if let Some(bar) = &self.bar {
                bar.set_draw_target(ProgressDrawTarget::hidden());
            }
            return;
        }
        let was = self.suspend_depth.load(Ordering::Acquire);
        if was == 0 {
            return;
        }
        if self.suspend_depth.fetch_sub(1, Ordering::AcqRel) > 1 {
            return; // still maintains an external suspension (gate)
        }
        self.paused.store(false, Ordering::Release);
        if let Some(bar) = &self.bar {
            bar.set_draw_target(ProgressDrawTarget::stderr());
            // Current message BEFORE the tick: the internal one of the
            // bar is the one from when it was suspended (without this
            // it reappears obsolete).
            let done = self.progress.done();
            bar.set_position(u64::try_from(done).unwrap_or(u64::MAX));
            bar.set_message(display_line(
                &self.spec,
                &self.progress,
                done,
                self.started.elapsed(),
            ));
            bar.tick();
        }
    }

    /// Repaints the operation header (with TTY bar) on the screen just
    /// cleared by a gate; Without an interactive session there is no
    /// clear to compensate and the header remains where it was painted
    /// when entering. The predicate is that of the clear, NOT the
    /// slash: with `TERM` `dumb` there is clear (real TTY) but plain
    /// text without a slash.
    fn repaint_header(&self) {
        if crate::ports::clears_on_screen() {
            eprintln!("{}", scrub_now(&self.header));
        }
    }

    /// Panel inside operation: suspends the bar, paints the block (without
    /// clearing the screen) and redraws it below. No bar, plain text.
    fn suspended_print(&self, text: &str) {
        let clean = scrub_now(text);
        // With the suspension supported by a gate (F3/F9) the bar is
        // already hidden and the watcher paused: paint directly,
        // without the `bar.suspend` that would redraw it under the
        // gate panel.
        if self.paused.load(Ordering::Acquire) {
            eprintln!("{clean}");
            return;
        }
        match &self.bar {
            Some(bar) => {
                bar.suspend(|| {
                    use std::io::Write as _;
                    let _ = writeln!(std::io::stderr(), "{clean}");
                });
            }
            None => eprintln!("{clean}"),
        }
    }

    fn stage(&self, label: Option<&str>) {
        self.progress.set_stage(label);
        // A new sub-milestone controls the last tqdm line of the previous
        // one.
        self.progress.set_live(None);
    }

    fn milestone(&self, label: &str, elapsed: Duration) {
        self.progress.set_stage(None);
        self.progress.set_live(None);
        let text = milestone_line(label, elapsed);
        // The milestone travels to the tagged trail (single line, also in
        // the file); without subscriber, or within the dispatch, paint
        // directly.
        use crate::adapters::logging::{in_trail_dispatch, logging_active, trail_event};
        if logging_active() && !in_trail_dispatch() {
            trail_event(&text);
            return;
        }
        let clean = scrub_now(&text);
        match &self.bar {
            Some(bar) => bar.println(&clean),
            None => eprintln!("{clean}"),
        }
    }
}

/// End-race stitching: production does nothing; the test blocks here just after
/// reading `0/N` to move forward and signal `stop` before the check.
type CheckpointFn = Arc<dyn Fn() + Send + Sync>;

/// Thread that watches the counter while `work` runs. In TTY it moves the
/// bar; without TTY writes only when the line changes (milestone or elapsed
/// second).
struct Watcher {
    spec: ProgressSpec,
    progress: Progress,
    stop: Arc<AtomicBool>,
    /// Pause F3: Fixed by `ActiveOutput::set_suspended` and this thread
    /// respects it — with the bar suspended there is no
    /// `set_position`/`set_message`.
    paused: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
    bar: Option<ProgressBar>,
    started: Instant,
    finished: bool,
}

impl Watcher {
    fn start(spec: &ProgressSpec, progress: &Progress, tty: bool) -> Self {
        Self::start_with(spec, progress, tty, Arc::new(|| {}))
    }

    fn start_with(
        spec: &ProgressSpec,
        progress: &Progress,
        tty: bool,
        checkpoint: CheckpointFn,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let paused = Arc::new(AtomicBool::new(false));
        let bar = tty.then(|| {
            let bar = ProgressBar::new(spec.steps as u64);
            // Literal template validated below; `default_bar` would
            // bring in `{percent}`/`{eta}`, prohibited by the C3
            // contract.
            let style =
                ProgressStyle::with_template(TEMPLATE).expect("plantilla de progreso válida");
            bar.set_style(style);
            bar.enable_steady_tick(TICK_INTERVAL);
            bar
        });
        let thread_bar = bar.clone();
        let thread_spec = spec.clone();
        let thread_progress = progress.clone();
        let thread_stop = Arc::clone(&stop);
        let thread_paused = Arc::clone(&paused);
        let started = Instant::now();
        let thread_checkpoint = Arc::clone(&checkpoint);
        let handle = thread::spawn(move || {
            watch(
                &thread_spec,
                &thread_progress,
                &thread_stop,
                &thread_paused,
                thread_bar.as_ref(),
                started,
                &thread_checkpoint,
            )
        });
        Self {
            spec: spec.clone(),
            progress: progress.clone(),
            stop,
            paused,
            handle: Some(handle),
            bar,
            started,
            finished: false,
        }
    }

    /// Closes the observer and draws the FINAL state, read after `join`: the
    /// thread's last read may be old if `work` advanced to finish.
    fn finish(&mut self) -> String {
        if self.finished {
            return stage_line(&self.spec, self.progress.done(), self.started.elapsed());
        }
        self.stop.store(true, Ordering::Release);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
        self.finished = true;
        let done = self.progress.done();
        let line = stage_line(&self.spec, done, self.started.elapsed());
        match &self.bar {
            Some(bar) => {
                bar.set_position(u64::try_from(done).unwrap_or(u64::MAX));
                // `abandon_with_message` does not force 100%: it leaves the
                // current position, even if the job failed midway.
                bar.abandon_with_message(line.clone());
            }
            // Without a slash, the same final line goes as plain
            // text.
            None => eprintln!("{line}"),
        }
        line
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        if !self.finished {
            let _ = self.finish();
        }
    }
}

fn watch(
    spec: &ProgressSpec,
    progress: &Progress,
    stop: &AtomicBool,
    paused: &AtomicBool,
    bar: Option<&ProgressBar>,
    started: Instant,
    checkpoint: &CheckpointFn,
) {
    let mut last = String::new();
    loop {
        // F3: suspended, the bar is not touched (neither position nor
        // message); the clock resumes itself by reading the composed
        // line upon return.
        if paused.load(Ordering::Acquire) {
            if stop.load(Ordering::Acquire) {
                break;
            }
            thread::sleep(POLL_INTERVAL);
            continue;
        }
        let done = progress.done();
        if let Some(bar) = bar {
            bar.set_position(u64::try_from(done).unwrap_or(u64::MAX));
        }
        let line = display_line(spec, progress, done, started.elapsed());
        if line != last {
            match bar {
                Some(bar) => bar.set_message(line.clone()),
                None => eprintln!("{line}"),
            }
            last = line;
        }
        checkpoint();
        if stop.load(Ordering::Acquire) {
            break;
        }
        thread::sleep(POLL_INTERVAL);
    }
}

/// Composite bar message: `[stage ·] done/steps · elapsed · ETA [· live]`. The
/// tqdm line of the child (`live`) is APPENDED as a suffix — it never replaces the
/// message: stage, counter, and clock are read throughout the wait.
fn display_line(
    spec: &ProgressSpec,
    progress: &Progress,
    done: usize,
    elapsed: Duration,
) -> String {
    let base = stage_line(spec, done, elapsed);
    let base = match progress.stage() {
        Some(stage) => format!("{stage} · {base}"),
        None => base,
    };
    match progress.live() {
        Some(live) => format!("{base} · {live}"),
        None => base,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn sin_eta_la_linea_no_lleva_porcentaje() {
        let spec = ProgressSpec {
            title: "t".to_string(),
            steps: 4,
            eta: None,
            stage: None,
            header: None,
            banner: "",
        };
        let line = stage_line(&spec, 2, Duration::from_secs(65));
        assert_eq!(line, "2/4 · elapsed 01:05 · ETA —");
    }

    #[test]
    fn progress_la_plantilla_parsea_y_no_tiene_percent_ni_eta() {
        let _style = ProgressStyle::with_template(TEMPLATE).expect("valid progress template");
        assert!(
            !TEMPLATE.contains("{percent"),
            "no invented percentage: {TEMPLATE}"
        );
        assert!(
            !TEMPLATE.contains("{eta"),
            "no library-computed ETA: {TEMPLATE}"
        );
    }

    fn output_sin_barra(progress: Progress) -> ActiveOutput {
        ActiveOutput::new(
            progress,
            None,
            Arc::new(AtomicBool::new(false)),
            String::new(),
            ProgressSpec {
                title: "t".to_string(),
                steps: 2,
                eta: None,
                stage: None,
                header: None,
                banner: "",
            },
            Instant::now(),
        )
    }

    /// With no TTY `progress` falls to `set_live` (raw, redacted); the drawer
    /// APPENDS it as a suffix to the composed message — it never puts it in its place:
    /// stage, counter and clock survive the child's tqdm line.
    #[test]
    fn progress_redacta_el_hf_del_hijo_antes_de_mostrarlo() {
        const TOKEN: &str = "hf_aBcDeF1234567890XyZ";
        let progress = Progress::new(2);
        progress.set_stage(Some("D"));
        let output = output_sin_barra(progress.clone());

        output.progress(&format!("downloading {TOKEN} 43%"));

        let live = progress
            .live()
            .expect("with no bar the line goes to `set_live`");
        assert_eq!(live, "downloading [redacted] 43%", "raw and redacted");
        assert!(
            !live.contains(TOKEN) && !live.contains("hf_"),
            "the `hf_` never reaches the bar: {live}"
        );
        let spec = ProgressSpec {
            title: "t".to_string(),
            steps: 2,
            eta: None,
            stage: Some("D"),
            header: None,
            banner: "",
        };
        let line = display_line(&spec, &progress, 1, Duration::from_secs(65));
        assert_eq!(
            line, "D · 1/2 · elapsed 01:05 · ETA — · downloading [redacted] 43%",
            "tqdm is a suffix: the stage does not disappear"
        );
    }

    /// F1/F3 (beta.13): upon advancing the download milestone, its tqdm line
    /// is no longer appended to the composed bar (before it froze
    /// during the next stage).
    #[test]
    fn la_linea_compuesta_tras_avanzar_ya_no_lleva_el_tqdm_anterior() {
        let progress = Progress::new(3);
        let output = output_sin_barra(progress.clone());
        output.progress("Fetching 20 files: 100% 20/20");
        assert!(
            progress.live().is_some(),
            "with live output tqdm reaches the bar"
        );
        progress.advance();
        let spec = ProgressSpec {
            title: "t".to_string(),
            steps: 3,
            eta: None,
            stage: Some("C"),
            header: None,
            banner: "",
        };
        let line = display_line(&spec, &progress, progress.done(), Duration::from_secs(65));
        assert!(!line.contains("Fetching"), "no frozen suffix: {line}");
        assert!(
            line.contains("1/3"),
            "the advanced milestone is indeed read: {line}"
        );
    }

    /// The operation header is a complete Screen of the port: frame,
    /// operation keys, intro with scopes, ESC notice with version and
    /// logs zone — and the verb banner goes on its own line.
    #[test]
    fn operation_screen_lleva_marco_scopes_aviso_y_logs() {
        let warning = crate::ports::esc_rollback_warning("0.1.0-beta.12");
        let text = crate::ports::operation_screen(
            "0.1.0-beta.22",
            Some("0.1.0-beta.12"),
            "not configured",
            "/vault",
            "🟢 Update 🟢",
            "The following files/directories will be replaced and updated:",
            &[".opencode/", ".tepochcalli/"],
            &warning,
        )
        .render();
        assert!(text.contains("⎡ 🟢 Update 🟢 ⎦"), "{text}");
        assert!(text.contains(crate::ports::KEYS_OPERATION), "{text}");
        assert!(
            text.contains(
                "📂 /vault -> The following files/directories will be replaced and updated:"
            ),
            "{text}"
        );
        assert!(text.contains("  - .opencode/\n"), "{text}");
        assert!(text.contains(&warning), "{text}");
        assert!(text.contains("version 0.1.0-beta.12"), "{text}");
        assert!(!text.contains("Logs del instalador"), "{text}");
        assert!(!text.contains("== 🟢"), "no panel wrapper: {text}");
        assert!(
            banner_line("Updating").starts_with("▏▎▍▌▋▊▉▉▉▉▉▉▉▉ Updating ▉▉▉▉▉▉▉▉▉▊▋▌▍▎▏"),
            "guide's literal banner"
        );
    }

    #[test]
    fn progress_la_linea_final_no_queda_en_cero_si_el_trabajo_avanza_antes_de_comprobar_stop() {
        let spec = ProgressSpec {
            title: "t".to_string(),
            steps: 2,
            eta: None,
            stage: None,
            header: None,
            banner: "",
        };
        let progress = Progress::new(spec.steps);
        let (paused_tx, paused_rx) = mpsc::channel::<()>();
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let paused_tx = Arc::new(paused_tx);
        let release_rx = Arc::new(std::sync::Mutex::new(release_rx));
        let checkpoint: CheckpointFn = Arc::new(move || {
            let _ = paused_tx.send(());
            if let Ok(guard) = release_rx.lock() {
                let _ = guard.recv();
            }
        });

        let mut watcher = Watcher::start_with(&spec, &progress, false, checkpoint);
        paused_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("the observer read 0/2 and stopped before looking at `stop`");
        progress.advance();
        progress.advance();
        watcher.stop.store(true, Ordering::Release);
        let _ = release_tx.send(());

        let line = watcher.finish();
        assert!(
            line.starts_with("2/2 "),
            "the final line must reflect the work, not the old reading: {line}"
        );
    }

    #[test]
    fn el_reloj_aciota_las_horas() {
        let spec = ProgressSpec {
            title: "t".to_string(),
            steps: 1,
            eta: Some(Duration::from_secs(3_661)),
            stage: None,
            header: None,
            banner: "",
        };
        let line = stage_line(&spec, 9, Duration::from_secs(3_660));
        assert_eq!(line, "1/1 · elapsed 01:01:00 · ETA 01:01:01");
    }
}
