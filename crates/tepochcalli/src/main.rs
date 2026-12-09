//! `tepochcalli` entrypoint: hand-rolled argv dispatch (no clap until T6).
//!
//! With no subcommand it opens the H5 menu (`run_home_cmd`), which routes
//! each button to the use-case below. `install` runs the preamble (prereqs +
//! vault dir) for real + I1 payload union and `mcp.servers` merge (MODEL_DIR
//! first) + I2 model download via the HF CLI + I3 `tepochcalli.toml` +
//! I4 dependency gate (V-19), `uv` bootstrap and venv + I5 deps, `test-embed`
//! gate, `index-meta.json` with `revision` and structural verification.
//! verification with no Python; `config embedder` runs change C1–C3 /
//! delete D1–D3 with accumulation (ADR-023 §4.5, no auto-GC); `reindex --confirm` rebuilds the index (T17), `update` stages and
//! publishes the payload scopes with `rename` (ADR-022) and `remove` renames
//! the managed entries into the staging dir before deleting it.
//!
//! The command implementations live in the binary-private `cli/` modules
//! (usage/report/install/install_phases/commands); the `application::*`
//! public exports are untouched.

mod cli;

use std::process::ExitCode;

use cli::{
    bare_config, print_help, print_version, run_config_embedder, run_home_cmd, run_install,
    run_reindex_cmd, run_uninstall_cmd, run_update_cmd, unknown,
};

/// Pure dispatch over argv (sans program name); returns the exit code.
/// No subcommand (nothing at all, or only flags) opens the H5 menu; `--help`,
/// `--version` and every subcommand keep their previous behavior.
fn run(args: &[String], stdout: &mut dyn std::io::Write, stderr: &mut dyn std::io::Write) -> u8 {
    let Some(first) = args.first().map(String::as_str) else {
        return run_home_cmd(Vec::new(), stdout, stderr);
    };
    let mut it = args[1..].iter().map(String::as_str);
    match first {
        "--help" => {
            print_help(stdout, None);
            0
        }
        "--version" => {
            print_version(stdout);
            0
        }
        "install" => run_install(it.collect(), stdout, stderr),
        "update" => run_update_cmd(it.collect(), stdout, stderr),
        "reindex" => run_reindex_cmd(it.collect(), stdout, stderr),
        "remove" => run_uninstall_cmd(it.collect(), stdout, stderr),
        "uninstall" | "desinstall" => {
            let _ = writeln!(
                stderr,
                "AVISO: `{first}` está deprecado; usa `tepochcalli remove`. \
                 Los alias `uninstall`/`desinstall` expiran en la versión estable 0.1.0."
            );
            run_uninstall_cmd(it.collect(), stdout, stderr)
        }
        "config" => match it.next() {
            None => bare_config(stderr),
            Some("--help") => {
                print_help(stdout, Some("config"));
                0
            }
            Some("--version") => {
                print_version(stdout);
                0
            }
            Some("embedder") => run_config_embedder(it.collect(), stdout, stderr),
            Some(sub) => {
                let _ = writeln!(stderr, "config: unknown subcommand: {sub}");
                bare_config(stderr)
            }
        },
        // Flags with no subcommand are the menu's own options
        // (`tepochcalli --non-interactive --vault …`), never a usage error.
        flag if flag.starts_with('-') => {
            run_home_cmd(args.iter().map(String::as_str).collect(), stdout, stderr)
        }
        other => unknown(stderr, other),
    }
}

fn main() -> ExitCode {
    // S7: log por niveles desde el arranque (archivo + trail). El guard se
    // suelta explícitamente antes de devolver el código: el `WorkerGuard`
    // vuelca su buffer también en salidas ≠ 0 (flush documentado en
    // `adapters::logging::LoggingGuard`). Devolver `ExitCode` —sin
    // `process::exit`— deja UNA sola ruta de salida y ejecuta destructores.
    let logging = tepochcalli::adapters::logging::init_logging();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = run(&args, &mut std::io::stdout(), &mut std::io::stderr());
    drop(logging);
    ExitCode::from(code)
}
