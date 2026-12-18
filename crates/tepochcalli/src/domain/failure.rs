//! Pure failure-panel formatting + secret redaction (T15).
//!
//! No I/O here: rendering builds `String`s; the caller (`main.rs`) owns the
//! terminal/filesystem effects. Every constructor takes the secrets to scrub,
//! so a path-4 key can never leak into a panel, log, or artifact.
//!
//! Exceeds 500 lines (section 501-700 of `docs/CODE_STYLE.md`): the bulk are
//! editorial security tests, pinned on purpose. `scrub_now` caches the
//! snapshot per thread (generation): no lock or clone per line.

use std::cell::RefCell;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use super::error::{take_phase_detail, WizardError};
use super::phase::Stage;

/// Retry command every failure panel carries (graded contract — keep exact).
pub const RETRY_COMMAND: &str = "uvx tepochcalli install --resume";

/// Placeholder standing in for a redacted secret (never the secret itself).
pub(crate) const REDACTED: &str = "[redacted]";

/// Explicit secrets noted in this run (e.g. the path-4 key of the vault, which
/// is not yet known when the log is started). They are read by BOTH log layers
/// — the trail writer (`adapters::logging`) and the
/// `application::failure::write_failure_log` `append` – and live here because
/// the application cannot import adapters. Only names without prefix; the
/// `hf_`/`sk-` patterns are covered by [`scrub_line`] without noting anything.
static NOTED_SECRETS: OnceLock<Mutex<Vec<String>>> = OnceLock::new();

/// Generation of [`NOTED_SECRETS`]: upload with each NEW secret, so that the
/// per-thread caches know when to re-snapshot without a per-line lock.
static SECRETS_GENERATION: AtomicU64 = AtomicU64::new(0);

thread_local! {
    /// Last `(generation, snapshot)` of this thread: the snapshot is
    /// only re-taken when `note_secrets` adds something.
    static SECRET_CACHE: RefCell<(u64, Vec<String>)> = const { RefCell::new((0, Vec::new())) };
}

/// Write down explicit secrets for the writer (idempotent, just add).
pub fn note_secrets(secrets: &[&str]) {
    let slot = NOTED_SECRETS.get_or_init(|| Mutex::new(Vec::new()));
    let mut added = false;
    if let Ok(mut guard) = slot.lock() {
        for secret in secrets {
            if !secret.is_empty() && !guard.iter().any(|known| known == secret) {
                guard.push(secret.to_string());
                added = true;
            }
        }
    }
    if added {
        SECRETS_GENERATION.fetch_add(1, Ordering::Relaxed);
    }
}

/// Copy of the secrets written down so far (empty before writing anything
/// down).
#[must_use]
pub fn snapshot_secrets() -> Vec<String> {
    NOTED_SECRETS
        .get()
        .and_then(|slot| slot.lock().ok())
        .map(|guard| guard.clone())
        .unwrap_or_default()
}

/// Replace every non-empty secret in `text` with `[redacted]`.
#[must_use]
pub fn redact(text: &str, secrets: &[&str]) -> String {
    replace_secrets(text, secrets.iter().copied())
}

/// Body of [`redact`] over any secret iterator (same order and rules).
fn replace_secrets<'a>(text: &str, secrets: impl Iterator<Item = &'a str>) -> String {
    let mut out = text.to_string();
    for secret in secrets {
        if secret.is_empty() {
            continue;
        }
        out = out.replace(secret, REDACTED);
    }
    redact_hf_tokens(&out)
}

/// The HF tokens that the gate returns in its stderr are not in the vault
/// (the wizard only injects them in the child env), so `secrets` does not
/// know about them: they are covered by pattern so that they do not reach
/// the panel or the log (M-1). `hf_xet` and other short library names are
/// not secret: the minimum distinguishes the current token (~34 characters)
/// from the informational prefix.
const HF_TOKEN_MIN_LEN: usize = 16;

fn redact_hf_tokens(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("hf_") {
        out.push_str(&rest[..at]);
        rest = &rest[at + 3..];
        let len = rest.bytes().take_while(u8::is_ascii_alphanumeric).count();
        if len < HF_TOKEN_MIN_LEN {
            out.push_str("hf_");
            continue;
        }
        out.push_str(REDACTED);
        rest = &rest[len..];
    }
    out.push_str(rest);
    out
}

/// SHARED writer for writers (disk and screen): [`redact`] and then the
/// aggressive pattern pass, which covers EVERY occurrence of `hf_` and
/// `sk-` with its token queue — the S7 gate (`grep -E 'hf_[A-Za-z]|sk-'`
/// over log = 0) does not allow even one occurrence, and a diagnostic
/// `hf_xet` or a `disk-space` on the child's stderr would break that gate
/// even if they are not secrets. Panels keep [`redact`] only: their short
/// diagnostics are intentional. Calling here BEFORE touching disk or screen
/// is what makes the trail's `MakeWriter` and the `write_failure_log`
/// `append` write with the SAME logic.
#[must_use]
pub fn scrub_line(text: &str, secrets: &[&str]) -> String {
    scrub_token_patterns(&redact(text, secrets))
}

/// Write with the secrets written down right now. Only screen fallback
/// door (without subscriber) in addition to the trail and the file.
///
/// The snapshot is cached per thread with generation: the `Mutex` and
/// `clone()` of [`NOTED_SECRETS`] only occur when `note_secrets` adds
/// something.
#[must_use]
pub fn scrub_now(text: &str) -> String {
    SECRET_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        let generation = SECRETS_GENERATION.load(Ordering::Relaxed);
        if generation != cache.0 {
            cache.1 = snapshot_secrets();
            cache.0 = generation;
        }
        scrub_token_patterns(&replace_secrets(text, cache.1.iter().map(String::as_str)))
    })
}

/// Caps each `hf_` / `sk-` with its token tail (`[A-Za-z0-9._-]*`).
/// Without a tail (loose prefix) the equal prefix is covered: the gate
/// does not admit a single occurrence.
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

/// Panel heading: names the failed stage (`"install failed (I4)"`).
#[must_use]
pub fn failure_title(phase: Option<Stage>) -> String {
    match phase {
        Some(phase) => format!("install failed ({})", phase.name()),
        None => "install failed".to_string(),
    }
}

/// Panel body: failed phase, cause (`context` + typed error), `E_*` where the
/// contract defines one, the retry command, and the log path — redacted.
#[must_use]
pub fn failure_body(
    context: &str,
    phase: Option<Stage>,
    err: WizardError,
    log_path: &Path,
    secrets: &[&str],
) -> String {
    let mut body = String::new();
    push_phase(&mut body, phase);
    body.push_str("cause: ");
    body.push_str(context);
    body.push_str(": ");
    body.push_str(&err.to_string());
    body.push('\n');
    append_phase_detail(&mut body);
    if let Some(code) = err.e_star() {
        body.push_str("code: ");
        body.push_str(code);
        body.push('\n');
    }
    // R-offline-3: after a deliberate cancellation the corrective action is
    // not to retry, but to confirm that the workspace was left intact.
    if err == WizardError::UserAborted {
        body.push_str("status: cancelled by the user — undoing the applied changes\n");
    } else {
        body.push_str("retry: ");
        body.push_str(RETRY_COMMAND);
        body.push('\n');
    }
    push_log(&mut body, log_path);
    redact(&body, secrets)
}

/// Panel of a USO failure (`--non-interactive` without the required flag):
/// no one canceled anything, so the cause is not the `UserAborted` Display
/// ("cancelled by user" would be a lie), there is no `status:` or `retry:`
/// line and the corrective action is to pass the missing flag.
///
/// The cause is `{command}: {context}` (the `context` arrives WITHOUT a
/// command prefix): the caller already carries the typed err for the
/// exit code.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn failure_body_usage(
    command: &str,
    missing: &str,
    usage: &str,
    context: &str,
    phase: Option<Stage>,
    log_path: &Path,
    secrets: &[&str],
) -> String {
    let mut body = String::new();
    push_phase(&mut body, phase);
    body.push_str("cause: ");
    body.push_str(command);
    body.push_str(": ");
    body.push_str(context);
    body.push('\n');
    body.push_str("missing: ");
    body.push_str(missing);
    body.push('\n');
    body.push_str("usage: ");
    body.push_str(usage);
    body.push('\n');
    push_log(&mut body, log_path);
    redact(&body, secrets)
}

/// `phase:` line — only when the failed stage is known.
fn push_phase(out: &mut String, phase: Option<Stage>) {
    if let Some(phase) = phase {
        out.push_str("phase: ");
        out.push_str(phase.name());
        out.push('\n');
    }
}

/// `status:` + `detail:` with the REAL verdict of the thread that failed (a
/// single bearer read). Without a carrier, no line is invented: the panel
/// only publishes what the child or the parser left behind.
pub fn append_phase_detail(out: &mut String) {
    let Some(detail) = take_phase_detail() else {
        return;
    };
    out.push_str("status: ");
    out.push_str(&detail.status);
    out.push('\n');
    if detail.tail.is_empty() {
        return;
    }
    for (index, line) in detail.tail.lines().enumerate() {
        out.push_str(if index == 0 { "detail: " } else { "  " });
        out.push_str(line);
        out.push('\n');
    }
}

/// `log:` line — the panel always names the file it wrote.
fn push_log(out: &mut String, log_path: &Path) {
    out.push_str("log: ");
    out.push_str(&log_path.to_string_lossy());
    out.push('\n');
}

#[cfg(test)]
mod tests {
    //! Tier 1: `redact` is a security boundary (no path-4 key may reach a panel,
    //! log or artifact) and the panel text is the graded contract, so both are
    //! pinned here rather than through the CLI.

    use super::{failure_body, failure_body_usage, failure_title, redact, RETRY_COMMAND};
    use crate::domain::error::{stash_phase_detail, status_label, take_phase_detail};
    use crate::domain::{Stage, WizardError};
    use std::path::Path;

    const SECRET: &str = "sk-live-3f8a-path4-secret";
    const OTHER_SECRET: &str = "hf_OTHER-9f8a2c";

    #[test]
    fn redact_ignores_an_empty_secret_instead_of_shredding_the_text() {
        // `str::replace("")` splices the placeholder between every character;
        // an unset key (menu path 1/2/5) is exactly that empty string.
        assert_eq!(
            redact("uvx tepochcalli install", &[""]),
            "uvx tepochcalli install"
        );
    }

    #[test]
    fn redact_replaces_every_occurrence_of_a_repeated_secret() {
        let text = format!("key={SECRET} again={SECRET}");
        let out = redact(&text, &[SECRET]);
        assert!(!out.contains(SECRET), "secret survived: {out}");
        assert_eq!(out, "key=[redacted] again=[redacted]");
        assert_eq!(out.matches("[redacted]").count(), 2, "both copies: {out}");
    }

    #[test]
    fn redact_leaves_text_without_the_secret_untouched() {
        assert_eq!(redact("nothing to hide", &[SECRET]), "nothing to hide");
    }

    /// La caché por hebra no congela los secretos: uno anotado DESPUÉS de la
    /// primera línea se redacta desde la siguiente (la clave path-4 se conoce
    /// cuando el log ya lleva rato escribiendo).
    #[test]
    fn scrub_now_redacts_a_secret_noted_after_the_first_line() {
        use super::{note_secrets, scrub_now};

        const LATE: &str = "clave-path4-tardia-4f8a";
        let line = format!("api_key={LATE}");
        assert_eq!(scrub_now(&line), line, "aún no anotada: no se inventa");
        note_secrets(&[LATE]);
        assert_eq!(scrub_now(&line), "api_key=[redacted]");
        assert_eq!(
            scrub_now("hf_xet"),
            "[redacted]",
            "el pase de patrones sigue"
        );
    }

    #[test]
    fn redact_scrubs_several_secrets_and_leaves_no_fragment_behind() {
        let text = format!("a={SECRET} b={OTHER_SECRET} c={SECRET}");
        let out = redact(&text, &[SECRET, OTHER_SECRET, ""]);
        for secret in [SECRET, OTHER_SECRET] {
            assert!(!out.contains(secret), "{secret} survived: {out}");
        }
        assert_eq!(out.matches("[redacted]").count(), 3, "{out}");
    }

    #[test]
    fn redact_scrubs_a_secret_embedded_in_json_or_a_path() {
        // The shapes that actually leak: `opencode.json` and a log path.
        let json = format!("{{\"api_key\": \"{SECRET}\"}}");
        assert_eq!(
            redact(&json, &[SECRET]),
            "{\"api_key\": \"[redacted]\"}",
            "JSON arm must not keep the key"
        );
        let path = format!("/tmp/state/{SECRET}/install.log");
        let out = redact(&path, &[SECRET]);
        assert!(!out.contains(SECRET), "path leaked: {out}");
        assert_eq!(out, "/tmp/state/[redacted]/install.log");
    }

    /// M-1: el `HF_TOKEN` se inyecta en el hijo del gate, no se lee del vault:
    /// `redact` debe cubrirlo por patrón aunque `secrets` esté vacío.
    #[test]
    fn redact_scrubs_an_unknown_hf_token_from_a_gate_stderr() {
        let token = "hf_aBcDeF1234567890XyZ";
        let body = failure_body(
            &format!("hf_xet: auth failed with {token}"),
            Some(Stage::I2),
            WizardError::Timeout,
            Path::new("/tmp/state/install.log"),
            &[],
        );
        assert!(!body.contains(token), "token del gate filtrado: {body}");
        assert!(body.contains("[redacted]"), "{body}");
        assert!(body.contains("gate timeout after 900 s"), "{body}");
        assert!(
            body.contains("hf_xet: auth failed"),
            "un prefijo corto es diagnóstico, no un secreto: {body}"
        );
    }

    #[test]
    fn title_names_the_phase_only_when_one_is_known() {
        assert_eq!(failure_title(None), "install failed");
        for phase in Stage::all() {
            let title = failure_title(Some(phase));
            assert_eq!(title, format!("install failed ({})", phase.name()));
        }
    }

    #[test]
    fn body_without_phase_omits_the_phase_line_but_keeps_the_contract() {
        let body = failure_body(
            "install: path 4",
            None,
            WizardError::ApiAuth,
            Path::new("/tmp/state/install-1.log"),
            &[],
        );
        assert!(!body.contains("phase:"), "no phase was known: {body}");
        assert!(
            body.contains("cause: install: path 4: API key rejected"),
            "cause line must carry context + typed error: {body}"
        );
        assert!(body.contains("code: E_API_AUTH"), "{body}");
        assert!(body.contains(RETRY_COMMAND), "{body}");
        assert!(body.contains("log: /tmp/state/install-1.log"), "{body}");
    }

    #[test]
    fn body_for_user_aborted_states_the_cancellation_and_skips_retry() {
        // R-offline-3 (T16): retrying is not the fix after a deliberate
        // cancel; the panel states the workspace is untouched instead.
        let body = failure_body(
            "install: cancelled",
            Some(Stage::I2),
            WizardError::UserAborted,
            Path::new("/tmp/state/install-4.log"),
            &[],
        );
        assert!(
            body.contains("status: cancelled by the user — undoing the applied changes"),
            "{body}"
        );
        assert!(
            !body.contains("as it was"),
            "el panel no puede afirmar un resultado que no midió: {body}"
        );
        assert!(!body.contains("retry:"), "{body}");
        assert!(body.contains("log: /tmp/state/install-4.log"), "{body}");
    }

    /// P0-1: la línea de cancelación es progresiva — dice lo que se está
    /// haciendo, no lo que (quizá) se logró.
    #[test]
    fn cancel_panel_never_claims_the_workspace_was_restored() {
        let body = failure_body(
            "install: cancelled",
            Some(Stage::I2),
            WizardError::UserAborted,
            Path::new("/tmp/state/install-4.log"),
            &[],
        );
        assert!(
            !body.contains("as it was"),
            "afirmación no medida en el panel: {body}"
        );
        assert!(body.contains("undoing the applied changes"), "{body}");
    }

    /// Hueco #10a(a) — panel con fase AUSENTE (`phase: None`) y cancelación:
    /// la única combinación que ningún test cubría (los existentes llevan
    /// `Some(I2)` o `Some(I5)`).
    ///
    /// El contexto es de una cancelación GENUINA (I2): el `vault selection
    /// failed` headless ya no pasa por `failure_body` (es un fallo de uso —
    /// `failure_body_usage`, #10b), y fijarlo aquí acoplaba el shape de
    /// cancelación a un caso que ya no lo es.
    ///
    /// Regresión que detecta: si el bloque `if let Some(phase)` emitiera la
    /// línea `phase:` igualmente (o la rama `UserAborted` exigiera una fase
    /// conocida para mostrar el `estado:`/ocultar el `retry:`), el test sale
    /// en rojo. `log:` debe seguir: el panel siempre nombra su fichero.
    #[test]
    fn body_without_phase_and_user_aborted_states_the_cancel_without_retry() {
        let body = failure_body(
            "install: phase I2 failed",
            None,
            WizardError::UserAborted,
            Path::new("/tmp/state/install-0.log"),
            &[],
        );
        assert!(
            !body.contains("phase:"),
            "sin fase conocida no hay línea phase: {body}"
        );
        assert!(
            body.contains("status: cancelled by the user — undoing the applied changes"),
            "{body}"
        );
        assert!(!body.contains("retry:"), "{body}");
        assert!(body.contains("log: /tmp/state/install-0.log"), "{body}");
    }

    /// Hueco #10a(b) — panel con fase AUSENTE y un fallo REAL: el contrato
    /// de reintento no depende de conocer la fase.
    ///
    /// Regresión que detecta: si el `retry:` se condicionara a
    /// `phase.is_some()` (o desapareciera al omitir la línea `phase:`), el
    /// test sale en rojo. `NetDownload` no lleva `E_*`, así que solo caben
    /// `cause:` + `retry:` + `log:`.
    #[test]
    fn body_without_phase_keeps_the_retry_command_for_a_real_failure() {
        let body = failure_body(
            "install: phase I4 failed",
            None,
            WizardError::NetDownload,
            Path::new("/tmp/state/install-0.log"),
            &[],
        );
        assert!(
            !body.contains("phase:"),
            "sin fase conocida no hay línea phase: {body}"
        );
        let expected_retry = format!("retry: {RETRY_COMMAND}");
        assert!(
            body.contains(expected_retry.as_str()),
            "un fallo real reintenta aunque no se sepa la fase: {body}"
        );
        assert!(!body.contains("status: cancelled"), "{body}");
        assert!(body.contains("log: /tmp/state/install-0.log"), "{body}");
    }

    #[test]
    fn body_with_phase_names_it_and_skips_the_code_line_without_e_star() {
        let body = failure_body(
            "install: phase I5 failed",
            Some(Stage::I5),
            WizardError::Internal,
            Path::new("/tmp/state/install-2.log"),
            &[],
        );
        assert!(body.starts_with("phase: I5\n"), "{body}");
        assert!(body.contains("internal wizard error"), "{body}");
        assert!(
            !body.contains("code:"),
            "`Internal` has no E_* equivalent, so no code line: {body}"
        );
    }

    #[test]
    fn body_redacts_a_secret_from_the_context_and_the_log_path() {
        let context = format!("config rejected {SECRET}");
        let log = format!("/tmp/state/{SECRET}/install-3.log");
        let body = failure_body(
            &context,
            Some(Stage::I2),
            WizardError::ApiAuth,
            Path::new(&log),
            &[SECRET],
        );
        assert!(
            !body.contains(SECRET),
            "secret leaked into the panel: {body}"
        );
        assert!(body.contains("[redacted]"), "{body}");
        assert!(body.contains("code: E_API_AUTH"), "{body}");
    }

    /// #10b / P0-2 — panel de USO: un flag ausente en `--non-interactive` es
    /// un fallo de uso, NO una cancelación. Fija el shape completo con y sin
    /// fase: `falta:` + `uso:` como acción correctiva, nunca `estado:`,
    /// nunca el Display `cancelled by user` de `UserAborted` (nadie canceló)
    /// y nunca `retry:` (--resume no arregla un flag ausente).
    #[test]
    fn body_usage_names_the_missing_flag_and_never_claims_a_cancel() {
        let log = Path::new("/tmp/state/install-9.log");
        for (phase, has_phase) in [(None, false), (Some(Stage::I1), true)] {
            let body = failure_body_usage(
                "tepochcalli",
                "--vault <directory>",
                "tepochcalli --vault <directory> --non-interactive <subcommand>",
                "vault selection failed",
                phase,
                log,
                &[],
            );
            assert_eq!(
                body.contains("phase:"),
                has_phase,
                "la línea phase: solo con fase conocida: {body}"
            );
            assert!(
                body.contains("cause: tepochcalli: vault selection failed"),
                "cause = command: context (sin el Display del err): {body}"
            );
            assert!(body.contains("missing: --vault <directory>"), "{body}");
            assert!(
                body.contains(
                    "usage: tepochcalli --vault <directory> --non-interactive <subcommand>"
                ),
                "{body}"
            );
            assert!(!body.contains("status:"), "{body}");
            assert!(!body.contains("cancelled by user"), "{body}");
            assert!(!body.contains(RETRY_COMMAND), "{body}");
            assert!(!body.contains("retry:"), "{body}");
            assert!(body.contains("log: /tmp/state/install-9.log"), "{body}");
        }
    }

    /// El contexto de USO también se redacta: la clave path-4 puede viajar
    /// en cualquier string del panel, esté o no en un fallo de uso.
    #[test]
    fn body_usage_redacts_the_context() {
        let context = format!("vault selection failed {SECRET}");
        let body = failure_body_usage(
            "tepochcalli",
            "--vault <directory>",
            "tepochcalli --vault <directory> --non-interactive <subcommand>",
            &context,
            None,
            Path::new("/tmp/state/install-9.log"),
            &[SECRET],
        );
        assert!(!body.contains(SECRET), "secret leaked: {body}");
        assert!(body.contains("[redacted]"), "{body}");
    }

    /// El portador de fase: el panel publica el status crudo y la cola real
    /// del stderr (traceback incluido) y lo hace UNA sola vez.
    #[test]
    fn body_publishes_the_real_status_and_the_stderr_tail_once() {
        let _ = take_phase_detail();
        stash_phase_detail(
            status_label(1),
            "Traceback (most recent call last):\n  File \"app.py\", line 342\nRuntimeError: boom",
        );
        let body = failure_body(
            "install: phase I5 failed",
            Some(Stage::I5),
            WizardError::PhaseFailed,
            Path::new("/tmp/state/install-2.log"),
            &[],
        );
        assert!(body.contains("status: exit 1"), "{body}");
        assert!(
            body.contains("detail: Traceback (most recent call last):"),
            "{body}"
        );
        assert!(
            body.contains("  File \"app.py\", line 342"),
            "las líneas siguientes se indentan: {body}"
        );
        assert!(body.contains("RuntimeError: boom"), "{body}");

        // Una sola lectura del portador: el panel siguiente no lo repite.
        let second = failure_body(
            "install: phase I5 failed",
            Some(Stage::I5),
            WizardError::PhaseFailed,
            Path::new("/tmp/state/install-2.log"),
            &[],
        );
        assert!(!second.contains("detail:"), "{second}");
        assert!(!second.contains("status:"), "{second}");
    }

    /// Sin portador no se inventa ninguna línea: el panel solo publica lo que
    /// el hijo o el parser dejaron.
    #[test]
    fn body_without_a_carrier_invents_no_status_line() {
        let _ = take_phase_detail();
        let body = failure_body(
            "install: phase I4 failed",
            Some(Stage::I4),
            WizardError::NetDownload,
            Path::new("/tmp/state/install-3.log"),
            &[],
        );
        assert!(!body.contains("status:"), "{body}");
        assert!(!body.contains("detail:"), "{body}");
    }

    /// El detalle se redacta como el resto del cuerpo: un token HF dentro del
    /// stderr del hijo no puede llegar al panel ni al log.
    #[test]
    fn the_stderr_tail_is_redacted_too() {
        let token = "hf_aBcDeF1234567890XyZ";
        let _ = take_phase_detail();
        stash_phase_detail(status_label(1), &format!("ValueError: bad token {token}"));
        let body = failure_body(
            "install: phase I2 failed",
            Some(Stage::I2),
            WizardError::PhaseFailed,
            Path::new("/tmp/state/install-4.log"),
            &[],
        );
        assert!(!body.contains(token), "token filtrado: {body}");
        assert!(body.contains("ValueError: bad token"), "{body}");
    }

    #[test]
    fn the_status_label_separates_an_exit_code_from_a_signal() {
        assert_eq!(status_label(1), "exit 1");
        assert_eq!(status_label(0), "exit 0");
        assert_eq!(status_label(-1), "killed by a signal (no exit code)");
    }
}
