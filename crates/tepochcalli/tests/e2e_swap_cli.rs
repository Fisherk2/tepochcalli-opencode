//! `config embedder` sobre el binario real: contrato de `--vault` (GAP 12).
//!
//! Único target del split del swap con spawn: el resto quedó en `int_swap_*`.
//! El hijo nace con la red tirada (ver `run_embedder_cli`).

mod common;

use std::path::Path;

use common::swap_support::{assert_zero_state, installed_vault, snapshot};

/// Spawn del binario real `config embedder` con `args` y el state home de
/// prueba (las 3 variantes del contrato `--vault` lo comparten).
///
/// El hijo nace con la red TIRADA: `ureq` lee el proxy del env
/// (`Proxy::try_from_env`, `ALL_PROXY` primero), el puerto es un loopback
/// cerrado y `NO_PROXY` se retira. Desde la retirada del catálogo (ADR-020,
/// enmienda 2026-12-03) `--non-interactive` no puede teclear el ID de V-11,
/// así que el guion se agota en el input (41) antes de cualquier red: el test
/// sigue siendo determinista con o sin red, y el proxy muerto queda como
/// segunda barrera para el día que exista un `--model`.
fn run_embedder_cli(state: &Path, args: &[String]) -> std::process::Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_tepochcalli"))
        .args(args)
        .env("XDG_STATE_HOME", state)
        .env("LOCALAPPDATA", state)
        .env("ALL_PROXY", "http://127.0.0.1:1")
        .env("HTTPS_PROXY", "http://127.0.0.1:1")
        .env_remove("NO_PROXY")
        .env_remove("no_proxy")
        .stdin(std::process::Stdio::null())
        .output()
        .expect("spawn binary")
}

/// GAP 12: `config embedder` comparte el contrato de `--vault` con el resto de
/// subcomandos — `--vault X` ≡ `--vault=X`, y un `--vault` sin valor es error
/// de uso (exit 2) sin efectos.
///
/// Hermeticidad: `--non-interactive` responde la fila CPU de V-10 y no puede
/// teclear el ID de HuggingFace de V-11 (no hay `--model`), así que el guion se
/// agota con `UserAborted` (41) ANTES de cualquier red, gate o escritura. Ese
/// aborto es la misma salida que un vault sin resolver, así que el
/// discriminador es el panel: «config embedder: operación cancelada» prueba que
/// `--vault` resolvió el directorio y el swap corrió; «vault selection failed»
/// sería el flag ignorado.
///
/// Regresión que detecta: si el flag dejara de resolverse, aparecería el panel
/// de selección de vault y cambiaría el texto de stderr.
#[test]
fn config_embedder_accepts_both_vault_forms_and_rejects_valueless_flag() {
    let state = tempfile::tempdir().expect("state home fixture");
    for form in ["--vault", "--vault="] {
        let vault = installed_vault();
        let path = vault.path().to_str().expect("utf8 tmp").to_string();
        let mut args: Vec<String> = ["config", "embedder", "--non-interactive", "--confirm"]
            .iter()
            .map(|s| (*s).to_string())
            .collect();
        if form == "--vault" {
            args.push("--vault".to_string());
            args.push(path);
        } else {
            args.push(format!("--vault={path}"));
        }
        let out = run_embedder_cli(state.path(), &args);
        let stderr = String::from_utf8_lossy(&out.stderr);
        // Sin `--model`, el guion headless no puede teclear el ID: 41 tipado.
        assert_eq!(out.status.code(), Some(41), "args {args:?}:\n{stderr}");
        assert!(
            stderr.contains("config embedder: operation cancelled")
                && stderr.contains("nothing was modified"),
            "el swap debe haber corrido con el vault del flag, args {args:?}:\n{stderr}"
        );
        assert!(
            !stderr.contains("vault selection failed"),
            "el flag no debe ignorarse, args {args:?}:\n{stderr}"
        );
    }

    // `--vault` sin valor: error de uso explicado, cero efectos.
    let vault = installed_vault();
    let before = snapshot(vault.path());
    let out = run_embedder_cli(
        state.path(),
        &[
            "config".to_string(),
            "embedder".to_string(),
            "--non-interactive".to_string(),
            "--confirm".to_string(),
            "--vault".to_string(),
        ],
    );
    assert_eq!(
        out.status.code(),
        Some(2),
        "un --vault sin valor es error de uso:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("--vault") && stderr.contains("needs a value"),
        "explica el flag sin valor, got:\n{stderr}"
    );
    assert!(
        out.stdout.is_empty(),
        "un error de uso no imprime nada en stdout"
    );
    assert_zero_state(vault.path(), &before);
}
