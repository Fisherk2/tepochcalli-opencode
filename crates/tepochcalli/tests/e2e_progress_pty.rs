#![cfg(target_os = "linux")]
//! Evidence under a real PTY (`script(1)` from util-linux): the bar redraws with
//! ANSI, milestones grow with no percentage and a `dialoguer::Select` stays
//! readable while the bar is active (pattern of `cli/install_phases.rs`).

use std::io::{Read, Write};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const CHILD: &str = "TEPOCHCALLI_PROGRESS_PTY_CHILD";
const FILTER: &str = "progress_pty_la_barra_redibuja_y_deja_prompt_legible";
const PROMPT: &str = "PROMPT_DURING_PROGRESS";

/// Kills the whole group: `process_group(0)` creates it for `script` and its child.
fn kill_pty_tree(child: &mut Child) {
    let pid = i32::try_from(child.id()).unwrap_or(i32::MAX);
    // SAFETY: `pid` comes from the live `Child` and the group was created with
    // `process_group(0)`; `-pid` signals that group, never the test's.
    unsafe {
        libc::kill(-pid, libc::SIGKILL);
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn progress_pty_la_barra_redibuja_y_deja_prompt_legible() {
    if std::env::var_os(CHILD).is_some() {
        use tepochcalli::ports::Ui;

        let spec = tepochcalli::ports::ProgressSpec {
            title: "Barra PTY".to_string(),
            steps: 3,
            eta: None,
            stage: None,
            header: Some(
                tepochcalli::ports::operation_screen(
                    env!("CARGO_PKG_VERSION"),
                    None,
                    "not configured",
                    "/vault-pty-xyz",
                    "🔵 Install 🔵",
                    "The following files/directories will be installed in your vault:",
                    &[".tepochcalli/"],
                    &tepochcalli::ports::esc_rollback_warning(env!("CARGO_PKG_VERSION")),
                )
                .render(),
            ),
            banner: "Installing",
        };
        let cancel = tepochcalli::domain::CancelToken::new();
        tepochcalli::adapters::TtyUi.run_stages(&spec, &cancel, &mut |progress| {
            progress.advance();
            progress.set_stage(Some("I2 Downloading embedding model…"));
            // Same seam as the embedder selection inside `run_stages`: the prompt coexists
            // with the bar instead of waiting for it to finish.
            let answer = tepochcalli::adapters::TtyUi
                .select(PROMPT, &["alpha", "beta"], 0)
                .expect("prompt under the bar");
            println!("PROMPT_ANSWER={answer}");
            thread::sleep(Duration::from_millis(350));
            progress.advance();
            thread::sleep(Duration::from_millis(350));
            progress.advance();
        });
        println!("FINAL=3/3");
        return;
    }

    // 700 ms wait after seeing the prompt: window for a pauseless watcher
    // (F3) to redraw the bar before answering.
    let (success, out) = run_pty(FILTER, PROMPT, b"\r", Duration::from_millis(700));
    assert!(success, "the child must close cleanly: {out}");

    assert!(out.contains("\u{1b}["), "no ANSI redraw on PTY: {out:?}");

    let first = out.find("1/3");
    let second = out.find("2/3");
    let last = out.find("3/3");
    assert!(
        first.is_some() && second.is_some() && last.is_some() && first < second && second < last,
        "the milestones must grow: {first:?} {second:?} {last:?}\n{out:?}"
    );
    assert!(
        out.find("/vault-pty-xyz")
            .is_some_and(|at| first.is_some_and(|f| at < f)),
        "the header (vault) precedes the bar: {out:?}"
    );
    assert!(
        out.contains("I2 Downloading embedding model…"),
        "the stage naming is read in the bar: {out:?}"
    );
    assert!(!out.contains('%'), "no invented percentage: {out:?}");
    assert!(!out.contains("100%"), "no fake 100 %: {out:?}");
    assert!(
        out.contains("FINAL=3/3"),
        "the real final state is missing: {out:?}"
    );
    // Correction 2026-12-10: operation Screen with frame and verb banner,
    // no `== … ==` wrapper of the old panels.
    assert!(
        out.contains("⎡ 🔵 Install 🔵 ⎦"),
        "operation frame present: {out:?}"
    );
    assert!(
        out.contains("▏▎▍▌▋▊▉▉▉▉▉▉▉▉ Installing ▉"),
        "verb banner present: {out:?}"
    );
    assert!(
        !out.contains("== Barra PTY ==") && !out.contains("== 🔵 Install 🔵 =="),
        "no == panel wrapper: {out:?}"
    );

    assert!(
        out.contains(PROMPT),
        "the Select must stay in scrollback: {out:?}"
    );
    assert!(
        out.contains("PROMPT_ANSWER=0"),
        "the prompt must be answered under the bar: {out:?}"
    );
    assert!(
        out.rfind("3/3 ·")
            .is_some_and(|redraw| redraw > out.find(PROMPT).unwrap_or(usize::MAX)),
        "the prompt must stay readable after the last redraw: {out:?}"
    );
    // F3: during the 700 ms wait with the prompt open, the watcher
    // is paused: between the prompt and the printed answer only fits the
    // single resume tick upon leaving the select (with no pause, the
    // 100 ms steady-tick would draw ~7 times in that window).
    let prompt_at = out.find(PROMPT).expect("prompt");
    let answer_at = out.find("PROMPT_ANSWER=0").expect("respuesta");
    let until_next = &out[prompt_at..answer_at];
    let redraws = until_next.matches("1/3").count();
    assert!(
        redraws <= 1,
        "bar paused during the prompt: {redraws} redraws 1/3 before answering\n{out:?}"
    );
}

/// Shared PTY harness: spawns the `filter` child under `script(1)`, waits
/// to see `marker`, holds `delay`, sends `answer` and returns
/// `(success, full output)`.
fn run_pty(filter: &str, marker: &str, answer: &[u8], delay: Duration) -> (bool, String) {
    let setup = format!("stty rows 24 cols 100; exec \"$T6_BIN\" {filter} --exact --nocapture");
    let mut child = Command::new("script")
        .args(["-qec", &setup, "/dev/null"])
        .env("T6_BIN", std::env::current_exe().expect("test binary"))
        .env(CHILD, "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .expect("spawn script(1) PTY");

    let mut stdout = child.stdout.take().expect("stdout pipe");
    let mut stdin = child.stdin.take().expect("stdin pipe");
    let (tx, rx) = mpsc::channel::<()>();
    let marker = marker.to_string();
    let reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        let mut buf = [0u8; 4096];
        let mut notified = false;
        loop {
            match stdout.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    bytes.extend_from_slice(&buf[..n]);
                    if !notified && bytes.windows(marker.len()).any(|w| w == marker.as_bytes()) {
                        notified = true;
                        let _ = tx.send(());
                    }
                }
            }
        }
        bytes
    });

    if rx.recv_timeout(Duration::from_secs(10)).is_err() {
        kill_pty_tree(&mut child);
        let bytes = reader.join().expect("join reader");
        panic!(
            "the prompt did not appear:\n{}",
            String::from_utf8_lossy(&bytes)
        );
    }
    thread::sleep(delay);
    let _ = stdin.write_all(answer);
    let _ = stdin.flush();
    drop(stdin);

    let deadline = Instant::now() + Duration::from_secs(10);
    let status = loop {
        match child.try_wait().expect("poll script") {
            Some(status) => break status,
            None if Instant::now() < deadline => thread::sleep(Duration::from_millis(50)),
            None => {
                kill_pty_tree(&mut child);
                let bytes = reader.join().expect("join reader");
                panic!(
                    "timeout without exiting:\n{}",
                    String::from_utf8_lossy(&bytes)
                );
            }
        }
    };
    let bytes = reader.join().expect("join reader");
    (
        status.success(),
        String::from_utf8_lossy(&bytes).into_owned(),
    )
}

const GATE_FILTER: &str = "progress_pty_gate_v20_limpia_y_repinta_sin_fetching";
const GATE_PROMPT: &str = "Do you want to run these tests?";

/// F9/F1 under a real PTY: C2→V-20→owner's test scenario. The download leaves
/// its tqdm line in the bar; upon entering the gate there is a clear and the bar
/// pauses (no "Fetching" nor counter during the prompt); upon answering,
/// clear + header repaint and the bar continues with the test stage.
#[test]
fn progress_pty_gate_v20_limpia_y_repinta_sin_fetching() {
    if std::env::var_os(CHILD).is_some() {
        use tepochcalli::ports::{current_live_output, Ui};

        let spec = tepochcalli::ports::ProgressSpec {
            title: "Changing embedder".to_string(),
            steps: 3,
            eta: None,
            stage: Some("C"),
            header: Some(
                tepochcalli::ports::operation_screen(
                    "0.1.0-beta.22",
                    Some("0.1.0-beta.22"),
                    "BAAI/bge-m3 (cpu)",
                    "/vault-pty-xyz",
                    "🟣 Change Embedder 🟣",
                    "The following files/directories will be replaced and updated:",
                    &[".tepochcalli/models/"],
                    &tepochcalli::ports::esc_rollback_warning("0.1.0-beta.22"),
                )
                .render(),
            ),
            banner: "Downloading",
        };
        let cancel = tepochcalli::domain::CancelToken::new();
        let view = tepochcalli::application::HomeView {
            spec: tepochcalli::domain::menu_spec(tepochcalli::domain::InstalledState::UpToDate),
            wizard: "0.1.0-beta.22".to_string(),
            installed: Some("0.1.0-beta.22".to_string()),
            embedder: tepochcalli::application::EmbedderPresence::LocalModel,
            embedder_detail: "BAAI/bge-m3 (cpu)".to_string(),
            vault: "/vault-pty-xyz".to_string(),
        };
        tepochcalli::adapters::TtyUi.run_stages(&spec, &cancel, &mut |progress| {
            progress.set_stage(Some("C1 Scanning installed models…"));
            progress.advance();
            progress.set_stage(Some("C2 Downloading embedding model…"));
            if let Some(live) = current_live_output() {
                live.progress("Fetching 20 files: 100% 20/20");
            }
            thread::sleep(Duration::from_millis(400));
            progress.advance(); // F1: C2's tqdm leaves the bar here
            let run = tepochcalli::application::v20_gate(
                &tepochcalli::adapters::TtyUi,
                false,
                "C2",
                &view,
                "BAAI/bge-m3",
            )
            .expect("gate V-20");
            println!("GATE_RUN={run}");
            progress.set_stage(Some("Testing embedding model…"));
            thread::sleep(Duration::from_millis(700));
            progress.advance();
        });
        println!("FINAL=3/3");
        return;
    }

    // ↓ + Enter: "Test Embedded Model"; 800 ms wait with the prompt
    // open to give any undue redraw a window.
    let (success, out) = run_pty(
        GATE_FILTER,
        GATE_PROMPT,
        b"\x1b[B\r",
        Duration::from_millis(800),
    );
    assert!(success, "the child must close cleanly: {out}");
    assert!(out.contains("GATE_RUN=true"), "chose to test: {out:?}");
    assert!(out.contains("FINAL=3/3"), "the operation ends: {out:?}");

    let clear = "\x1b[H\x1b[2J\x1b[3J";
    let clears: Vec<usize> = out.match_indices(clear).map(|(at, _)| at).collect();
    assert!(
        clears.len() >= 3,
        "clear when entering the operation and on both sides of the gate: {clears:?}\n{out:?}"
    );
    let gate_in = clears[1];
    let gate_out = clears[2];
    let v20_at = out.find("Test Model Embedder").expect("pantalla V-20");
    assert!(gate_in < v20_at, "the entry clear precedes the gate text");

    // The download did draw its tqdm before the gate (valid setup)…
    let fetch_at = out.find("Fetching").expect("C2's tqdm was drawn");
    assert!(fetch_at < gate_in, "'Fetching' only before the gate");
    // …and from the gate's clear it never returns (F1 + F3 pause).
    assert!(
        !out[gate_in..].contains("Fetching"),
        "no 'Fetching' after entering the gate:\n{out:?}"
    );
    // During panel+select there is no counter nor bar stage on screen.
    let during = &out[v20_at..gate_out];
    assert!(
        !during.contains("2/3") && !during.contains("C2 Downloading"),
        "no bar during the gate:\n{during:?}"
    );
    // Upon returning: header repainted after the second clear and test stage.
    let back = &out[gate_out..];
    assert!(
        back.contains("/vault-pty-xyz"),
        "operation header repainted after the gate:\n{back:?}"
    );
    let tested_at = out.find("Testing embedding model…").expect("test stage");
    assert!(
        tested_at > gate_out,
        "the test stage goes after the repaint"
    );
    // Correction 2026-12-10: operation frame and banner present, no
    // `== … ==` wrapper; the banner is repainted after the gate with the
    // header (at least two appearances: entry and return).
    assert!(
        out.contains("⎡ 🟣 Change Embedder 🟣 ⎦"),
        "Change Embedder frame present: {out:?}"
    );
    assert!(
        !out.contains("== Changing embedder ==") && !out.contains("== 🧪"),
        "no == panel wrapper: {out:?}"
    );
    let banner = "▏▎▍▌▋▊▉▉▉▉▉▉▉▉ Downloading ▉";
    assert!(
        out.matches(banner).count() >= 2,
        "banner on entry and repainted after the gate: {out:?}"
    );
    assert!(
        back.contains(banner),
        "the repaint after the gate includes the banner:\n{back:?}"
    );
}
