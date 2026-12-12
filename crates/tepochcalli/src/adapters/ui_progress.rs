//! Progreso honesto: los hitos salen de `Progress::done()` (acotado), el
//! cronómetro del reloj y la ETA de la estimación que declara el llamador.
//! `indicatif` solo se construye en la rama TTY; sin TTY se imprimen las mismas
//! líneas como texto plano, sin ANSI ni spinner.
//!
//! API verificada en indicatif 0.18.6: `ProgressBar`, `ProgressStyle::with_template`,
//! `enable_steady_tick`, `set_position`/`set_message` y `abandon_with_message` —
//! https://docs.rs/indicatif/0.18.6/indicatif/ y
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

/// La barra muestra el hito y el mensaje; `{msg}` lleva la línea compartida
/// con el modo texto. Sin `{percent}`: el avance es real, no una estimación.
const TEMPLATE: &str = "{spinner} {wide_bar} {msg}";
const POLL_INTERVAL: Duration = Duration::from_millis(200);
const TICK_INTERVAL: Duration = Duration::from_millis(100);

/// Línea banner de verbo de la guía (`▏▎▍▌▋▊▉… {verbo} …▊▋▌▍▎▏`):
/// se pinta una vez con la cabecera de la operación, sobre la barra.
#[must_use]
pub fn banner_line(verb: &str) -> String {
    format!("▏▎▍▌▋▊▉▉▉▉▉▉▉▉ {verb} ▉▉▉▉▉▉▉▉▉▊▋▌▍▎▏")
}

/// Cabecera de la pantalla de hitos, igual en TTY y en texto plano: la
/// Screen de operación completa del spec (marco, teclas, intro, scopes,
/// aviso, logs) más la línea banner, que queda SOBRE la barra durante
/// todo el trabajo y se repinta tras las gates.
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

/// Línea de estado compartida: hitos reales, cronómetro y ETA declarada.
/// `ETA 00:12` es el TOTAL que el llamador declaró en `spec.eta`, no el tiempo
/// restante calculado por la librería. Sin declaración, `ETA —`: nunca un
/// porcentaje ni una cifra inventada.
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
    // Exigimos ambas: indicatif dibuja en stderr, pero los prompts comparten
    // el TTY con stdout; si uno está redirigido, la sesión no es interactiva.
    // `NO_COLOR` no entra aquí: desactiva color, no la barra de progreso.
    // `is_dumb` (TERM ausente o `dumb`, p. ej. GitHub Actions) TAMBIÉN:
    // indicatif esconde el target (`ProgressDrawTarget::term()`), así que el
    // camino TTY no pintaría NADA — ni barra ni líneas; en dumb la sesión
    // sigue siendo interactiva (clears y prompts), así que va al texto
    // plano, que sí se lee.
    std::io::stdout().is_terminal()
        && std::io::stderr().is_terminal()
        && !dialoguer::console::is_dumb()
}

/// Envuelve `work` con la barra (TTY) o con líneas de texto (sin TTY).
/// El token no se toca: sigue siendo el único disparador de cancelación.
/// Fija la etapa del trail (S7) y emite la línea de arranque; al salir la
/// restaura. Los hitos y el stderr no-tqdm viajan al trail como eventos
/// (archivo + pantalla); el tqdm sigue siendo solo mensaje vivo.
pub fn run_stages(spec: &ProgressSpec, cancel: &CancelToken, work: &mut dyn FnMut(&Progress)) {
    let _ = cancel;
    // V-06/V-09/V-13/V-15/V-16: la vista de operación entra limpia, sin el
    // log de la pantalla anterior (decisión del dueño 2026-12-03).
    crate::adapters::ui_screen::clear_screen();
    // Cabecera persistente incluida: se pinta UNA vez, antes de crear la
    // barra. Las gates V-19/V-20 la repintan tras limpiar su pantalla
    // (F9): por eso la salida viva conserva su texto.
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
    // El guard retira la salida viva también si el trabajo entra en pánico.
    let _live = LiveGuard;
    crate::adapters::logging::trail_event(&format!("started: {}", spec.title));
    work(&progress);
    drop(watcher);
}

/// Retira la salida viva al salir de `run_stages` (también con pánico).
struct LiveGuard;

impl Drop for LiveGuard {
    fn drop(&mut self) {
        set_live_output(None);
    }
}

/// Salida viva de la pantalla: convierte el stderr del hijo en mensaje de la
/// barra (tqdm) o en líneas de log, y cierra los sub-hitos con su tiempo.
struct ActiveOutput {
    progress: Progress,
    bar: Option<ProgressBar>,
    /// Sin TTY el dibujante imprime cada cambio: una línea tqdm por segundo
    /// basta para ver el avance sin inundar el pipe.
    last_progress: Mutex<Option<Instant>>,
    /// Pausa compartida con el watcher (F3): mientras dura una suspensión
    /// (prompt o gate), el hilo observador no toca la barra.
    paused: Arc<AtomicBool>,
    /// Anidamiento de suspensiones: una gate sostiene la suya sobre el
    /// `with_suspended` del `select`; solo la externa reanuda.
    suspend_depth: AtomicUsize,
    /// Cabecera de la operación, para repintarla tras limpiar una gate.
    header: String,
    /// Spec y arranque de la pantalla: al reanudar se compone el mensaje
    /// vigente antes del `tick()` — sin esto, el tick redibuja el mensaje
    /// interno que la barra tenía al suspenderse (contador y sufijo
    /// obsoletos, p. ej. el «Fetching» de C2 tras la gate V-20).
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

    /// Fallback sin subscriber (o dentro del dispatch del trail): pinta
    /// directo, redactado para que un `hf_` no llegue literal.
    fn paint(&self, line: &str) {
        let clean = scrub_now(line);
        match &self.bar {
            // `println` no rompe el redibujado de la barra (pinta encima).
            Some(bar) => bar.println(&clean),
            None => eprintln!("{clean}"),
        }
    }
}

impl LiveOutput for ActiveOutput {
    /// Línea de log (stderr que no es tqdm): al trail (archivo + pantalla
    /// con `[HH:MM:SS.mmm LEVEL etapa]`); sin subscriber, o dentro del
    /// dispatch del trail, se pinta directa para no perderla ni recursar.
    fn log(&self, line: &str) {
        use crate::adapters::logging::{in_trail_dispatch, logging_active, trail_event};
        if logging_active() && !in_trail_dispatch() {
            trail_event(line);
            return;
        }
        self.paint(line);
    }

    /// S2: la línea completa viaja al trail (el archivo la guarda entera y
    /// la capa de pantalla la trunca al pintarla); sin subscriber, la
    /// pantalla ve directamente la copia truncada.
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
        // tqdm también puede arrastrar un `hf_`: la barra pasa por el mismo
        // redactor que `log`/`milestone` antes de mostrarla. La línea viva
        // viaja CRUDA a `set_live`; el dibujante la ANEXA como sufijo
        // `· {live}` al mensaje compuesto (etapa · contador · reloj · ETA),
        // nunca la pone en su lugar.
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

    /// Pausa/redibuja la barra alrededor de un prompt o una gate: target
    /// oculto y watcher en pausa mientras `dialoguer` dibuja sobre el
    /// MISMO stderr. Anidable (F9): la gate sostiene su suspensión sobre
    /// el `select`, así que solo al salir la más externa se repinta.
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
            return; // aún sostiene una suspensión externa (gate)
        }
        self.paused.store(false, Ordering::Release);
        if let Some(bar) = &self.bar {
            bar.set_draw_target(ProgressDrawTarget::stderr());
            // Mensaje vigente ANTES del tick: el interno de la barra es
            // el de cuando se suspendió (sin esto reaparece obsoleto).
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

    /// Repinta la cabecera de la operación (con barra TTY) sobre la
    /// pantalla recién limpiada por una gate; sin sesión interactiva no
    /// hay clear que compensar y la cabecera sigue donde se pintó al
    /// entrar. El predicado es el del clear, NO la barra: con `TERM`
    /// `dumb` hay clear (TTY real) pero texto plano sin barra.
    fn repaint_header(&self) {
        if crate::ports::clears_on_screen() {
            eprintln!("{}", scrub_now(&self.header));
        }
    }

    /// Panel dentro de la operación: suspende la barra, pinta el bloque
    /// (sin limpiar la pantalla) y la redibuja debajo. Sin barra, texto plano.
    fn suspended_print(&self, text: &str) {
        let clean = scrub_now(text);
        // Con la suspensión sostenida por una gate (F3/F9) la barra ya
        // está oculta y el watcher en pausa: pintar directo, sin el
        // `bar.suspend` que la redibujaría bajo el panel de la gate.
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
        // Un sub-hito nuevo manda sobre la última línea tqdm del anterior.
        self.progress.set_live(None);
    }

    fn milestone(&self, label: &str, elapsed: Duration) {
        self.progress.set_stage(None);
        self.progress.set_live(None);
        let text = milestone_line(label, elapsed);
        // El hito viaja al trail etiquetado (una sola línea, también en el
        // archivo); sin subscriber, o dentro del dispatch, pinta directa.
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

/// Costura de la carrera final: producción no hace nada; el test bloquea aquí
/// justo tras leer `0/N` para avanzar y señalar `stop` antes de la comprobación.
type CheckpointFn = Arc<dyn Fn() + Send + Sync>;

/// Hilo que observa el contador mientras corre `work`. En TTY mueve la barra;
/// sin TTY escribe solo cuando la línea cambia (hito o segundo transcurrido).
struct Watcher {
    spec: ProgressSpec,
    progress: Progress,
    stop: Arc<AtomicBool>,
    /// Pausa F3: la fija `ActiveOutput::set_suspended` y este hilo la
    /// respeta — con la barra suspendida no hay `set_position`/`set_message`.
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
            // Plantilla literal validada abajo; `default_bar` traería
            // `{percent}`/`{eta}`, prohibidos por el contrato de C3.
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

    /// Cierra el observador y dibuja el estado FINAL, leído después del `join`:
    /// la última lectura del hilo puede ser vieja si `work` avanzó al terminar.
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
                // `abandon_with_message` no fuerza el 100 %: deja la posición
                // real, aunque el trabajo fallara a mitad de camino.
                bar.abandon_with_message(line.clone());
            }
            // Sin barra, la misma línea final va como texto plano.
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
        // F3: suspendida, la barra no se toca (ni posición ni mensaje);
        // el reloj se reanuda solo al leer la línea compuesta al volver.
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

/// Mensaje compuesto de la barra: `[etapa ·] done/steps · elapsed · ETA [· live]`.
/// La línea tqdm del hijo (`live`) se ANEXA como sufijo — nunca sustituye al
/// mensaje: etapa, contador y reloj se leen durante toda la espera.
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
        let _style = ProgressStyle::with_template(TEMPLATE).expect("plantilla de progreso válida");
        assert!(
            !TEMPLATE.contains("{percent"),
            "sin porcentaje inventado: {TEMPLATE}"
        );
        assert!(
            !TEMPLATE.contains("{eta"),
            "sin ETA calculada por la librería: {TEMPLATE}"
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

    /// Sin TTY `progress` cae en `set_live` (cruda, redactada); el dibujante
    /// la ANEXA como sufijo al mensaje compuesto — nunca la pone en su lugar:
    /// etapa, contador y reloj sobreviven a la línea tqdm del hijo.
    #[test]
    fn progress_redacta_el_hf_del_hijo_antes_de_mostrarlo() {
        const TOKEN: &str = "hf_aBcDeF1234567890XyZ";
        let progress = Progress::new(2);
        progress.set_stage(Some("D"));
        let output = output_sin_barra(progress.clone());

        output.progress(&format!("downloading {TOKEN} 43%"));

        let live = progress.live().expect("sin barra la línea va a `set_live`");
        assert_eq!(live, "downloading [redacted] 43%", "cruda y redactada");
        assert!(
            !live.contains(TOKEN) && !live.contains("hf_"),
            "el `hf_` no llega a la barra: {live}"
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
            "el tqdm es sufijo: la etapa no desaparece"
        );
    }

    /// F1/F3 (beta.13): al avanzar el hito de la descarga, su línea tqdm
    /// no se anexa más a la barra compuesta (antes quedaba congelada
    /// durante la etapa siguiente).
    #[test]
    fn la_linea_compuesta_tras_avanzar_ya_no_lleva_el_tqdm_anterior() {
        let progress = Progress::new(3);
        let output = output_sin_barra(progress.clone());
        output.progress("Fetching 20 files: 100% 20/20");
        assert!(
            progress.live().is_some(),
            "con salida viva el tqdm llega a la barra"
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
        assert!(!line.contains("Fetching"), "sin sufijo congelado: {line}");
        assert!(line.contains("1/3"), "el hito avanzado sí se lee: {line}");
    }

    /// La cabecera de operación es una Screen completa del puerto: marco,
    /// teclas de operación, intro con scopes, aviso ESC con versión y
    /// zona de logs — y el banner de verbo va en su propia línea.
    #[test]
    fn operation_screen_lleva_marco_scopes_aviso_y_logs() {
        let warning = crate::ports::esc_rollback_warning("0.1.0-beta.12");
        let text = crate::ports::operation_screen(
            "0.1.0-beta.16",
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
        assert!(!text.contains("== 🟢"), "sin envoltura de panel: {text}");
        assert!(
            banner_line("Updating").starts_with("▏▎▍▌▋▊▉▉▉▉▉▉▉▉ Updating ▉▉▉▉▉▉▉▉▉▊▋▌▍▎▏"),
            "banner literal de la guía"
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
            .expect("el observador leyó 0/2 y se detuvo antes de mirar `stop`");
        progress.advance();
        progress.advance();
        watcher.stop.store(true, Ordering::Release);
        let _ = release_tx.send(());

        let line = watcher.finish();
        assert!(
            line.starts_with("2/2 "),
            "la línea final debe reflejar el trabajo, no la lectura vieja: {line}"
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
