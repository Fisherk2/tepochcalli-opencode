//! `--model`/`--revision` en el borde del CLI: forma validada antes de la
//! red (exit 2, sin TTY ni gate) y documentada en `--help` de ambos comandos.

mod common;

use common::helpers::{bin, stderr_text, stdout_text};

const SHA40: &str = "1111111111111111111111111111111111111111";

#[test]
fn model_con_skip_model_es_error_de_uso() {
    let out = bin()
        .args([
            "install",
            "--non-interactive",
            "--model",
            "BAAI/bge-m3",
            "--skip-model",
        ])
        .output()
        .expect("spawn install");
    assert_eq!(out.status.code(), Some(2));
    let err = stderr_text(&out);
    assert!(
        err.contains("--model") && err.contains("--skip-model"),
        "el mensaje nombra los dos flags, got:\n{err}"
    );
}

#[test]
fn revision_sin_model_es_error_de_uso() {
    for command in [
        vec!["install", "--non-interactive", "--revision", SHA40],
        vec!["config", "embedder", "--revision", SHA40],
    ] {
        let out = bin().args(&command).output().expect("spawn binario");
        assert_eq!(out.status.code(), Some(2), "args {command:?}");
        let err = stderr_text(&out);
        assert!(
            err.contains("--revision") && err.contains("--model"),
            "args {command:?} nombra ambos flags, got:\n{err}"
        );
    }
}

#[test]
fn model_invalido_es_error_de_uso_que_nombra_el_flag() {
    for command in [
        vec!["install", "--non-interactive", "--model", ".."],
        vec![
            "install",
            "--non-interactive",
            "--model",
            "org/modelo con espacio",
        ],
        vec![
            "install",
            "--non-interactive",
            "--model",
            "https://huggingface.co/x",
        ],
        vec!["config", "embedder", "--model", ".."],
    ] {
        let out = bin().args(&command).output().expect("spawn binario");
        assert_eq!(out.status.code(), Some(2), "args {command:?}");
        let err = stderr_text(&out);
        assert!(
            err.contains("--model"),
            "args {command:?} debe nombrar `--model`, got:\n{err}"
        );
    }
}

#[test]
fn revision_invalida_es_error_de_uso_que_nombra_el_flag() {
    let out = bin()
        .args([
            "install",
            "--non-interactive",
            "--model",
            "BAAI/bge-m3",
            "--revision",
            "deadbeef",
        ])
        .output()
        .expect("spawn install");
    assert_eq!(out.status.code(), Some(2));
    let err = stderr_text(&out);
    assert!(
        err.contains("--revision"),
        "el mensaje nombra `--revision`, got:\n{err}"
    );
}

#[test]
fn help_de_install_y_config_embedder_lista_los_dos_flags() {
    for command in [
        vec!["install", "--help"],
        vec!["config", "embedder", "--help"],
    ] {
        let out = bin().args(&command).output().expect("spawn binario");
        assert_eq!(out.status.code(), Some(0), "args {command:?}");
        let text = stdout_text(&out);
        for flag in ["--model <id>", "--revision <sha40>"] {
            assert!(
                text.contains(flag),
                "args {command:?} debe documentar `{flag}`:\n{text}"
            );
        }
    }
}
