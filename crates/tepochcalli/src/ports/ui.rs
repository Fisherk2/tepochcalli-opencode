//! `Ui`: the five interactions the installer needs (`TtyUi` with `dialoguer`
//! prompts, `HeadlessUi` scripted, and the `ScriptedUi`/`TapUi` fakes in tests).

use std::cell::RefCell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::domain::{CancelToken, MenuAction, MenuSpec, WizardError};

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
    /// Embedder state, already worded (`externo (API key)`/…).
    pub embedder: &'a str,
    /// Resolved vault path, already rendered as text by the caller.
    pub vault: &'a str,
}

/// Etapas declaradas por el llamador para una operación con progreso real.
/// `eta` solo se rellena con una estimación declarada: `None` ⇒ `ETA —`.
/// `stage` es la etiqueta del trail del log (S7): `I`/`U`/`C`/`D`/`R` según
/// la operación; el formateador la lee de la hebra que corre `run_stages`.
#[derive(Debug, Clone)]
pub struct ProgressSpec {
    /// Título de la pantalla.
    pub title: String,
    /// Número de hitos; la barra avanza de 0 a `steps`.
    pub steps: usize,
    /// Estimación declarada por el llamador (nunca calculada por la UI).
    pub eta: Option<Duration>,
    /// Etiqueta de etapa para el trail (`I` install, `U` update, `C` change,
    /// `D` delete, `R` remove); `None` ⇒ el trail marca `—`.
    pub stage: Option<&'static str>,
}

/// Contador de hitos que lee la barra de progreso (sin pantalla ni teclas).
/// `advance()` es el único mutador del contador; la UI solo lee (`SeqCst`) y
/// acota al total. `live`/`stage` los escribe la salida viva del hijo
/// ([`LiveOutput`]) y los lee el dibujante. La cancelación no vive aquí: SIGINT
/// la traduce el composition root al token.
#[derive(Debug, Clone)]
pub struct Progress {
    done: Arc<AtomicUsize>,
    total: usize,
    /// Última línea tqdm del hijo (bytes/%); `None` ⇒ se dibuja el hito.
    live: Arc<Mutex<Option<String>>>,
    /// Sub-hito en curso (`Installing packages`, …); `None` ⇒ sin nombre.
    stage: Arc<Mutex<Option<String>>>,
}

impl Progress {
    /// Contador en cero para `total` hitos.
    #[must_use]
    pub fn new(total: usize) -> Self {
        Self {
            done: Arc::new(AtomicUsize::new(0)),
            total,
            live: Arc::new(Mutex::new(None)),
            stage: Arc::new(Mutex::new(None)),
        }
    }

    /// Fija o limpia la línea tqdm en vivo.
    pub fn set_live(&self, message: Option<String>) {
        if let Ok(mut live) = self.live.lock() {
            *live = message;
        }
    }

    /// Línea tqdm en vivo, si la hay.
    #[must_use]
    pub fn live(&self) -> Option<String> {
        self.live.lock().ok().and_then(|live| live.clone())
    }

    /// Fija o limpia el nombre del sub-hito en curso.
    pub fn set_stage(&self, label: Option<&str>) {
        if let Ok(mut stage) = self.stage.lock() {
            *stage = label.map(ToString::to_string);
        }
    }

    /// Sub-hito en curso, si lo hay.
    #[must_use]
    pub fn stage(&self) -> Option<String> {
        self.stage.lock().ok().and_then(|stage| stage.clone())
    }

    /// Marca un hito completado; el acote al total ocurre al escribir, en el
    /// único mutador (el `min` de [`Progress::done`] sigue como defensa).
    pub fn advance(&self) {
        let _ = self
            .done
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |v| {
                Some((v + 1).min(self.total))
            });
    }

    /// Hitos completados, nunca más de los declarados.
    #[must_use]
    pub fn done(&self) -> usize {
        self.done.load(Ordering::SeqCst).min(self.total)
    }
}

/// Máximo de columnas visibles de una línea de log del hijo.
pub const MAX_LOG_COLS: usize = 100;

/// Salida viva de la pantalla de progreso activa. La instala `run_stages` en la
/// hebra del trabajo; cada lector del hijo recibe una copia `Arc` al arrancar,
/// así el stderr (tqdm incluido) llega mientras el proceso corre.
pub trait LiveOutput: Send + Sync {
    /// Línea de log (stderr que no es tqdm): se imprime encima de la barra.
    fn log(&self, line: &str);
    /// Línea tqdm: sustituye el mensaje vivo (bytes/%), nunca se acumula.
    fn progress(&self, line: &str);
    /// Sub-hito en curso: la barra lo muestra hasta que se complete.
    fn stage(&self, label: Option<&str>);
    /// Sub-hito completado: `✔ label (Ns)` encima de la barra.
    fn milestone(&self, label: &str, elapsed: Duration);
}

thread_local! {
    static LIVE_OUTPUT: RefCell<Option<Arc<dyn LiveOutput>>> = const { RefCell::new(None) };
}

/// Publica (o retira) la salida viva de la pantalla en esta hebra.
pub fn set_live_output(output: Option<Arc<dyn LiveOutput>>) {
    LIVE_OUTPUT.with(|cell| *cell.borrow_mut() = output);
}

/// Copia de la salida viva activa; `None` sin pantalla de progreso.
#[must_use]
pub fn current_live_output() -> Option<Arc<dyn LiveOutput>> {
    LIVE_OUTPUT.with(|cell| cell.borrow().clone())
}

/// Texto único de un sub-hito completado (mismo en TTY y sin TTY).
#[must_use]
pub fn milestone_line(label: &str, elapsed: Duration) -> String {
    format!("✔ {label} ({:.1}s)", elapsed.as_secs_f64())
}

/// Cierra un sub-hito en la salida viva; sin pantalla, va como texto plano.
pub fn emit_milestone(label: &str, elapsed: Duration) {
    match current_live_output() {
        Some(live) => live.milestone(label, elapsed),
        None => eprintln!(
            "{}",
            crate::domain::failure::scrub_now(&milestone_line(label, elapsed))
        ),
    }
}

/// Publica una línea de avance de un trabajo en proceso (lotes de borrado):
/// mensaje vivo de la barra con salida viva, texto plano sin TTY.
pub fn emit_progress(line: &str) {
    match current_live_output() {
        Some(live) => live.progress(line),
        None => eprintln!("{}", crate::domain::failure::scrub_now(line)),
    }
}

/// Corre un sub-hito de trabajo EN PROCESO (sin hijo que observar): la barra
/// muestra `label` mientras corre y, si termina bien, se cierra con
/// `✔ label (Ns)` y avanza un hito. Un fallo o cancelación no lo da por hecho.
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

/// Normaliza una línea de stderr: quita ANSI, ignora vacías y trunca a
/// [`MAX_LOG_COLS`] columnas. `None` ⇒ nada que mostrar.
#[must_use]
pub fn normalize_line(raw: &str) -> Option<String> {
    let text = strip_ansi(raw);
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut chars = trimmed.chars();
    let mut out: String = chars.by_ref().take(MAX_LOG_COLS).collect();
    if chars.next().is_some() {
        out.pop();
        out.push('…');
    }
    Some(out)
}

/// `true` si la línea parece una barra tqdm (lleva `%` y `n/total`).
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
    /// Barra activa en esta hebra: el código anidado bajo `run_stages`
    /// (gate de descarga, scopes de desinstall) marca hitos sin cambiar
    /// firmas; sin barra activa todo es no-op.
    static ACTIVE_PROGRESS: RefCell<Option<Progress>> = const { RefCell::new(None) };
}

/// Publica el contador de la pantalla de hitos en curso.
pub fn set_active_progress(progress: Option<&Progress>) {
    ACTIVE_PROGRESS.with(|cell| *cell.borrow_mut() = progress.cloned());
}

/// Marca un hito en la barra activa; sin barra, no-op.
pub fn advance_active_stage() {
    ACTIVE_PROGRESS.with(|cell| {
        if let Some(progress) = cell.borrow().as_ref() {
            progress.advance();
        }
    });
}

/// `true` mientras haya una pantalla de hitos en esta hebra.
#[must_use]
pub fn has_active_progress() -> bool {
    ACTIVE_PROGRESS.with(|cell| cell.borrow().is_some())
}

/// `Ui::select` centinela: ninguna fila se ofrece como preseleccionada
/// (ADR-020 §4.1). El adapter interactivo no fija `.default()` en ese caso;
/// los fakes lo capturan para verificar el contrato.
pub const NO_DEFAULT: usize = usize::MAX;

/// Installer dialogue. `panel` only renders (errors surface via `Result`
/// returns), and every answer method fails with a typed error instead of
/// guessing when input is missing.
pub trait Ui {
    /// Single-choice menu; `default_index` is the preselected row, or
    /// [`NO_DEFAULT`] when the caller offers no preselection.
    /// Returns the chosen index into `options`.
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
    /// H5 menu over the caller-resolved [`MenuView`]. Returns the chosen
    /// action; a button disabled in the spec is never returned (typed abort
    /// instead).
    fn menu(&self, view: &MenuView<'_>) -> Result<MenuAction, WizardError>;
    /// R-offline-2: ejecuta `work` con el token compartido del composition
    /// root. No hay botón Cancelar ni teclas: SIGINT (único disparador) lo
    /// traduce el root a `cancel.cancel()`; la UI no decide el resultado.
    /// Default (sin TTY): `work()` en línea, sin pantalla.
    fn run_cancellable(&self, title: &str, cancel: &CancelToken, work: &mut dyn FnMut()) {
        let _ = (title, cancel);
        work();
    }
    /// Progreso por hitos: la UI dibuja la barra y el spinner mientras `work`
    /// avanza [`Progress`]. Default (sin TTY): `work` en línea,
    /// sin pantalla ni escritura — igual que `run_cancellable`.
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
        assert_eq!(normalize_line("  \r"), None, "una vacía no se muestra");
        assert_eq!(
            normalize_line("\u{1b}[32mok\u{1b}[0m"),
            Some("ok".to_string()),
            "sin ANSI y sin espacios de borde"
        );
        assert_eq!(
            normalize_line("  descargando 43% 1/2  "),
            Some("descargando 43% 1/2".to_string())
        );
    }

    #[test]
    fn normaliza_trunca_a_cien_columnas_con_elipsis() {
        let long = "x".repeat(150);
        let line = normalize_line(&long).expect("una línea larga no es vacía");
        assert_eq!(line.chars().count(), MAX_LOG_COLS);
        assert!(line.ends_with('…'), "el corte se ve: {line}");
        let exact = "y".repeat(MAX_LOG_COLS);
        assert_eq!(normalize_line(&exact), Some(exact), "cien caben enteras");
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
}
