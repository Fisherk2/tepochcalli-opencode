//! `Ui`: the five interactions the installer needs (`TtyUi` with `dialoguer`
//! prompts, `HeadlessUi` scripted, and the `ScriptedUi`/`TapUi` fakes in tests).
//!
//! Threshold 701-1000 justified with warning (CODE_STYLE): the port ships the
//! pure screen/progress/log formatting shared by `application` and `adapters`
//! together with its unit tests; splitting it would scatter the shared
//! constants and the `LiveOutput`/progress thread-locals. Going below 700
//! requires extracting the progress/log helpers into their own port module
//! (no rush).

use std::cell::RefCell;
use std::io::{IsTerminal, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::domain::{
    installed_state, CancelToken, InstalledState, MenuAction, MenuSpec, WizardError,
};

/// Everything the H5 menu renders, resolved by the caller: the pure spec, the
/// header facts and the target vault path (painted once, in the bottom strip).
/// `embedder` arrives as a ready label — this port never reads the vault.
#[derive(Debug, Clone, Copy)]
pub struct MenuView<'a> {
    /// Buttons and state message (pure domain matrix).
    pub spec: &'a MenuSpec,
    /// Version this binary manages.
    pub wizard: &'a str,
    /// Canonical installed version (`None` = no runtime yet).
    pub installed: Option<&'a str>,
    /// Embedder state, already worded (`external (API key)`/…).
    pub embedder: &'a str,
    /// Resolved vault path, already rendered as text by the caller.
    pub vault: &'a str,
}

/// Separator under the header (frameless views only: the menu).
pub const SEPARATOR: &str = "────────────────────────────────────";
/// Help for screens with selector.
pub const KEYS_MENU: &str = "↑/↓/Tab = move · Enter = select · Esc = exit";
/// Operation Views Help: There are no rows to choose from.
pub const KEYS_OPERATION: &str = "↑/↓/Tab = move · Esc = exit";
/// Footer: repository link (R-017).
pub const REPO_FOOTER: &str = "⭐ https://github.com/Fisherk2/tepochcalli-opencode";
/// Footer: contact email (R-017).
pub const CONTACT_FOOTER: &str = "✉️ dev@fisherk2.com";

/// Owner's decorative pasting frame. The main menu does not have it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decoration {
    /// Main menu: ASCII separator only.
    None,
    /// `⎡ … ⎦ ◢◤…` of V-05…V-16 and V-18.
    Angles,
    /// `🮙🮘 … 📋 Summary 📋 …` of V-17.
    Summary,
}

impl Decoration {
    /// Decorative line with the title of the screen, if it has
    /// one.
    #[must_use]
    pub fn line(self, title: &str) -> Option<String> {
        match self {
            Self::None => None,
            Self::Angles => Some(format!("◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ {title} ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤")),
            Self::Summary => Some(format!(
                "🮙🮘🮙🮘🮙🮙🮘🮙🮘🮙🮙🮘🮙🮘🮙🮙🮘🮙🮘🮙 📋 {title} 📋 \
                 🮙🮘🮙🮘🮙🮘🮙🮘🮙🮙🮘🮙🮘🮙🮙🮘🮙🮘🮙"
            )),
        }
    }
}

/// Common header: wizard version, installed version (only from
/// `.tepochcalli/pyproject.toml`, resolved by the caller) and embedder.
#[must_use]
pub fn header_line(wizard: &str, installed: Option<&str>, embedder: &str) -> String {
    let installed = match installed {
        Some(version) => format!("Installed version {version}"),
        None => "not installed".to_string(),
    };
    format!("Tepochcalli {wizard} · {installed} · embedder: {embedder}")
}

/// Menu status notice, with icon and snapshot copy.
#[must_use]
pub fn menu_status(view: &MenuView<'_>) -> String {
    match installed_state(view.installed, view.wizard) {
        InstalledState::NotInstalled => {
            let notice = view.spec.notice.unwrap_or("directory ready to install");
            let mut chars = notice.chars();
            match chars.next() {
                Some(first) => format!("✅ {}{}", first.to_uppercase(), chars.as_str()),
                None => "✅".to_string(),
            }
        }
        InstalledState::UpToDate => format!(
            "✔️ The directory already has the latest installed version {}",
            view.installed.unwrap_or_default()
        ),
        InstalledState::Outdated => {
            format!("🔃 Directory ready to update to {}", view.wizard)
        }
        InstalledState::Ahead => "❌ You have a newer version than this installer \
             provides; make sure to run uvx --refresh tepochcalli or \
             uvx tepochcalli@latest"
            .to_string(),
    }
}

/// S3c wording of an unusable GPU probe (tool present, no usable output);
/// shared by the hardware block and [`cuda_unavailable_note`].
const GPU_PROBE_FAILED: &str =
    "GPU probe failed (nvidia-smi/rocm-smi present but no usable output)";

/// `- VRAM:` line when no GPU was probed (S3c: a failed probe is never
/// rendered as "no GPU detected").
fn no_gpu_vram_line(facts: &crate::ports::HostFacts) -> String {
    if facts.gpu_probe_outcome == crate::ports::GpuProbeOutcome::Failed {
        format!("- VRAM: {GPU_PROBE_FAILED}")
    } else {
        "- VRAM: no GPU detected".to_string()
    }
}

/// Host Hardware (`💻 Hardware available:` from V-07/V-10/V-14): Figures
/// measured by `HostProbe`, never estimates as promises (D8.1). ADR-028:
/// a line `- VRAM:` per GPU detected (with its `(cc X.Y)` on NVIDIA or
/// `({gfx})` on AMD when known); no GPU, the history line `no GPU
/// detected`.
#[must_use]
pub fn hardware_lines(facts: &crate::ports::HostFacts) -> Vec<String> {
    use crate::ports::GpuVendor;

    let mut lines = vec![format!(
        "- RAM: {}",
        facts.ram_total_gb.map_or_else(
            || "unknown".to_string(),
            |gb| format!("{gb:.1} GiB (measured)")
        )
    )];
    if facts.gpus.is_empty() {
        lines.push(no_gpu_vram_line(facts));
    }
    for gpu in &facts.gpus {
        let detail = match gpu.vendor {
            GpuVendor::Nvidia => gpu
                .compute_capability
                .map(|(major, minor)| format!("{} (cc {major}.{minor}) (measured)", gpu.name)),
            GpuVendor::Amd => gpu
                .gfx_arch
                .as_deref()
                .map(|gfx| format!("{} ({gfx}) (measured)", gpu.name)),
        };
        lines.push(format!(
            "- VRAM: {}",
            detail.unwrap_or_else(|| format!("{} (measured)", gpu.name))
        ));
    }
    lines.push(format!(
        "- CPU: {} (host architecture)",
        std::env::consts::ARCH
    ));
    lines
}

/// S3c annotation (ADR-020/023 Amendment 2026-12-29): a persisted `cuda*`
/// device no probed GPU can back is annotated unavailable — display only,
/// the persisted config is never rewritten and other modes stay choosable.
/// `None` when the device is not `cuda*` or a GPU backs it: NVIDIA via
/// CUDA, AMD via ROCm (ADR-028 persists `device = "cuda"`). A failed probe
/// is reported as such, never as "no NVIDIA GPU detected".
#[must_use]
pub fn cuda_unavailable_note(device: &str, facts: &crate::ports::HostFacts) -> Option<String> {
    use crate::ports::{GpuProbeOutcome, GpuVendor};
    if !device.starts_with("cuda")
        || facts.gpu_for(GpuVendor::Nvidia).is_some()
        || facts.gpu_for(GpuVendor::Amd).is_some()
    {
        return None;
    }
    let reason = if facts.gpus.is_empty() && facts.gpu_probe_outcome == GpuProbeOutcome::Failed {
        GPU_PROBE_FAILED
    } else {
        "no NVIDIA GPU detected"
    };
    Some(format!("{device} unavailable: {reason}"))
}

/// The same lines as [`hardware_lines`], one per line.
#[must_use]
pub fn hardware_block(facts: &crate::ports::HostFacts) -> String {
    let mut block = String::new();
    for line in hardware_lines(facts) {
        block.push_str(&line);
        block.push('\n');
    }
    block
}

/// V-01…V-04: the menu with the complete common block and the reasons for rows
/// locked in the body; `Select` from `dialoguer` paints the active rows.
#[must_use]
pub fn menu_screen(view: &MenuView<'_>, body: String) -> Screen {
    // Menu header without model: the long guide notice (the other
    // screens keep the short `not configured` detail).
    let embedder = if view.embedder == "not configured" {
        "⚠️ Not configured, select Change Embedder to set up a model for RAG embeddings".to_string()
    } else {
        view.embedder.to_string()
    };
    Screen {
        title: "Main menu".to_string(),
        wizard: view.wizard.to_string(),
        installed: view.installed.map(str::to_string),
        embedder,
        vault: view.vault.to_string(),
        keys: Some(KEYS_MENU),
        intro: None,
        notice: Some(menu_status(view)),
        decoration: Decoration::None,
        footer: true,
        body,
    }
}

/// A V-* screen already resolved (no I/O): the caller brings the facts and
/// the body; the render composes in the order of the guide — header · frame
/// (if there is one; without a frame the separator goes) · keys · `📂 vault
/// [-> intro]` · notice · body · footer if applicable. It lives on the port
/// (pure data) so that `application` will build it regardless of
/// `adapters/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screen {
    /// Title that goes in the decorative frame (`❔ Confirmation ❔`,
    /// etc.).
    pub title: String,
    /// Wizard version.
    pub wizard: String,
    /// Installed version, read only from
    /// `.tepochcalli/pyproject.toml`.
    pub installed: Option<String>,
    /// State of the embedder, already written by the
    /// caller.
    pub embedder: String,
    /// Vault (absolute) path, already resolved by the caller.
    pub vault: String,
    /// Help keys for this screen; `None` = no key line (V-18).
    pub keys: Option<&'static str>,
    /// Enter after `📂 {vault} -> ` when the template brings it on that
    /// line.
    pub intro: Option<String>,
    /// Status notice (backup, rollback...).
    pub notice: Option<String>,
    /// Marco decorativo.
    pub decoration: Decoration,
    /// Contact footer: present in menu and selection/summary screens;
    /// absent in operations and V-18, such as guidance.
    pub footer: bool,
    /// Own content of the screen.
    pub body: String,
}

impl Screen {
    /// Full screen text, ready for `Ui::screen_panel`.
    #[must_use]
    pub fn render(&self) -> String {
        let mut out = String::new();
        out.push_str(&header_line(
            &self.wizard,
            self.installed.as_deref(),
            &self.embedder,
        ));
        out.push_str("\n\n");
        match self.decoration.line(&self.title) {
            Some(frame) => {
                out.push_str(&frame);
                out.push_str("\n\n");
            }
            None => {
                out.push_str(SEPARATOR);
                out.push_str("\n\n");
            }
        }
        if let Some(keys) = self.keys {
            out.push_str(keys);
            out.push_str("\n\n");
        }
        out.push_str("📂 ");
        out.push_str(&self.vault);
        if let Some(intro) = &self.intro {
            out.push_str(" -> ");
            out.push_str(intro);
        }
        out.push('\n');
        if let Some(notice) = &self.notice {
            out.push_str(notice);
            out.push('\n');
        }
        out.push('\n');
        out.push_str(self.body.trim_end());
        if self.footer {
            out.push_str("\n\n");
            out.push_str(REPO_FOOTER);
            out.push('\n');
            out.push_str(CONTACT_FOOTER);
        }
        out
    }
}

/// Cancellation notice of the operation views (V-06/V-09/V-13/V-15/V-16) with
/// the current installed version (or that of the wizard if there is no
/// installation yet).
#[must_use]
pub fn esc_rollback_warning(version: &str) -> String {
    format!(
        "⚠️ If you cancel with ESC, the installer enters rollback mode \
         and discards all changes made; version {version} and your documents \
         will be restored to their original state."
    )
}

/// Operation screen (V-06/V-09/V-13/V-15/V-16): common block without foot,
/// frame with the operation emoji, operation keys, enter per operation,
/// scopes as initial body, ESC notice and log area. The bar (`run_stages`)
/// goes below; the verb banner is added by the spec.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn operation_screen(
    wizard: &str,
    installed: Option<&str>,
    embedder: &str,
    vault: &str,
    title: &str,
    intro: &str,
    scopes: &[&str],
    warning: &str,
) -> Screen {
    let mut body = String::new();
    for scope in scopes {
        body.push_str(&format!("  - {scope}\n"));
    }
    body.push_str(&format!("\n{warning}"));
    Screen {
        title: title.to_string(),
        wizard: wizard.to_string(),
        installed: installed.map(str::to_string),
        embedder: embedder.to_string(),
        vault: vault.to_string(),
        keys: Some(KEYS_OPERATION),
        intro: Some(intro.to_string()),
        notice: None,
        decoration: Decoration::Angles,
        footer: false,
        body,
    }
}

/// V-18 screen (rollback): no keys or foot (like the guide), restore
/// intro, measured list and body corruption warning.
#[must_use]
pub fn rollback_screen(
    wizard: &str,
    installed: Option<&str>,
    embedder: &str,
    vault: &str,
    restored: &[String],
) -> Screen {
    let mut body = String::new();
    if restored.is_empty() {
        body.push_str("  - (nothing to restore)\n");
    } else {
        for path in restored {
            body.push_str(&format!("  - {path}\n"));
        }
    }
    body.push_str("\n⚠️ In case of corruption, restore the vault from your backup.");
    Screen {
        title: "⚠️ Rollback ⚠️".to_string(),
        wizard: wizard.to_string(),
        installed: installed.map(str::to_string),
        embedder: embedder.to_string(),
        vault: vault.to_string(),
        keys: None,
        intro: Some(
            "The following files/directories will be restored to their original version:"
                .to_string(),
        ),
        notice: None,
        decoration: Decoration::Angles,
        footer: false,
        body,
    }
}

/// Stages declared by the caller for an operation with current progress.
/// `eta` is only populated with a declared estimate: `None` ⇒ `ETA —`.
/// `stage` is the log trail label (S7): `I`/`U`/`C`/`D`/`R` depending on
/// the operation; the formatter reads it from the thread running
/// `run_stages`.
#[derive(Debug, Clone)]
pub struct ProgressSpec {
    /// Screen title.
    pub title: String,
    /// Number of milestones; the bar advances from 0 to
    /// `steps`.
    pub steps: usize,
    /// Estimate declared by the caller (never calculated by the UI).
    pub eta: Option<Duration>,
    /// Stage label for the trail (`I` install, `U` update, `C` change, `D`
    /// delete, `R` remove); `None` ⇒ the trail marks `—`.
    pub stage: Option<&'static str>,
    /// Persistent operation view header: the full text of an operation
    /// [`Screen`] (`operation_screen(...).render()`), printed ONCE on the
    /// bar when entering `run_stages` and repainted after gates V-19/V-20.
    /// `None` ⇒ no screen header.
    pub header: Option<String>,
    /// Verb of the operation for the banner line above the bar
    /// (`Updating`, `Downloading`, …); empty ⇒ no banner.
    pub banner: &'static str,
}

/// Pure clear predicate (F5): a V-* transition clears the previous
/// screen only in an interactive session. Requires stdout AND stderr TTY
/// because the `dialoguer` prompts write to stdout and the `clear` to
/// stderr: if one is redirected, the session is not interactive.
/// `NO_COLOR` DOES NOT enter: it sets the color of the panels, not the
/// deletion (beta.13).
fn clears_on(stdout_tty: bool, stderr_tty: bool) -> bool {
    stdout_tty && stderr_tty
}

/// `true` if [`clear_screen`] will clear the screen (the same
/// interactive session as the F5 predicate). It is also used by the
/// header to know if there is a clear to compensate after a gate: in
/// pipe it is not repainted.
#[must_use]
pub fn clears_on_screen() -> bool {
    clears_on(
        std::io::stdout().is_terminal(),
        std::io::stderr().is_terminal(),
    )
}

/// Clears the previous screen BEFORE painting the next one. It is `clear` on
/// the same terminal—not alternate-screen—and no-op in pipes, where the output
/// is still plain, parseable text. It lives on the port so that `application`
/// can request it regardless of `adapters/` (gates V-19/V-20).
pub fn clear_screen() {
    if clears_on_screen() {
        let mut stderr = std::io::stderr().lock();
        // CSI H (home) + 2J (screen) + 3J (scrollback): no accumulated log.
        let _ = stderr.write_all(b"\x1b[H\x1b[2J\x1b[3J");
        let _ = stderr.flush();
    }
}

/// Milestone counter that reads the progress bar (without screen or keys).
/// `advance()` is the only counter mutator; the UI just reads (`SeqCst`) and
/// bounds to the total. `live`/`stage` are written by the child's live output
/// ([`LiveOutput`]) and read by the artist. Cancellation does not live here:
/// SIGINT is translated by the composition root to the token.
#[derive(Debug, Clone)]
pub struct Progress {
    done: Arc<AtomicUsize>,
    total: usize,
    /// Last child tqdm line (bytes/%); `None` ⇒ the landmark is drawn.
    live: Arc<Mutex<Option<String>>>,
    /// Sub-milestone in progress (`Installing packages`, …); `None` ⇒
    /// without name.
    stage: Arc<Mutex<Option<String>>>,
}

impl Progress {
    /// Counter at zero for `total`
    /// milestones.
    #[must_use]
    pub fn new(total: usize) -> Self {
        Self {
            done: Arc::new(AtomicUsize::new(0)),
            total,
            live: Arc::new(Mutex::new(None)),
            stage: Arc::new(Mutex::new(None)),
        }
    }

    /// Fix or clear the live tqdm line.
    pub fn set_live(&self, message: Option<String>) {
        if let Ok(mut live) = self.live.lock() {
            *live = message;
        }
    }

    /// Live tqdm line, if any.
    #[must_use]
    pub fn live(&self) -> Option<String> {
        self.live.lock().ok().and_then(|live| live.clone())
    }

    /// Sets or clears the name of the current sub-milestone. A new stage
    /// commands the tqdm line of the previous one (same semantics as
    /// `LiveOutput::stage`): without this, the live suffix was frozen after
    /// changing the milestone (beta.12: "Fetching 100%" after C2).
    pub fn set_stage(&self, label: Option<&str>) {
        if let Ok(mut stage) = self.stage.lock() {
            *stage = label.map(ToString::to_string);
        }
        self.set_live(None);
    }

    /// Sub-milestone in progress, if
    /// any.
    #[must_use]
    pub fn stage(&self) -> Option<String> {
        self.stage.lock().ok().and_then(|stage| stage.clone())
    }

    /// Marks a completed milestone; the bound to the total occurs on
    /// writing, in the only mutator (the `min` of [`Progress::done`] follows
    /// as a defense). Moving forward closes the milestone: your tqdm line
    /// stops attaching to the bar.
    pub fn advance(&self) {
        let _ = self
            .done
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |v| {
                Some((v + 1).min(self.total))
            });
        self.set_live(None);
    }

    /// Milestones completed, never more than declared.
    #[must_use]
    pub fn done(&self) -> usize {
        self.done.load(Ordering::SeqCst).min(self.total)
    }
}

/// Maximum visible columns of a child log line.
pub const MAX_LOG_COLS: usize = 100;

/// Active progress screen live output. It is installed by `run_stages` on the
/// job thread; each child reader receives a copy of `Arc` at startup, so the
/// stderr (tqdm included) arrives while the process is running.
pub trait LiveOutput: Send + Sync {
    /// Log line (non-tqdm stderr): printed above the bar.
    fn log(&self, line: &str);
    /// Child log line COMPLETE (without truncating): the file saves it in
    /// its entirety and the screen sees it truncated to [`MAX_LOG_COLS`].
    /// The default delivers only the screen copy (the fakes do not
    /// distinguish layers).
    fn log_full(&self, full: &str) {
        if let Some(screen) = normalize_line(full) {
            self.log(&screen);
        }
    }
    /// tqdm line: APPENDED to the status message as a suffix `· {live}`
    /// (never replaces it: the stage and counter are always read).
    fn progress(&self, line: &str);
    /// Suspends the redrawing of the bar (target hidden and watcher
    /// paused) while an interactive prompt occupies the terminal; on
    /// resume, redraw on top. Calls can be nested (a gate holds
    /// suspension above its `select`): only the outermost one resumes.
    /// Default: no-op (fakes and barless outputs do not draw anything to
    /// suspend).
    fn set_suspended(&self, _suspended: bool) {}
    /// Repaints the operation header after cleaning a gate (V-19/V-20): the
    /// screen returns to header + bar, without remains of the gate. Default:
    /// no-op (without a bar there is no header to repaint).
    fn repaint_header(&self) {}
    /// Paints an entire block (panel) WITHOUT clearing the screen while the
    /// bar is active: the text remains on the scrollback and the bar is
    /// redrawn below. Default: redacted stderr, bareback.
    fn suspended_print(&self, text: &str) {
        eprintln!("{}", crate::domain::failure::scrub_now(text));
    }
    /// Sub-milestone in progress: the bar shows it until it is
    /// completed.
    fn stage(&self, label: Option<&str>);
    /// Sub-milestone completed: `✔ label (Ns)` above the bar.
    fn milestone(&self, label: &str, elapsed: Duration);
}

thread_local! {
    static LIVE_OUTPUT: RefCell<Option<Arc<dyn LiveOutput>>> = const { RefCell::new(None) };
}

/// Publish (or remove) the screen's live output to this thread.
pub fn set_live_output(output: Option<Arc<dyn LiveOutput>>) {
    LIVE_OUTPUT.with(|cell| *cell.borrow_mut() = output);
}

/// Copy of active live output; `None` with no progress screen.
#[must_use]
pub fn current_live_output() -> Option<Arc<dyn LiveOutput>> {
    LIVE_OUTPUT.with(|cell| cell.borrow().clone())
}

/// Single text of a completed sub-milestone (same in TTY and
/// without TTY).
#[must_use]
pub fn milestone_line(label: &str, elapsed: Duration) -> String {
    format!("✔ {label} ({:.1}s)", elapsed.as_secs_f64())
}

/// Closes a sub-milestone in the live output; without a screen, it goes as
/// plain text.
pub fn emit_milestone(label: &str, elapsed: Duration) {
    match current_live_output() {
        Some(live) => live.milestone(label, elapsed),
        None => eprintln!(
            "{}",
            crate::domain::failure::scrub_now(&milestone_line(label, elapsed))
        ),
    }
}

/// Publish a log line of the caller through the live exit (above the
/// barrier, via trail); without a screen, it goes as plain written text.
/// It is designed so that no `writeln!(stderr)` of the operation layers
/// fights with the redrawing of indicatif on the same stderr.
pub fn emit_log(line: &str) {
    match current_live_output() {
        Some(live) => live.log(line),
        None => eprintln!("{}", crate::domain::failure::scrub_now(line)),
    }
}

/// Publishes a progress line of a work in process (delete batches): live
/// bar message with live output, plain text without TTY.
pub fn emit_progress(line: &str) {
    match current_live_output() {
        Some(live) => live.progress(line),
        None => eprintln!("{}", crate::domain::failure::scrub_now(line)),
    }
}

/// Runs a work sub-milestone IN PROGRESS (no child to watch): the bar displays
/// `label` as it runs and, if it finishes well, closes with `✔ label (Ns)` and
/// advances one milestone. A failure or cancellation does not take it for
/// granted.
pub fn run_stage<T>(
    progress: &Progress,
    label: &str,
    work: impl FnOnce() -> Result<T, WizardError>,
) -> Result<T, WizardError> {
    progress.set_stage(Some(label));
    let started = Instant::now();
    let outcome = work();
    progress.set_stage(None);
    if outcome.is_ok() {
        emit_milestone(label, started.elapsed());
        progress.advance();
    }
    outcome
}

/// COMPLETE line for the file: removes ANSI and border spaces, without
/// truncating (S2: the log saves the entire line of the child). `None` if
/// empty.
#[must_use]
pub fn full_line(raw: &str) -> Option<String> {
    let text = strip_ansi(raw);
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Truncates to `cols` columns with trailing `…` if left over (the screen
/// break).
#[must_use]
pub fn truncate_to_cols(text: &str, cols: usize) -> String {
    let mut chars = text.chars();
    let mut out: String = chars.by_ref().take(cols).collect();
    if chars.next().is_some() {
        out.pop();
        out.push('…');
    }
    out
}

/// Normalizes a stderr line for the DISPLAY: the full one from
/// [`full_line`] truncated to [`MAX_LOG_COLS`]. `None` ⇒ nothing to
/// show.
#[must_use]
pub fn normalize_line(raw: &str) -> Option<String> {
    full_line(raw).map(|full| truncate_to_cols(&full, MAX_LOG_COLS))
}

/// Screenshot of an already formatted trail line (`[HH:MM:SS.mmm LEVEL
/// stage] message`): keeps the prefix and truncates only the message to
/// [`MAX_LOG_COLS`]; the file receives the entire line for its own layer.
/// Without a recognizable prefix, it truncates the entire line.
#[must_use]
pub fn screen_line(formatted: &str) -> String {
    match formatted.find("] ") {
        Some(at) => {
            let (prefix, message) = formatted.split_at(at + 2);
            format!("{prefix}{}", truncate_to_cols(message, MAX_LOG_COLS))
        }
        None => truncate_to_cols(formatted, MAX_LOG_COLS),
    }
}

/// `true` if the line looks like a tqdm bar (takes `%` and
/// `n/total`).
#[must_use]
pub fn is_progress_line(line: &str) -> bool {
    line.contains('%') && line.contains('/')
}

/// Elimina secuencias CSI (`ESC [ … letra`); un `ESC` suelto desaparece.
fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '\u{1b}' {
            out.push(ch);
            continue;
        }
        if chars.peek() == Some(&'[') {
            chars.next();
            for last in chars.by_ref() {
                if ('@'..='~').contains(&last) {
                    break;
                }
            }
        }
    }
    out
}

thread_local! {
    /// Active bar in this thread: code nested under `run_stages`
    /// (unload gate, uninstall scopes) marks milestones without
    /// changing signatures; Without an active bar everything is no-op.
    static ACTIVE_PROGRESS: RefCell<Option<Progress>> = const { RefCell::new(None) };
}

/// Publish the counter for the milestones in progress
/// screen.
pub fn set_active_progress(progress: Option<&Progress>) {
    ACTIVE_PROGRESS.with(|cell| *cell.borrow_mut() = progress.cloned());
}

/// Sets (or clears) the nomenclature of the current stage in the active
/// bar (`I2 Downloading embedding model…`); no bar, no-op. It is read by
/// the draftsman at each repainting: the stage is seen throughout the
/// ENTIRE job.
pub fn set_active_stage_label(label: Option<&str>) {
    ACTIVE_PROGRESS.with(|cell| {
        if let Some(progress) = cell.borrow().as_ref() {
            progress.set_stage(label);
        }
    });
}

/// Marks a milestone on the active bar; no bar, no-op.
pub fn advance_active_stage() {
    ACTIVE_PROGRESS.with(|cell| {
        if let Some(progress) = cell.borrow().as_ref() {
            progress.advance();
        }
    });
}

/// `true` while there is a milestone screen on this thread.
#[must_use]
pub fn has_active_progress() -> bool {
    ACTIVE_PROGRESS.with(|cell| cell.borrow().is_some())
}

/// `Ui::select` sentinel: no row is offered as preselected (ADR-020 §4.1).
/// The interactive adapter does not set `.default()` in that case; The
/// fakes capture it to verify the contract.
pub const NO_DEFAULT: usize = usize::MAX;

/// Installer dialogue. `panel` only renders (errors surface via `Result`
/// returns), and every answer method fails with a typed error instead of
/// guessing when input is missing.
pub trait Ui {
    /// Single-choice menu; `default_index` is the preselected row, or
    /// [`NO_DEFAULT`] when the caller offers no preselection. Returns
    /// the chosen index into `options`.
    fn select(
        &self,
        prompt: &str,
        options: &[&str],
        default_index: usize,
    ) -> Result<usize, WizardError>;
    /// Free-text answer; `default` is used when the user enters nothing.
    fn input(&self, prompt: &str, default: Option<&str>) -> Result<String, WizardError>;
    /// Secret answer (api_key/HF_TOKEN): never echoed back on a terminal
    /// (L2-7). Headless rotates the same queue as `input` (scripted).
    fn input_secret(&self, prompt: &str) -> Result<String, WizardError>;
    /// Informational/error block (failure UX panel in T15).
    fn panel(&self, title: &str, body: &str);
    /// An already rendered [`Screen`] (common block included): it is
    /// painted as is, **without** the `== {title} ==` wrapper of
    /// `panel`. Default: delegates to `panel` with empty title (the
    /// adapters recognize it and do not prefix any frame).
    fn screen_panel(&self, text: &str) {
        self.panel("", text);
    }
    /// H5 menu over the caller-resolved [`MenuView`]. Returns the chosen
    /// action; a button disabled in the spec is never returned (typed abort
    /// instead).
    fn menu(&self, view: &MenuView<'_>) -> Result<MenuAction, WizardError>;
    /// R-offline-2: run `work` with the composition root shared token.
    /// There is no Cancel button or keys: SIGINT (single trigger) is
    /// translated by root to `cancel.cancel()`; the UI does not decide the
    /// outcome. Default (no TTY): `work()` inline, no screen.
    fn run_cancellable(&self, title: &str, cancel: &CancelToken, work: &mut dyn FnMut()) {
        let _ = (title, cancel);
        work();
    }
    /// Milestone Progress: The UI draws the bar and spinner while `work`
    /// progresses [`Progress`]. Default (no TTY): `work` online, no screen or
    /// writing — same as `run_cancellable`.
    fn run_stages(
        &self,
        spec: &ProgressSpec,
        cancel: &CancelToken,
        work: &mut dyn FnMut(&Progress),
    ) {
        let _ = (spec, cancel);
        let progress = Progress::new(spec.steps);
        work(&progress);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normaliza_separa_ansi_y_descarta_vacias() {
        assert_eq!(normalize_line("  \r"), None, "an empty one is not shown");
        assert_eq!(
            normalize_line("\u{1b}[32mok\u{1b}[0m"),
            Some("ok".to_string()),
            "no ANSI and no edge spaces"
        );
        assert_eq!(
            normalize_line("  descargando 43% 1/2  "),
            Some("descargando 43% 1/2".to_string())
        );
    }

    #[test]
    fn normaliza_trunca_a_cien_columnas_con_elipsis() {
        let long = "x".repeat(150);
        let line = normalize_line(&long).expect("a long line is not empty");
        assert_eq!(line.chars().count(), MAX_LOG_COLS);
        assert!(line.ends_with('…'), "the cut is visible: {line}");
        let exact = "y".repeat(MAX_LOG_COLS);
        assert_eq!(normalize_line(&exact), Some(exact), "cien caben enteras");
    }

    /// S2: the full line (file) is not cut; the screen one is.
    #[test]
    fn la_linea_completa_no_se_corta_y_la_de_pantalla_si() {
        let long = "x".repeat(150);
        let full = full_line(&long).expect("non-empty");
        assert_eq!(full.chars().count(), 150, "the file keeps it whole");
        let screen = normalize_line(&long).expect("non-empty");
        assert_eq!(screen.chars().count(), MAX_LOG_COLS);
        assert!(screen.ends_with('…'));
        // screen_line keeps the trail prefix and only cuts the message.
        let formatted = format!("[12:34:56.789 INFO I] {long}");
        let shown = screen_line(&formatted);
        assert!(shown.starts_with("[12:34:56.789 INFO I] "), "{shown}");
        let message = shown.split_once("] ").expect("prefijo").1;
        assert_eq!(message.chars().count(), MAX_LOG_COLS, "{shown}");
        assert!(message.ends_with('…'), "{shown}");
        assert_eq!(
            screen_line("[12:34:56.789 INFO I] ok"),
            "[12:34:56.789 INFO I] ok"
        );
    }

    /// `log_full`'s default delivers the truncated copy to `log`.
    #[test]
    fn log_full_por_defecto_entrega_la_copia_de_pantalla() {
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
        let capture = Capture::default();
        capture.log_full(&"x".repeat(150));
        let lines = capture.lines.lock().expect("lines");
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].chars().count(), MAX_LOG_COLS, "pantalla cortada");
    }

    #[test]
    fn solo_la_linea_con_porcentaje_y_total_es_progreso() {
        assert!(is_progress_line(
            "model.safetensors:  43%|███       | 1.2G/2.9G [00:12<00:20]"
        ));
        assert!(!is_progress_line("descargando org/model: 100 bytes"));
        assert!(!is_progress_line("43% del disco"));
    }

    #[test]
    fn el_sub_hito_lleva_su_tiempo_con_una_decimal() {
        assert_eq!(
            milestone_line("Installing packages", Duration::from_millis(12_340)),
            "✔ Installing packages (12.3s)"
        );
    }

    #[test]
    fn sin_salida_viva_el_sub_hito_no_toca_ninguna_barra() {
        set_live_output(None);
        assert!(current_live_output().is_none());
    }

    /// F1 (beta.13): advancing a milestone or setting a new stage closes the
    /// previous one's tqdm line — without this "Fetching 100%" survived C2
    /// and appended frozen during the gate (owner's symptom).
    #[test]
    fn avanzar_o_cambiar_etapa_limpia_la_linea_viva() {
        let progress = Progress::new(3);
        progress.set_live(Some("Fetching 20 files: 100% 20/20".to_string()));
        progress.advance();
        assert_eq!(progress.live(), None, "advance closes the milestone");

        progress.set_live(Some("Fetching 20 files: 100% 20/20".to_string()));
        progress.set_stage(Some("C3 Writing configuration…"));
        assert_eq!(progress.live(), None, "set_stage rules over the tqdm");
        assert_eq!(
            progress.stage().as_deref(),
            Some("C3 Writing configuration…")
        );

        progress.set_live(Some("Fetching 20 files: 100% 20/20".to_string()));
        progress.set_stage(None);
        assert_eq!(progress.live(), None, "clearing the stage also clears it");
    }

    /// F5 (beta.13): with `NO_COLOR` present, a TTY session does clear —
    /// the pure predicate does not read the environment and colour is gated separately.
    #[test]
    fn el_clear_no_depende_de_no_color() {
        std::env::set_var("NO_COLOR", "1");
        let allowed = clears_on(true, true);
        std::env::remove_var("NO_COLOR");
        assert!(allowed, "TTY+TTY clears even if NO_COLOR exists");
        assert!(
            !clears_on(true, false),
            "with no TTY stderr there is no session"
        );
        assert!(
            !clears_on(false, true),
            "with no TTY stdout there is no session"
        );
        assert!(!clears_on(false, false), "in a pipe it does not clear");
    }
}
