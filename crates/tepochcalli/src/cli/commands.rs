//! `config embedder` (T16), `reindex` (T17), `uninstall` (T17/H8) and
//! `update` (H7): the non-install commands, flag parsing and typed exits.

use std::path::Path;

use tepochcalli::adapters::std_proc::SigintGuard;
use tepochcalli::adapters::{
    embedded_payload_dir, HeadlessUi, LocalPayload, ReleasePayload, StdCommandRunner, SysHostProbe,
    TtyUi, UreqHttpClient,
};
use tepochcalli::application::text::or_fallback;
use tepochcalli::application::{
    embedder_menu::preselect_model, installed_version, resolve_vault_dir, run_reindex_with_cancel,
    run_swap, run_uninstall_with_cancel, run_update_with_cancel, SwapDeps, SwapOptions, UpdateDeps,
};
use tepochcalli::domain::{CancelToken, WizardError};
use tepochcalli::ports::{HttpClient, PayloadSource, Ui};

use super::cancel_aware::{CancelAwareHttp, CancelAwareProc};
use super::flags::{parse_flags, tty_ok, FlagSpec};
use super::install::{validate_model_flags, validate_payload_flags};
use super::report::{
    report_cancel, report_failure, report_maintenance_failure, report_usage_failure,
};

const SWAP_SPEC: FlagSpec = FlagSpec {
    prefix: "config embedder",
    help_command: "config embedder",
    takes_value: &["--vault", "--model", "--revision"],
    boolean: &["--non-interactive", "--confirm", "--keep-previous"],
};

const REINDEX_SPEC: FlagSpec = FlagSpec {
    prefix: "reindex",
    help_command: "reindex",
    takes_value: &["--vault"],
    boolean: &["--non-interactive", "--confirm"],
};

const REMOVE_SPEC: FlagSpec = FlagSpec {
    prefix: "remove",
    help_command: "remove",
    takes_value: &["--vault"],
    boolean: &["--non-interactive", "--confirm"],
};

const UPDATE_SPEC: FlagSpec = FlagSpec {
    prefix: "update",
    help_command: "update",
    takes_value: &["--vault", "--payload", "--payload-url", "--payload-sha256"],
    boolean: &["--non-interactive"],
};

/// One vault resolver for every non-install command: `--vault` wins, absent
/// means the process cwd. Only a genuine abort is a usage failure; a typed
/// filesystem failure (an unreadable cwd) is a maintenance failure.
pub(crate) fn resolve_vault_or_report(
    ui: &dyn Ui,
    vault: Option<&str>,
    command: &str,
    usage: &str,
) -> Result<String, u8> {
    let context = format!("{command}: vault selection failed");
    match resolve_vault_dir(ui, vault) {
        Ok(raw) => Ok(raw),
        Err(WizardError::UserAborted) => Err(report_usage_failure(
            ui,
            command,
            None,
            "vault selection failed",
            "--vault <directory>",
            usage,
            WizardError::UserAborted,
            None,
        )),
        Err(err) => Err(report_maintenance_failure(ui, command, &context, err, None)),
    }
}

/// `config embedder` (T16, D8.4): six-step atomic swap on an installed vault —
/// current-state display, el mismo menú V-10 del install, `--confirm` warning,
/// gate + reindex, atomic config/metadata switch, auto-GC unless
/// `--keep-previous`.
pub(crate) fn run_config_embedder(
    args: Vec<&str>,
    stdout: &mut dyn std::io::Write,
    stderr: &mut dyn std::io::Write,
) -> u8 {
    let flags = match parse_flags(&args, &SWAP_SPEC, stdout, stderr) {
        Ok(Some(flags)) => flags,
        Ok(None) => return 0,
        Err(code) => return code,
    };
    let non_interactive = flags.is_set("--non-interactive");
    let confirm = flags.is_set("--confirm");
    let keep_previous = flags.is_set("--keep-previous");
    let vault = flags.value("--vault").map(str::to_string);
    let model = flags.value("--model").map(str::to_string);
    let revision = flags.value("--revision").map(str::to_string);
    // El borde valida `--model`/`--revision` antes de la red: un valor
    // inválido es uso (2), no un error de modelo del gate.
    if let Err(code) = validate_model_flags(
        "config embedder",
        model.as_deref(),
        revision.as_deref(),
        false,
        stderr,
    ) {
        return code;
    }
    // T6 rule: no TTY means no prompts — fail fast instead of hanging.
    if !tty_ok(stderr, non_interactive, "config embedder") {
        return WizardError::UserAborted.exit_code();
    }
    let ui: Box<dyn Ui> = if non_interactive {
        // Non-interactive: la fila 0 de V-10 (CPU). El ID de HuggingFace se
        // teclea en V-11 y un guion no lo inventa: sin respuesta, el swap
        // aborta tipado (41) sin escribir nada — nunca un modelo supuesto.
        // No scripted vault (must come from `--vault`, never a guess).
        Box::new(HeadlessUi::new(
            vec![0].into(),
            std::collections::VecDeque::new(),
        ))
    } else {
        Box::new(TtyUi)
    };
    // Un `--confirm` ausente es uso, no cancelación: sin él `run_swap` no
    // escribe ni descarga, pero el panel debe nombrar el flag (mismo
    // contrato que install/update/uninstall). En interactivo lo explica el
    // propio run_swap antes de abortar.
    if non_interactive && !confirm {
        let _ = report_usage_failure(
            &*ui,
            "config embedder",
            None,
            "missing re-index consent",
            "--confirm",
            "tepochcalli config embedder --vault <directory> --non-interactive --confirm",
            WizardError::UserAborted,
            None,
        );
        // `--confirm` es un gate de USO (como reindex/uninstall = 2); la falta
        // de `--vault` sigue en 41 por #10b.
        return 2;
    }
    let raw = match resolve_vault_or_report(
        &*ui,
        vault.as_deref(),
        "config embedder",
        "tepochcalli config embedder --vault <directory> --non-interactive --confirm",
    ) {
        Ok(raw) => raw,
        Err(code) => return code,
    };
    let path = Path::new(&raw);
    // `--model`: el swap recibe la elección ya decidida (buzón de una sola
    // lectura), con el device configurado o `cpu`; sin menú ni prompt de ID.
    if let Some(model) = model.as_deref() {
        preselect_model(path, model, revision.as_deref(), &SysHostProbe);
    }
    let http = UreqHttpClient::new();
    let proc = StdCommandRunner;
    // Alcance SIGINT del comando: el guard traduce la señal al token PROPIO
    // de este swap (la UI y el watcher del gate/refresh lo sondean). Sin él,
    // Ctrl+C desde el menú moría en el guard del menú y no llegaba al swap.
    let cancel = CancelToken::new();
    let _sigint = SigintGuard::new(&cancel);
    let deps = SwapDeps {
        ui: &*ui,
        host: &SysHostProbe,
        proc: &proc,
        http: &http,
        // El watcher de `Ui::run_cancellable` dispara el token; la UI no decide el resultado.
        cancel: cancel.clone(),
        non_interactive,
    };
    let opts = SwapOptions {
        confirm,
        keep_previous,
    };
    match run_swap(&deps, path, &opts) {
        Ok(report) => {
            let _ = writeln!(
                stdout,
                "embedder: {} (dims {})",
                report.model,
                or_fallback(report.dims)
            );
            0
        }
        Err(WizardError::UserAborted) => report_cancel(&*ui, "config embedder"),
        Err(err) => report_failure(&*ui, None, "config embedder failed", err, Some(path)),
    }
}

/// `reindex` (T17): destructive full rebuild with the current model.
/// `--confirm` is a usage gate, not a prompt: without it nothing is resolved,
/// spawned or written — exit 2 with the reason on stderr.
pub(crate) fn run_reindex_cmd(
    args: Vec<&str>,
    stdout: &mut dyn std::io::Write,
    stderr: &mut dyn std::io::Write,
) -> u8 {
    let flags = match parse_flags(&args, &REINDEX_SPEC, stdout, stderr) {
        Ok(Some(flags)) => flags,
        Ok(None) => return 0,
        Err(code) => return code,
    };
    let non_interactive = flags.is_set("--non-interactive");
    let confirm = flags.is_set("--confirm");
    let vault = flags.value("--vault").map(str::to_string);
    if !confirm {
        let _ = writeln!(
            stderr,
            "reindex: nothing to do without --confirm — a full re-index is destructive \
             (it rebuilds the index with the current model). Re-run with `--confirm` to proceed."
        );
        return 2;
    }
    // T6 rule: no TTY means no prompts — fail fast instead of hanging.
    if !tty_ok(stderr, non_interactive, "reindex") {
        return WizardError::UserAborted.exit_code();
    }
    let ui: Box<dyn Ui> = if non_interactive {
        // `--vault` (when given) overrides the cwd; no answer ever comes
        // from stdin.
        Box::new(HeadlessUi::new(Default::default(), Default::default()))
    } else {
        Box::new(TtyUi)
    };
    let raw = match resolve_vault_or_report(
        &*ui,
        vault.as_deref(),
        "reindex",
        "tepochcalli reindex --vault <directory> --non-interactive --confirm",
    ) {
        Ok(raw) => raw,
        Err(code) => return code,
    };
    let path = Path::new(&raw);
    // Alcance SIGINT del reindex: guard sobre su token propio; el gate y el
    // refresh cancelables lo sondean y el proceso termina con 41, no con 130.
    let cancel = CancelToken::new();
    let _sigint = SigintGuard::new(&cancel);
    match run_reindex_with_cancel(&StdCommandRunner, &*ui, path, &cancel) {
        Ok(report) => {
            let _ = writeln!(
                stdout,
                "reindex: model {} · dims {} · indexed {} ({} ms)",
                report.model,
                or_fallback(report.dims),
                report.indexed,
                report.elapsed_ms
            );
            0
        }
        Err(WizardError::UserAborted) => report_cancel(&*ui, "reindex"),
        Err(err) => report_maintenance_failure(&*ui, "reindex", "reindex failed", err, Some(path)),
    }
}

/// `remove` (H8): remove `.opencode/`, `.tepochcalli/` and `opencode.json` —
/// nothing else (`AGENTS.md`, the notes, the trays, `10-templates/` and
/// `.obsidian/` survive by construction). The managed entries are renamed into
/// `.tepochcalli-staging/` and deleted from there; there is no backup.
/// Idempotent: missing scopes are a no-op `Ok`.
pub(crate) fn run_uninstall_cmd(
    args: Vec<&str>,
    stdout: &mut dyn std::io::Write,
    stderr: &mut dyn std::io::Write,
) -> u8 {
    let flags = match parse_flags(&args, &REMOVE_SPEC, stdout, stderr) {
        Ok(Some(flags)) => flags,
        Ok(None) => return 0,
        Err(code) => return code,
    };
    let non_interactive = flags.is_set("--non-interactive");
    let confirm = flags.is_set("--confirm");
    let vault = flags.value("--vault").map(str::to_string);
    // Gate `--confirm` (patrón reindex, L4-3): sin el flag nada se resuelve
    // ni se borra — el uninstall elimina el payload del harness y el runtime.
    if !confirm {
        let _ = writeln!(
            stderr,
            "remove: nothing to do without --confirm — remove deletes .opencode/, .tepochcalli/ \
             (venv, bin, db, models, tepochcalli.toml) and opencode.json. Re-run with \
             `--confirm` to proceed."
        );
        return 2;
    }
    // T6 rule: no TTY means no prompts — fail fast instead of hanging.
    if !tty_ok(stderr, non_interactive, "uninstall") {
        return WizardError::UserAborted.exit_code();
    }
    let ui: Box<dyn Ui> = if non_interactive {
        // Same contract as `reindex`: the flag overrides, absence uses cwd.
        Box::new(HeadlessUi::new(Default::default(), Default::default()))
    } else {
        Box::new(TtyUi)
    };
    let raw = match resolve_vault_or_report(
        &*ui,
        vault.as_deref(),
        "uninstall",
        "tepochcalli uninstall --vault <directory> --non-interactive --confirm",
    ) {
        Ok(raw) => raw,
        Err(code) => return code,
    };
    let path = Path::new(&raw);
    // Alcance SIGINT del remove: renombrar al staging y borrarlo sondean este
    // token; un Ctrl+C sale 41 y deja el staging para la corrida siguiente.
    let cancel = CancelToken::new();
    let _sigint = SigintGuard::new(&cancel);
    match run_uninstall_with_cancel(&*ui, path, &cancel) {
        Ok(report) => {
            if report.removed {
                let _ = writeln!(
                    stdout,
                    "remove: removed .opencode/, .tepochcalli/ and opencode.json from {} \
                     (no backup; AGENTS.md and your notes were not touched)",
                    path.display()
                );
            } else {
                let _ = writeln!(
                    stdout,
                    "remove: nothing to remove (no .opencode/, .tepochcalli/ or opencode.json)"
                );
            }
            0
        }
        Err(WizardError::UserAborted) => report_cancel(&*ui, "remove"),
        Err(err) => report_maintenance_failure(&*ui, "remove", "remove failed", err, Some(path)),
    }
}

/// `update` (H7): backup the 2 configs (U1), merge opencode.json (U2),
/// publish the 2 managed trees by `rename` (U3), repair the venv behind the
/// V-19 gate (U4) and sync deps (U5). The payload is
/// resolved like `install` (`--payload` → `--payload-url`+sha → the payload
/// embedded in the wheel).
pub(crate) fn run_update_cmd(
    args: Vec<&str>,
    stdout: &mut dyn std::io::Write,
    stderr: &mut dyn std::io::Write,
) -> u8 {
    let flags = match parse_flags(&args, &UPDATE_SPEC, stdout, stderr) {
        Ok(Some(flags)) => flags,
        Ok(None) => return 0,
        Err(code) => return code,
    };
    let non_interactive = flags.is_set("--non-interactive");
    let vault = flags.value("--vault").map(str::to_string);
    let payload = flags.value("--payload").map(str::to_string);
    let payload_url = flags.value("--payload-url").map(str::to_string);
    let payload_sha256 = flags.value("--payload-sha256").map(str::to_string);
    if let Err(code) = validate_payload_flags(
        "update",
        payload.as_deref(),
        payload_url.as_deref(),
        payload_sha256.as_deref(),
        stderr,
    ) {
        return code;
    }
    // T6 rule: no TTY means no prompts — fail fast instead of hanging.
    if !tty_ok(stderr, non_interactive, "update") {
        return WizardError::UserAborted.exit_code();
    }
    let ui: Box<dyn Ui> = if non_interactive {
        Box::new(HeadlessUi::new(Default::default(), Default::default()))
    } else {
        Box::new(TtyUi)
    };
    let raw = match resolve_vault_or_report(
        &*ui,
        vault.as_deref(),
        "update",
        "tepochcalli update --vault <directory> --non-interactive",
    ) {
        Ok(raw) => raw,
        Err(code) => return code,
    };
    let path = Path::new(&raw);
    // H7 actualiza un workspace ya instalado (misma verdad que el menú H5:
    // `.tepochcalli/pyproject.toml` con `[project] version`); sin él no hay nada
    // que actualizar y el update NO siembra payload (eso es `install`).
    if installed_version(path).is_none() {
        let _ = writeln!(
            stderr,
            "update: no installation in {} — run `tepochcalli install` first \
             (update only upgrades an installed workspace).",
            path.display()
        );
        return 2;
    }
    let source: Box<dyn PayloadSource> = match (payload, payload_url, payload_sha256) {
        (Some(dir), None, None) => Box::new(LocalPayload::new(Path::new(&dir))),
        (None, Some(url), Some(sha)) => {
            // R-offline-1 (T13): el override es el único camino que llegaría
            // al write sin sonda; el default embebido y `--payload` son locales.
            if let Err(err) = UreqHttpClient::new().probe(&url) {
                return report_maintenance_failure(
                    &*ui,
                    "update",
                    "update: no network (preflight)",
                    err,
                    Some(path),
                );
            }
            Box::new(ReleasePayload::new(&url, &sha))
        }
        (None, None, None) => match embedded_payload_dir() {
            Ok(dir) => Box::new(LocalPayload::new(&dir)),
            Err(err) => {
                return report_maintenance_failure(
                    &*ui,
                    "update",
                    "update: embedded payload corrupt",
                    err,
                    Some(path),
                );
            }
        },
        // Unreachable: `validate_payload_flags` rejects half/conflicting sets.
        _ => return 2,
    };
    // Alcance SIGINT del update: el staging y la publicación sondean este
    // token; Ctrl+C descarta el staging, restaura los 2 configs desde el
    // backup U1 y sale 41.
    let cancel = CancelToken::new();
    let _sigint = SigintGuard::new(&cancel);
    // U4/U5 corren `uv` con el token compartido (corte con kill, patrón I5).
    let runner = StdCommandRunner;
    let http = UreqHttpClient::new();
    let aware_proc = CancelAwareProc {
        inner: &runner,
        cancel: &cancel,
        vault: path,
    };
    let aware_http = CancelAwareHttp {
        inner: &http,
        cancel: &cancel,
    };
    let deps = UpdateDeps {
        proc: &aware_proc,
        http: &aware_http,
        non_interactive,
    };
    match run_update_with_cancel(&*source, &*ui, path, &deps, &cancel) {
        Ok(report) => {
            let backup = report
                .backup
                .as_ref()
                .map(|dir| dir.display().to_string())
                .unwrap_or_else(|| "(no previous configurations)".to_string());
            let _ = writeln!(
                stdout,
                "update: {} files published by staging + rename in {} (backup: {})",
                report.written,
                path.display(),
                backup
            );
            0
        }
        Err(WizardError::UserAborted) => report_cancel(&*ui, "update"),
        Err(err) => report_maintenance_failure(&*ui, "update", "update failed", err, Some(path)),
    }
}
