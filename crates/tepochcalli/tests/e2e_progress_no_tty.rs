//! La barra degradada corre en un proceso sin TTY (stderr/stdout capturados):
//! las líneas llegan, pero ninguna secuencia ANSI. El hijo es este mismo test
//! con un filtro exacto; así se ejerce la costura real sin depender de `setsid`.

#[cfg(target_os = "linux")] // el gate de migración declara Windows/macOS como deuda
#[test]
fn progress_sin_terminal_la_barra_imprime_texto_plano_y_cero_ansi() {
    use tepochcalli::ports::Ui;

    const CHILD: &str = "TEPOCHCALLI_PROGRESS_CHILD";
    const FILTER: &str = "progress_sin_terminal_la_barra_imprime_texto_plano_y_cero_ansi";

    if std::env::var_os(CHILD).is_some() {
        let spec = tepochcalli::ports::ProgressSpec {
            title: "Progreso sin TTY".to_string(),
            steps: 2,
            eta: None,
            stage: None,
            header: None,
            banner: "",
        };
        let cancel = tepochcalli::domain::CancelToken::new();
        let mut ran = false;
        tepochcalli::adapters::TtyUi.run_stages(&spec, &cancel, &mut |progress| {
            progress.advance();
            progress.advance();
            ran = true;
        });
        assert!(ran, "el trabajo corre sin terminal");
        println!("WORK_RAN");
        return;
    }

    let exe = std::env::current_exe().expect("ruta del binario de tests");
    let out = std::process::Command::new(exe)
        .args([FILTER, "--exact", "--nocapture"])
        .env(CHILD, "1")
        .stdin(std::process::Stdio::null())
        .output()
        .expect("hijo sin TTY");

    assert!(
        out.status.success(),
        "el hijo debe degradar sin paniquear:\nstderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stdout.contains("WORK_RAN"), "work() no corrió: {stdout}");
    assert!(stderr.contains("2/2"), "faltan los hitos: {stderr}");
    assert!(
        stderr.contains("ETA —"),
        "sin declaración no hay cifra: {stderr}"
    );
    assert!(
        !stderr.contains('\u{1b}'),
        "sin TTY, cero secuencias ANSI: {stderr:?}"
    );
}
