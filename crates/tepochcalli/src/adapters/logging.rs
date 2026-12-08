//! Log por niveles con archivo y trail en pantalla (S7, D-018).
//!
//! Umbral 701-1000 con advertencia (CODE_STYLE): mide 720; un solo seam cohesivo (scrub +
//! timer + formato + init) con sus tests Tier-1 del gate de secretos;
//! partirlo separaría al redactor de los tests que fijan su contrato.
//! shortcut: refactorizar a <500 ASAP cuando se añada el próximo comportamiento.
//!
//! Dos capas sobre el mismo filtro: el archivo `run-<pid>.log` en el
//! `state_dir()` (ADR-017) y el trail `[HH:MM:SS.mmm LEVEL etapa]` que se
//! pinta en las pantallas de progreso (V-06/V-09/V-13/V-15/V-16/V-18).
//! El `trail` lo emite el progreso (`adapters/ui_progress`) y lo pinta la
//! capa de pantalla; el archivo lo escribe la capa de fichero. Ambas capas
//! redactan con el MISMO escritor: [`scrub_line`].
//!
//! Dónde se hace el scrub (para `security-auditor`): aquí, en el
//! `MakeWriter` de cada capa — antes de tocar disco o pantalla. Es más
//! estricto que [`crate::domain::failure::redact`]: además de los secretos
//! explícitos tapa TODA ocurrencia de `hf_` y `sk-` (el gate de la tajada
//! exige `grep -E 'hf_[A-Za-z]|sk-' <log>` = 0, y un `hf_xet` diagnóstico o
//! un `flask-3.1` en el stderr del hijo romperían ese gate). Los paneles
//! conservan su redactor propio y sus diagnósticos cortos.
//!
//! Timer UTC propio: `SystemTime` → hora del día, sin `LocalTime` (evita el
//! `unsound_local_offset` del crate `time`) y sin dependencias de fecha.

use std::cell::{Cell, RefCell};
use std::io::{self};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex, OnceLock,
};

use tracing::{Event, Subscriber};
use tracing_subscriber::filter::EnvFilter;
use tracing_subscriber::fmt::format::{FormatEvent, FormatFields};
use tracing_subscriber::fmt::FmtContext;
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::{fmt, prelude::*};

/// Placeholder del redactor (el mismo de los paneles).
const REDACTED: &str = "[redacted]";

/// Redacción del escritor: secretos explícitos + patrones de token.
///
/// Primero [`crate::domain::failure::redact`] (cubre la clave path-4 y los
/// `hf_` largos del gate) y después el pase agresivo de patrones, que tapa
/// TODA ocurrencia de `hf_` y `sk-` con su cola de token: el archivo debe
/// pasar `grep -E 'hf_[A-Za-z]|sk-'` = 0 aunque el stderr del hijo traiga
/// diagnósticos (`hf_xet`) o nombres de paquete (`flask-3.1`).
#[must_use]
pub fn scrub_line(text: &str, secrets: &[&str]) -> String {
    scrub_token_patterns(&crate::domain::failure::redact(text, secrets))
}

/// Tapa cada `hf_` / `sk-` con su cola de token (`[A-Za-z0-9._-]*`).
/// Sin cola (prefijo suelto) se tapa el prefijo igual: el gate no admite
/// ni una ocurrencia.
fn scrub_token_patterns(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    loop {
        let next = match (rest.find("hf_"), rest.find("sk-")) {
            (Some(h), Some(s)) => Some(if s < h { s } else { h }),
            (Some(h), None) => Some(h),
            (None, Some(s)) => Some(s),
            (None, None) => None,
        };
        let Some(at) = next else { break };
        out.push_str(&rest[..at]);
        let tail = &rest[at + 3..];
        let len = tail
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
            .count();
        out.push_str(REDACTED);
        rest = &tail[len..];
    }
    out.push_str(rest);
    out
}

/// Nivel por defecto según la versión, con scope de crate (`tepochcalli=…`):
/// `*beta*` ⇒ `debug`, estable ⇒ `warn`. Sin scope, el `debug` beta
/// inundaría el archivo y el trail con los eventos internos de `ureq`.
#[must_use]
pub fn default_level_name(version: &str) -> &'static str {
    if version.contains("beta") {
        "tepochcalli=debug"
    } else {
        "tepochcalli=warn"
    }
}

/// Directiva efectiva: `TEPOCHCALLI_LOG` gana a `RUST_LOG`, y sin ninguna
/// manda el default de la versión. Vacías cuentan como ausentes. Pura para
/// testear la precedencia sin tocar el entorno.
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

/// Hora del día UTC desde segundos Unix y milisegundos (pura, testeable).
#[must_use]
pub fn utc_hms_millis(unix_secs: u64, subsec_millis: u32) -> (u64, u64, u64, u32) {
    let day = unix_secs % 86_400;
    (day / 3600, (day / 60) % 60, day % 60, subsec_millis % 1000)
}

/// `HH:MM:SS.mmm` en UTC (el timer propio de las dos capas).
#[must_use]
pub fn format_utc_hms_millis(unix_secs: u64, subsec_millis: u32) -> String {
    let (hours, minutes, seconds, millis) = utc_hms_millis(unix_secs, subsec_millis);
    format!("{hours:02}:{minutes:02}:{seconds:02}.{millis:03}")
}

/// Ahora en segundos Unix y milisegundos; `0` si el reloj no está disponible.
fn unix_now() -> (u64, u32) {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| (elapsed.as_secs(), elapsed.subsec_millis()))
        .unwrap_or_default()
}

/// Línea del trail con instante explícito (pura): `[HH:MM:SS.mmm LEVEL etapa] mensaje`.
#[must_use]
pub fn trail_line_at(
    unix_secs: u64,
    subsec_millis: u32,
    level: &str,
    stage: &str,
    message: &str,
) -> String {
    format!(
        "[{} {level} {stage}] {message}",
        format_utc_hms_millis(unix_secs, subsec_millis)
    )
}

/// Línea del trail con el instante actual.
#[must_use]
pub fn trail_line(level: &str, stage: &str, message: &str) -> String {
    let (secs, millis) = unix_now();
    trail_line_at(secs, millis, level, stage, message)
}

thread_local! {
    /// Etapa en curso (`I`/`U`/`C`/`D`/`R`): la fija `run_stages` desde el
    /// `ProgressSpec` y la lee el formateador del trail. Sin etapa, `—`.
    static TRAIL_STAGE: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Fija la etapa del trail en esta hebra.
pub fn set_stage(stage: Option<&str>) {
    TRAIL_STAGE.with(|cell| *cell.borrow_mut() = stage.map(str::to_string));
}

/// Etiqueta de etapa actual para el trail (`—` sin etapa).
#[must_use]
pub fn stage_tag() -> String {
    TRAIL_STAGE.with(|cell| cell.borrow().clone().unwrap_or_else(|| "—".to_string()))
}

/// Guarda que restaura la etapa anterior al salir (etapas no anidadas hoy,
/// pero el guard deja el restore por construction).
pub struct StageGuard(Option<String>);

/// Fija la etapa y devuelve el guard que restaura la anterior.
#[must_use]
pub fn stage_guard(stage: Option<&str>) -> StageGuard {
    let previous = TRAIL_STAGE.with(|cell| cell.borrow().clone());
    set_stage(stage);
    StageGuard(previous)
}

impl Drop for StageGuard {
    fn drop(&mut self) {
        TRAIL_STAGE.with(|cell| *cell.borrow_mut() = self.0.clone());
    }
}

/// Formato del trail: `[HH:MM:SS.mmm LEVEL etapa] mensaje` (un solo campo
/// `message`, que `DefaultFields` ya pinta sin prefijo). Lo usan las DOS
/// capas (archivo y pantalla): el archivo también queda etiquetado por
/// etapa y con timer UTC propio, sin `LocalTime`.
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
        let (secs, millis) = unix_now();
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

/// `true` cuando esta corrida inicializó el subscriber (aunque el global
/// ya estuviera fijado por otra llamada): los emisores deciden así si el
/// evento llegará al archivo+trail o deben pintar directo.
static LOGGING_ACTIVE: AtomicBool = AtomicBool::new(false);

/// `true` si `init_logging` corrió en este proceso con éxito.
#[must_use]
pub fn logging_active() -> bool {
    LOGGING_ACTIVE.load(Ordering::SeqCst)
}

thread_local! {
    /// Dentro del dispatch del trail (la capa de pantalla ya está pintando
    /// esta línea): los emisores pintan directo en vez de re-emitir.
    static IN_DISPATCH: Cell<bool> = const { Cell::new(false) };
}

/// `true` dentro del `Write` de la capa de pantalla.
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

/// Secretos explícitos anotados en esta corrida (p.ej. la clave path-4 del
/// vault, que al arrancar el log aún no se conoce). Solo patrones sin
/// anotar; `note_secrets` añade la lista explícita.
static NOTED_SECRETS: OnceLock<Mutex<Vec<String>>> = OnceLock::new();

/// Anota secretos explícitos para el escritor (idempotente, solo añade).
pub fn note_secrets(secrets: &[&str]) {
    let slot = NOTED_SECRETS.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut guard) = slot.lock() {
        for secret in secrets {
            if !secret.is_empty() && !guard.iter().any(|known| known == secret) {
                guard.push(secret.to_string());
            }
        }
    }
}

fn snapshot_secrets() -> Vec<String> {
    NOTED_SECRETS
        .get()
        .and_then(|slot| slot.lock().ok())
        .map(|guard| guard.clone())
        .unwrap_or_default()
}

/// `Write` que redacta cada línea antes de entregarla al interior.
pub struct ScrubWriter<W> {
    inner: W,
    buf: Vec<u8>,
}

impl<W: io::Write> ScrubWriter<W> {
    fn push(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.buf.extend_from_slice(bytes);
        let secrets = snapshot_secrets();
        let leaked: Vec<&str> = secrets.iter().map(String::as_str).collect();
        while let Some(end) = self.buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.buf.drain(..=end).collect();
            let text = String::from_utf8_lossy(&line);
            let clean = scrub_line(&text, &leaked);
            self.inner.write_all(clean.as_bytes())?;
        }
        Ok(())
    }

    fn flush_line(&mut self) -> io::Result<()> {
        if self.buf.is_empty() {
            return Ok(());
        }
        let line: Vec<u8> = std::mem::take(&mut self.buf);
        let secrets = snapshot_secrets();
        let leaked: Vec<&str> = secrets.iter().map(String::as_str).collect();
        let clean = scrub_line(&String::from_utf8_lossy(&line), &leaked);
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

/// `MakeWriter` que envuelve otro escritor con redacción.
#[derive(Clone, Debug)]
pub struct ScrubMakeWriter<M> {
    inner: M,
}

impl<M> ScrubMakeWriter<M> {
    /// Envuelve el escritor interior con el redactor.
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

/// Destino del trail en pantalla: salida viva si hay barra activa, stderr
/// si no. No emite eventos (lo llama la capa, que ya viene de un evento):
/// sin recursión posible.
#[derive(Clone, Copy, Debug, Default)]
pub struct TrailMakeWriter;

pub struct TrailWriter {
    buf: Vec<u8>,
}

impl io::Write for TrailWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.buf.extend_from_slice(buf);
        let secrets = snapshot_secrets();
        let leaked: Vec<&str> = secrets.iter().map(String::as_str).collect();
        while let Some(end) = self.buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.buf.drain(..=end).collect();
            let text = String::from_utf8_lossy(&line);
            let clean = scrub_line(text.trim_end_matches('\n'), &leaked);
            let _dispatch = dispatch_guard();
            match crate::ports::ui::current_live_output() {
                Some(live) => live.log(&clean),
                None => eprintln!("{clean}"),
            }
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if self.buf.is_empty() {
            return Ok(());
        }
        let line: Vec<u8> = std::mem::take(&mut self.buf);
        let secrets = snapshot_secrets();
        let leaked: Vec<&str> = secrets.iter().map(String::as_str).collect();
        let clean = scrub_line(&String::from_utf8_lossy(&line), &leaked);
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

/// Emite un evento de trail (nivel INFO): la capa de archivo lo guarda y la
/// de pantalla lo pinta como `[HH:MM:SS.mmm INFO etapa] mensaje`. Sin
/// subscriber inicializado es un no-op.
pub fn trail_event(message: &str) {
    tracing::info!("{message}");
}

/// Guarda del log: retenerla mantiene el `WorkerGuard` (flush al salir).
/// `None` solo si el state dir no se pudo abrir; si el global ya estaba
/// fijado se reutiliza (el guard nuevo retiene su propio flush).
pub struct LoggingGuard {
    _guard: tracing_appender::non_blocking::WorkerGuard,
}

/// Inicializa el log por niveles: archivo `run-<pid>.log` en el `state_dir`
/// y trail en pantalla, con `TEPOCHCALLI_LOG` > `RUST_LOG` > default de
/// versión.
///
/// Idempotente a medias: el segundo `try_init` no pisa el global.
#[must_use]
pub fn init_logging() -> Option<LoggingGuard> {
    init_logging_in(&crate::application::failure::state_dir())
}

/// Igual que [`init_logging`] con base explícita (tests: no toca el state
/// dir real). El nombre sigue siendo `run-<pid>.log` (S7).
#[must_use]
pub fn init_logging_in(base: &std::path::Path) -> Option<LoggingGuard> {
    let dir = base.to_path_buf();
    crate::application::failure::ensure_private_dir(&dir).ok()?;
    let path = dir.join(format!("run-{}.log", std::process::id()));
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
    let filter = EnvFilter::try_new(&directive).unwrap_or_else(|_| EnvFilter::new("warn"));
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
    use super::*;

    /// El gate exige cero ocurrencias en el archivo: el escritor tapa TODO
    /// `hf_`/`sk-`, incluidos diagnósticos cortos (`hf_xet`) y palabras con
    /// el infijo (`disk-space`, `flask-3.1`) que el redactor de paneles deja
    /// pasar a propósito.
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
        assert_eq!(scrub_line("hf_", &[]), REDACTED, "prefijo suelto también");
        assert_eq!(
            scrub_line("nada que tapar", &[]),
            "nada que tapar",
            "texto limpio intacto"
        );
    }

    /// S7 M-1: una clave sin prefijo anotada con `note_secrets` no llega
    /// al destino ni siquiera en una línea parcial (sin `\n`, vía `flush`).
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
            .expect("parcial sin salto");
        writer.flush().expect("flush vuelca la parcial");
        let text = writer.inner.text.lock().expect("texto").clone();
        assert!(!text.contains(secret), "clave filtrada: {text}");
        assert!(text.contains(REDACTED), "{text}");
    }

    /// S7 M-2: `TrailWriter::flush` vuelca la parcial redactada en vez de
    /// descartarla (réplica de `ScrubWriter::flush_line`).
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
                self.lines.lock().expect("líneas").push(line.to_string());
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
            .expect("parcial sin salto");
        writer.flush().expect("flush");
        crate::ports::ui::set_live_output(None);
        assert!(writer.buf.is_empty(), "nada pendiente tras el flush");
        let lines = sink.lines.lock().expect("líneas").clone();
        assert_eq!(lines.len(), 1, "una sola línea volcada: {lines:?}");
        assert!(!lines[0].contains(secret), "clave filtrada: {lines:?}");
        assert!(lines[0].contains(REDACTED), "{lines:?}");
    }

    /// Beta ⇒ `tepochcalli=debug`, estable ⇒ `tepochcalli=warn` (criterio S7,
    /// con scope para no inundar con `ureq`).
    #[test]
    fn el_default_de_nivel_sale_de_la_version() {
        assert_eq!(default_level_name("0.1.0-beta.10"), "tepochcalli=debug");
        assert_eq!(default_level_name("1.4-beta.2"), "tepochcalli=debug");
        assert_eq!(default_level_name("0.1.0"), "tepochcalli=warn");
        assert_eq!(default_level_name("1.0.0"), "tepochcalli=warn");
    }

    /// `TEPOCHCALLI_LOG` > `RUST_LOG` > default; vacías = ausentes.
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
            "vacía cuenta como ausente"
        );
        assert_eq!(
            effective_directive(Some(" warn "), None, "0.1.0-beta.1"),
            "warn",
            "se recorta"
        );
    }

    /// Medianoche UTC, una hora con milis y vuelta del día (pura).
    #[test]
    fn el_timer_utc_formatea_hh_mm_ss_mmm_sin_zona() {
        assert_eq!(format_utc_hms_millis(0, 0), "00:00:00.000");
        assert_eq!(format_utc_hms_millis(45_296, 789), "12:34:56.789");
        assert_eq!(format_utc_hms_millis(86_400 + 1, 7), "00:00:01.007");
        assert_eq!(
            trail_line_at(45_296, 789, "INFO", "I", "I1 lista"),
            "[12:34:56.789 INFO I] I1 lista"
        );
    }

    /// Sin etapa fijada el trail etiqueta `—`; el guard restaura.
    #[test]
    fn la_etapa_del_trail_es_por_hebra_y_se_restaura() {
        assert_eq!(stage_tag(), "—");
        set_stage(Some("U"));
        assert_eq!(stage_tag(), "U");
        {
            let _guard = stage_guard(Some("C"));
            assert_eq!(stage_tag(), "C");
        }
        assert_eq!(stage_tag(), "U", "el guard restaura la anterior");
        set_stage(None);
        assert_eq!(stage_tag(), "—");
    }

    /// El `MakeWriter` redactor tapa en el `Write` (vía archivo).
    #[test]
    fn el_make_writer_redactor_tapa_en_cada_linea() {
        use tracing_subscriber::fmt::MakeWriter as _;
        let maker = ScrubMakeWriter::new(TestSink::default);
        let mut writer = maker.make_writer();
        use io::Write as _;
        writeln!(writer, "ok hf_secreto123").expect("línea con token");
        writeln!(writer, "limpia").expect("línea limpia");
        writer.flush().expect("flush");
        let text = writer.inner.text.lock().expect("texto").clone();
        assert!(!text.contains("hf_"), "{text}");
        assert!(text.contains("limpia"), "{text}");
    }

    /// S7 de punta a punta en proceso: `run_stages` fija la etapa del spec,
    /// el arranque viaja al archivo con `[HH:MM:SS.mmm INFO I]` y el guard
    /// la restaura al salir.
    #[test]
    fn run_stages_etiqueta_el_trail_con_la_etapa_del_spec() {
        use crate::ports::{Progress, ProgressSpec};
        use std::time::Duration;

        // El filtro sale del entorno: aislarlo para que el evento arranque
        // (INFO) no dependa de un `RUST_LOG` heredado del runner.
        let saved_tepochcalli = std::env::var("TEPOCHCALLI_LOG").ok();
        let saved_rust = std::env::var("RUST_LOG").ok();
        std::env::remove_var("TEPOCHCALLI_LOG");
        std::env::remove_var("RUST_LOG");

        let dir = tempfile::tempdir().expect("base del log");
        let _guard = init_logging_in(dir.path()).expect("init en tempdir");
        // Otros tests del proceso no crean `ActiveOutput`: el global no les
        // cambia el comportamiento (pintan directo o usan fakes).
        let spec = ProgressSpec {
            title: "etapa I".to_string(),
            steps: 1,
            eta: Option::<Duration>::None,
            stage: Some("I"),
        };
        let cancel = crate::domain::CancelToken::new();
        crate::adapters::ui_progress::run_stages(&spec, &cancel, &mut |progress: &Progress| {
            progress.advance();
        });
        assert_eq!(stage_tag(), "—", "al salir no queda etapa");

        // El `WorkerGuard` hace flush al soltarlo: sin `drop` la lectura
        // del hilo de fondo sería una carrera.
        drop(_guard);

        if let Some(value) = saved_tepochcalli {
            std::env::set_var("TEPOCHCALLI_LOG", value);
        }
        if let Some(value) = saved_rust {
            std::env::set_var("RUST_LOG", value);
        }

        let entries: Vec<_> = std::fs::read_dir(dir.path())
            .expect("leer base")
            .flatten()
            .collect();
        assert_eq!(entries.len(), 1, "un solo run-<pid>.log: {entries:?}");
        let name = entries[0].file_name().to_string_lossy().into_owned();
        assert!(
            name.starts_with("run-") && name.ends_with(".log"),
            "nombre run-<pid>.log, got: {name}"
        );
        let body = std::fs::read_to_string(entries[0].path()).expect("log legible");
        assert!(
            body.contains("INFO I] started: etapa I"),
            "arranque etiquetado con la etapa: {body}"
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
                .expect("texto")
                .push_str(&String::from_utf8_lossy(buf));
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
}
