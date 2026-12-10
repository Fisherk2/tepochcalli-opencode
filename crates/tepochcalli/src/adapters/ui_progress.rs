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
use std::sync::atomic::{AtomicBool, Ordering};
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

/// Cabecera de la pantalla de hitos, igual en TTY y en texto plano: el marco
/// de la operación y, si el spec la trae, la cabecera persistente (vault +
/// ficheros + aviso) que queda SOBRE la barra durante todo el trabajo.
#[must_use]
pub fn stage_header(spec: &ProgressSpec) -> String {
    let frame = crate::adapters::ui_screen::frame(&spec.title);
    match &spec.header {
        Some(header) => format!("{frame}\n{header}"),
        None => frame,
    }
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
    std::io::stdout().is_terminal() && std::io::stderr().is_terminal()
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
    // barra; ningún panel posterior limpia la pantalla (suspend).
    eprintln!("{}", stage_header(spec));
    let _stage = crate::adapters::logging::stage_guard(spec.stage);
    let progress = Progress::new(spec.steps);
    let watcher = Watcher::start(spec, &progress, has_tty());
    set_live_output(Some(Arc::new(ActiveOutput::new(
        progress.clone(),
        watcher.bar.clone(),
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
}

impl ActiveOutput {
    fn new(progress: Progress, bar: Option<ProgressBar>) -> Self {
        Self {
            progress,
            bar,
            last_progress: Mutex::new(None),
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

    /// Oculta/redibuja la barra alrededor de un prompt interactivo: target
    /// oculto mientras `dialoguer` dibuja sobre el MISMO stderr; al reanudar,
    /// la barra se repinta en el sitio con su mensaje compuesto intacto.
    fn set_suspended(&self, suspended: bool) {
        if let Some(bar) = &self.bar {
            if suspended {
                bar.set_draw_target(ProgressDrawTarget::hidden());
            } else {
                bar.set_draw_target(ProgressDrawTarget::stderr());
                bar.tick();
            }
        }
    }

    /// Panel dentro de la operación: suspende la barra, pinta el bloque
    /// (sin limpiar la pantalla) y la redibuja debajo. Sin barra, texto plano.
    fn suspended_print(&self, text: &str) {
        let clean = scrub_now(text);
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
        let started = Instant::now();
        let thread_checkpoint = Arc::clone(&checkpoint);
        let handle = thread::spawn(move || {
            watch(
                &thread_spec,
                &thread_progress,
                &thread_stop,
                thread_bar.as_ref(),
                started,
                &thread_checkpoint,
            )
        });
        Self {
            spec: spec.clone(),
            progress: progress.clone(),
            stop,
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
    bar: Option<&ProgressBar>,
    started: Instant,
    checkpoint: &CheckpointFn,
) {
    let mut last = String::new();
    loop {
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

    /// Sin TTY `progress` cae en `set_live` (cruda, redactada); el dibujante
    /// la ANEXA como sufijo al mensaje compuesto — nunca la pone en su lugar:
    /// etapa, contador y reloj sobreviven a la línea tqdm del hijo.
    #[test]
    fn progress_redacta_el_hf_del_hijo_antes_de_mostrarlo() {
        const TOKEN: &str = "hf_aBcDeF1234567890XyZ";
        let progress = Progress::new(2);
        progress.set_stage(Some("D"));
        let output = ActiveOutput::new(progress.clone(), None);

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
        };
        let line = display_line(&spec, &progress, 1, Duration::from_secs(65));
        assert_eq!(
            line, "D · 1/2 · elapsed 01:05 · ETA — · downloading [redacted] 43%",
            "el tqdm es sufijo: la etapa no desaparece"
        );
    }

    /// La cabecera persistente viaja en el spec y el helper la compone igual
    /// para todas las operaciones (vault + lista + aviso + zona de logs).
    #[test]
    fn progress_header_lleva_vault_lista_aviso_y_logs() {
        let text = crate::ports::progress_header(
            "/vault",
            &[".opencode/", ".tepochcalli/"],
            crate::ports::ESC_ROLLBACK_WARNING,
        );
        assert!(text.contains("📂 /vault ->"), "{text}");
        assert!(text.contains("  - .opencode/\n"), "{text}");
        assert!(text.contains(crate::ports::ESC_ROLLBACK_WARNING), "{text}");
        assert!(text.contains("[Logs del instalador]"), "{text}");
    }

    #[test]
    fn progress_la_linea_final_no_queda_en_cero_si_el_trabajo_avanza_antes_de_comprobar_stop() {
        let spec = ProgressSpec {
            title: "t".to_string(),
            steps: 2,
            eta: None,
            stage: None,
            header: None,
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
        };
        let line = stage_line(&spec, 9, Duration::from_secs(3_660));
        assert_eq!(line, "1/1 · elapsed 01:01:00 · ETA 01:01:01");
    }
}
