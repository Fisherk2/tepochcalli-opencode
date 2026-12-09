//! Contrato de salida S7 (regresión TDD 2026-12-08): el flush del log
//! documentado en `main.rs`/`adapters::logging` debe ocurrir también en
//! salidas ≠ 0.
//!
//! `std::process::exit` no ejecuta destructores, así que el `WorkerGuard`
//! solo vuelca su buffer si `main` suelta el guard ANTES de salir. El test
//! es estructural A PROPOSITO: en tracing-appender 0.2.5 el worker escribe
//! apenas despierta (racer de microsegundos contra el exit), así que
//! asertar «última línea del trail presente en el archivo tras un exit ≠ 0»
//! sería rojo/verde aleatorio; el orden en la fuente es el contrato
//! observable y determinista. Un `main` que devuelva `ExitCode` sin
//! `process::exit` también cumple (los destructores corren por scope).
//!
//! Tier: `int_*` — sin proceso hijo.

const MAIN_SRC: &str = include_str!("../src/main.rs");

/// Byte offset de la primera aparición de `needle` en código (ignora líneas
/// de comentario: la documentación de `main` cita `std::process::exit`).
fn code_offset(needle: &str) -> Option<usize> {
    let mut offset = 0;
    for line in MAIN_SRC.split_inclusive('\n') {
        if !line.trim_start().starts_with("//") {
            if let Some(at) = line.find(needle) {
                return Some(offset + at);
            }
        }
        offset += line.len();
    }
    None
}

#[test]
fn main_suelta_el_guard_de_log_antes_de_process_exit() {
    // Sin `process::exit` no hay atajo que salte destructores: el drop por
    // scope al salir de `main` ya garantiza el flush.
    let Some(exit_at) = code_offset("std::process::exit") else {
        return;
    };
    let init_line = MAIN_SRC
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .find(|line| line.contains("init_logging()"))
        .expect("main inicializa el log por niveles (S7)");
    // El binding al que se ata el guard (`let logging =` / `let _logging =`).
    let binding = init_line
        .trim_start()
        .strip_prefix("let ")
        .and_then(|rest| rest.split_once(" ="))
        .map(|(name, _)| name.trim())
        .expect("init_logging se ata a un binding nombrado para poder soltarlo");
    let drop_marker = format!("drop({binding})");
    let drop_at = code_offset(&drop_marker)
        .unwrap_or_else(|| panic!("main debe soltar el guard explícitamente: {drop_marker}"));
    assert!(
        drop_at < exit_at,
        "el drop del guard de log debe ir ANTES de process::exit (flush en salidas != 0)"
    );
}
