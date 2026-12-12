//! `Ui`: the five interactions the installer needs (`TtyUi` with `dialoguer`
//! prompts, `HeadlessUi` scripted, and the `ScriptedUi`/`TapUi` fakes in tests).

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
    /// Embedder state, already worded (`externo (API key)`/…).
    pub embedder: &'a str,
    /// Resolved vault path, already rendered as text by the caller.
    pub vault: &'a str,
}

/// Separador bajo la cabecera (solo vistas sin marco: el menú).
pub const SEPARATOR: &str = "────────────────────────────────────";
/// Ayuda de las pantallas con selector.
pub const KEYS_MENU: &str = "↑/↓/Tab = move · Enter = select · Esc = exit";
/// Ayuda de las vistas de operación: no hay filas que elegir.
pub const KEYS_OPERATION: &str = "↑/↓/Tab = move · Esc = exit";
/// Pie: enlace del repositorio (R-017).
pub const REPO_FOOTER: &str = "⭐ https://github.com/Fisherk2/tepochcalli-opencode";
/// Pie: correo de contacto (R-017).
pub const CONTACT_FOOTER: &str = "✉️ dev@fisherk2.com";

/// Marco decorativo del pegado del dueño. El menú principal no lo lleva.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decoration {
    /// Menú principal: solo el separador ASCII.
    None,
    /// `⎡ … ⎦ ◢◤…` de V-05…V-16 y V-18.
    Angles,
    /// `🮙🮘 … 📋 Resumen 📋 …` de V-17.
    Summary,
}

impl Decoration {
    /// Línea decorativa con el título de la pantalla, si la lleva.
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

/// Cabecera común: versión del wizard, versión instalada (solo de
/// `.tepochcalli/pyproject.toml`, resuelta por el llamador) y embedder.
#[must_use]
pub fn header_line(wizard: &str, installed: Option<&str>, embedder: &str) -> String {
    let installed = match installed {
        Some(version) => format!("Installed version {version}"),
        None => "not installed".to_string(),
    };
    format!("Tepochcalli {wizard} · {installed} · embedder: {embedder}")
}

/// Aviso de estado del menú, con el icono y la copia de la instantánea.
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

/// Hardware del host (`💻 Hardware available:` de V-07/V-10/V-14): cifras
/// medidas por `HostProbe`, nunca estimaciones como promesas (D8.1).
/// ADR-028: una línea `- VRAM:` por GPU detectada (con su `(cc X.Y)` en
/// NVIDIA o `({gfx})` en AMD cuando se conocen); sin GPU, la línea
/// histórica `no GPU detected`.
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
        lines.push("- VRAM: no GPU detected".to_string());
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

/// Las mismas líneas de [`hardware_lines`], una por renglón.
#[must_use]
pub fn hardware_block(facts: &crate::ports::HostFacts) -> String {
    let mut block = String::new();
    for line in hardware_lines(facts) {
        block.push_str(&line);
        block.push('\n');
    }
    block
}

/// V-01…V-04: el menú con el bloque común completo y las razones de filas
/// bloqueadas en el cuerpo; el `Select` de `dialoguer` pinta las filas activas.
#[must_use]
pub fn menu_screen(view: &MenuView<'_>, body: String) -> Screen {
    // Cabecera del menú sin modelo: el aviso largo de la guía (las demás
    // pantallas conservan el detalle corto `not configured`).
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

/// Una pantalla V-* ya resuelta (sin I/O): el llamador trae los hechos y el
/// cuerpo; el render compone en el orden de la guía — cabecera · marco (si
/// lo hay; sin marco va el separador) · teclas · `📂 vault [-> intro]` ·
/// aviso · cuerpo · pie si aplica. Vive en el puerto (dato puro) para que
/// `application` la construya sin importar `adapters/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screen {
    /// Título que va en el marco decorativo (`❔ Confirmation ❔`, etc.).
    pub title: String,
    /// Versión del wizard.
    pub wizard: String,
    /// Versión instalada, leída solo de `.tepochcalli/pyproject.toml`.
    pub installed: Option<String>,
    /// Estado del embedder, ya redactado por el llamador.
    pub embedder: String,
    /// Ruta (absoluta) del vault, ya resuelta por el llamador.
    pub vault: String,
    /// Ayuda de teclas de esta pantalla; `None` = sin línea de teclas (V-18).
    pub keys: Option<&'static str>,
    /// Intro tras `📂 {vault} -> ` cuando la plantilla la trae en esa línea.
    pub intro: Option<String>,
    /// Aviso de estado (backup, rollback…).
    pub notice: Option<String>,
    /// Marco decorativo.
    pub decoration: Decoration,
    /// Pie de contacto: presente en menú y pantallas de selección/resumen;
    /// ausente en operaciones y V-18, como la guía.
    pub footer: bool,
    /// Contenido propio de la pantalla.
    pub body: String,
}

impl Screen {
    /// Texto completo de la pantalla, listo para `Ui::screen_panel`.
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

/// Aviso de cancelación de las vistas de operación (V-06/V-09/V-13/V-15/V-16)
/// con la versión instalada real (o la del wizard si aún no hay instalación).
#[must_use]
pub fn esc_rollback_warning(version: &str) -> String {
    format!(
        "⚠️ If you cancel with ESC, the installer enters rollback mode \
         and discards all changes made; version {version} and your documents \
         will be restored to their original state."
    )
}

/// Pantalla de operación (V-06/V-09/V-13/V-15/V-16): bloque común sin pie,
/// marco con el emoji de la operación, teclas de operación, intro por
/// operación, scopes como cuerpo inicial, aviso ESC y zona de logs.
/// La barra (`run_stages`) va debajo; el banner de verbo lo añade el spec.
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

/// Pantalla V-18 (rollback): sin teclas ni pie (como la guía), intro de
/// restauración, lista medida y aviso de corrupción en el cuerpo.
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
    /// Cabecera persistente de la vista de operación: el texto completo de
    /// una [`Screen`] de operación (`operation_screen(...).render()`),
    /// impreso UNA vez sobre la barra al entrar en `run_stages` y repintado
    /// tras las gates V-19/V-20. `None` ⇒ sin cabecera de pantalla.
    pub header: Option<String>,
    /// Verbo de la operación para la línea banner sobre la barra
    /// (`Updating`, `Downloading`, …); vacío ⇒ sin banner.
    pub banner: &'static str,
}

/// Predicado puro del clear (F5): una transición V-* borra la pantalla
/// anterior solo en sesión interactiva. Exige stdout Y stderr TTY porque
/// los prompts de `dialoguer` escriben en stdout y el `clear` en stderr:
/// si uno está redirigido, la sesión no es interactiva. `NO_COLOR` NO
/// entra: gatea el color de los paneles, no el borrado (beta.13).
fn clears_on(stdout_tty: bool, stderr_tty: bool) -> bool {
    stdout_tty && stderr_tty
}

/// `true` si [`clear_screen`] borrará la pantalla (la misma sesión
/// interactiva del predicado F5). La usa también la cabecera para saber
/// si hay un clear que compensar tras una gate: en pipe no se repinta.
#[must_use]
pub fn clears_on_screen() -> bool {
    clears_on(
        std::io::stdout().is_terminal(),
        std::io::stderr().is_terminal(),
    )
}

/// Borra la pantalla anterior ANTES de pintar la siguiente. Es `clear` sobre
/// la misma terminal —no alternate-screen— y no-op en pipes, donde la
/// salida sigue siendo texto plano y parseable. Vive en el puerto para
/// que `application` pueda pedirlo sin importar `adapters/` (gates V-19/V-20).
pub fn clear_screen() {
    if clears_on_screen() {
        let mut stderr = std::io::stderr().lock();
        // CSI H (home) + 2J (pantalla) + 3J (scrollback): sin log acumulado.
        let _ = stderr.write_all(b"\x1b[H\x1b[2J\x1b[3J");
        let _ = stderr.flush();
    }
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

    /// Fija o limpia el nombre del sub-hito en curso. Una etapa nueva manda
    /// sobre la línea tqdm del anterior (misma semántica que
    /// `LiveOutput::stage`): sin esto, el sufijo vivo quedaba congelado
    /// tras cambiar de hito (beta.12: «Fetching 100%» tras C2).
    pub fn set_stage(&self, label: Option<&str>) {
        if let Ok(mut stage) = self.stage.lock() {
            *stage = label.map(ToString::to_string);
        }
        self.set_live(None);
    }

    /// Sub-hito en curso, si lo hay.
    #[must_use]
    pub fn stage(&self) -> Option<String> {
        self.stage.lock().ok().and_then(|stage| stage.clone())
    }

    /// Marca un hito completado; el acote al total ocurre al escribir, en el
    /// único mutador (el `min` de [`Progress::done`] sigue como defensa).
    /// Avanzar cierra el hito: su línea tqdm deja de anexarse a la barra.
    pub fn advance(&self) {
        let _ = self
            .done
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |v| {
                Some((v + 1).min(self.total))
            });
        self.set_live(None);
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
    /// Línea de log del hijo COMPLETA (sin truncar): el archivo la guarda
    /// entera y la pantalla la ve truncada a [`MAX_LOG_COLS`]. El default
    /// entrega solo la copia de pantalla (los fakes no distinguen capas).
    fn log_full(&self, full: &str) {
        if let Some(screen) = normalize_line(full) {
            self.log(&screen);
        }
    }
    /// Línea tqdm: se ANEXA al mensaje de estado como sufijo `· {live}`
    /// (nunca lo sustituye: la etapa y el contador se leen siempre).
    fn progress(&self, line: &str);
    /// Suspende el redibujado de la barra (target oculto y watcher en
    /// pausa) mientras un prompt interactivo ocupa la terminal; al
    /// reanudar, redibuja encima. Las llamadas pueden anidarse (una gate
    /// sostiene la suspensión sobre su `select`): solo la más externa
    /// reanuda. Default: no-op (fakes y salidas sin barra no dibujan
    /// nada que suspender).
    fn set_suspended(&self, _suspended: bool) {}
    /// Repinta la cabecera de la operación tras limpiar una gate (V-19/V-20):
    /// la pantalla vuelve a ser cabecera + barra, sin restos de la gate.
    /// Default: no-op (sin barra no hay cabecera que repintar).
    fn repaint_header(&self) {}
    /// Pinta un bloque completo (panel) SIN limpiar la pantalla mientras la
    /// barra está activa: el texto queda en el scrollback y la barra se
    /// redibuja debajo. Default: stderr redactado, a pelo.
    fn suspended_print(&self, text: &str) {
        eprintln!("{}", crate::domain::failure::scrub_now(text));
    }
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

/// Publica una línea de log del llamador por la salida viva (encima de la
/// barrera, vía trail); sin pantalla, va como texto plano redactado. Es el
/// seam para que ningún `writeln!(stderr)` de las capas de operación pelee
/// con el redibujado de indicatif sobre el mismo stderr.
pub fn emit_log(line: &str) {
    match current_live_output() {
        Some(live) => live.log(line),
        None => eprintln!("{}", crate::domain::failure::scrub_now(line)),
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

/// Línea COMPLETA para el archivo: quita ANSI y espacios de borde, sin
/// truncar (S2: el log guarda la línea entera del hijo). `None` si vacía.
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

/// Trunca a `cols` columnas con `…` final si sobra (el corte de pantalla).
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

/// Normaliza una línea de stderr para la PANTALLA: la completa de
/// [`full_line`] truncada a [`MAX_LOG_COLS`]. `None` ⇒ nada que mostrar.
#[must_use]
pub fn normalize_line(raw: &str) -> Option<String> {
    full_line(raw).map(|full| truncate_to_cols(&full, MAX_LOG_COLS))
}

/// Copia de pantalla de una línea del trail ya formateada
/// (`[HH:MM:SS.mmm LEVEL etapa] mensaje`): conserva el prefijo y trunca
/// solo el mensaje a [`MAX_LOG_COLS`]; el archivo recibe la línea completa
/// por su propia capa. Sin prefijo reconocible, trunca la línea entera.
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

/// Fija (o limpia) la nomenclatura de la etapa en curso en la barra activa
/// (`I2 Downloading embedding model…`); sin barra, no-op. La lee el
/// dibujante en cada repintado: la etapa se ve durante TODO el trabajo.
pub fn set_active_stage_label(label: Option<&str>) {
    ACTIVE_PROGRESS.with(|cell| {
        if let Some(progress) = cell.borrow().as_ref() {
            progress.set_stage(label);
        }
    });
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
    /// Una [`Screen`] ya renderizada (bloque común incluido): se pinta
    /// tal cual, **sin** la envoltura `== {title} ==` de `panel`.
    /// Default: delega en `panel` con título vacío (los adapters lo
    /// reconocen y no anteponen marco alguno).
    fn screen_panel(&self, text: &str) {
        self.panel("", text);
    }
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

    /// S2: la línea completa (archivo) no se corta; la de pantalla sí.
    #[test]
    fn la_linea_completa_no_se_corta_y_la_de_pantalla_si() {
        let long = "x".repeat(150);
        let full = full_line(&long).expect("no vacía");
        assert_eq!(full.chars().count(), 150, "el archivo guarda entera");
        let screen = normalize_line(&long).expect("no vacía");
        assert_eq!(screen.chars().count(), MAX_LOG_COLS);
        assert!(screen.ends_with('…'));
        // screen_line conserva el prefijo del trail y corta solo el mensaje.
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

    /// El default de `log_full` entrega a `log` la copia truncada.
    #[test]
    fn log_full_por_defecto_entrega_la_copia_de_pantalla() {
        #[derive(Default)]
        struct Capture {
            lines: Mutex<Vec<String>>,
        }
        impl LiveOutput for Capture {
            fn log(&self, line: &str) {
                self.lines.lock().expect("líneas").push(line.to_string());
            }
            fn progress(&self, _line: &str) {}
            fn stage(&self, _label: Option<&str>) {}
            fn milestone(&self, _label: &str, _elapsed: Duration) {}
        }
        let capture = Capture::default();
        capture.log_full(&"x".repeat(150));
        let lines = capture.lines.lock().expect("líneas");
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

    /// F1 (beta.13): avanzar un hito o fijar una etapa nueva cierra la
    /// línea tqdm del anterior — sin esto «Fetching 100%» sobrevivía a C2
    /// y se anexaba congelada durante el gate (síntoma del dueño).
    #[test]
    fn avanzar_o_cambiar_etapa_limpia_la_linea_viva() {
        let progress = Progress::new(3);
        progress.set_live(Some("Fetching 20 files: 100% 20/20".to_string()));
        progress.advance();
        assert_eq!(progress.live(), None, "advance cierra el hito");

        progress.set_live(Some("Fetching 20 files: 100% 20/20".to_string()));
        progress.set_stage(Some("C3 Writing configuration…"));
        assert_eq!(progress.live(), None, "set_stage manda sobre el tqdm");
        assert_eq!(
            progress.stage().as_deref(),
            Some("C3 Writing configuration…")
        );

        progress.set_live(Some("Fetching 20 files: 100% 20/20".to_string()));
        progress.set_stage(None);
        assert_eq!(progress.live(), None, "limpiar la etapa también la limpia");
    }

    /// F5 (beta.13): con `NO_COLOR` presente, una sesión TTY sí limpia —
    /// el predicado puro no lee el entorno y el color se gatea aparte.
    #[test]
    fn el_clear_no_depende_de_no_color() {
        std::env::set_var("NO_COLOR", "1");
        let allowed = clears_on(true, true);
        std::env::remove_var("NO_COLOR");
        assert!(allowed, "TTY+TTY limpia aunque NO_COLOR exista");
        assert!(!clears_on(true, false), "sin stderr TTY no hay sesión");
        assert!(!clears_on(false, true), "sin stdout TTY no hay sesión");
        assert!(!clears_on(false, false), "en pipe no se limpia");
    }
}
