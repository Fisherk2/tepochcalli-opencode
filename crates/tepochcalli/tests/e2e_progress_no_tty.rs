//! The degraded bar runs in a process with no TTY (captured stderr/stdout):
//! the lines arrive, but no ANSI sequence. The child is this same test
//! with an exact filter; thus the real seam is exercised without depending on `setsid`.

#[cfg(target_os = "linux")] // the migration gate declares Windows/macOS as debt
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
        assert!(ran, "the work runs with no terminal");
        println!("WORK_RAN");
        return;
    }

    let exe = std::env::current_exe().expect("path of the test binary");
    let out = std::process::Command::new(exe)
        .args([FILTER, "--exact", "--nocapture"])
        .env(CHILD, "1")
        .stdin(std::process::Stdio::null())
        .output()
        .expect("child with no TTY");

    assert!(
        out.status.success(),
        "the child must degrade without panicking:\nstderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stdout.contains("WORK_RAN"), "work() did not run: {stdout}");
    assert!(
        stderr.contains("2/2"),
        "the milestones are missing: {stderr}"
    );
    assert!(
        stderr.contains("ETA —"),
        "with no declaration there is no figure: {stderr}"
    );
    assert!(
        !stderr.contains('\u{1b}'),
        "with no TTY, zero ANSI sequences: {stderr:?}"
    );
}
