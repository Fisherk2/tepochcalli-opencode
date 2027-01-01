//! S4c: best-effort bytecode pre-warm after Update U5 publishes the payload.
//! Fake ports only (no process is spawned): the fake runner fails the
//! `compileall` call and the update must still succeed — the pre-warm sits
//! outside the rollback compensation and its failure is logged and ignored.
//! The warm-`.pyc` effect itself is pinned end to end in `e2e_update.rs`
//! (real venv interpreter), per the tier convention.

mod common;

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use common::helpers::write_rel;
use common::{cmd_ok, host_16gb, FakeHttp, FakePayload, LogSink, RecordingProc, TapUi};
use tepochcalli::application::update::prewarm_bytecode;
use tepochcalli::ports::{CommandOutput, CommandRunner};
use tepochcalli::WizardError;
use tepochcalli::{run_update, UpdateDeps};

/// gap14: the missing-venv-python skip is a defensive guard (a successful
/// Update always verified the interpreter in U5), so it is covered directly
/// instead of through `run_update`.
#[test]
fn prewarm_skips_without_venv_python_and_never_spawns() {
    let vault = tempfile::tempdir().expect("vault");
    std::fs::create_dir_all(vault.path().join(".tepochcalli/mcp")).expect("mcp dir");
    let sink = LogSink::install();
    let proc = RecordingProc::scripted([]);
    prewarm_bytecode(vault.path(), &proc);
    let log = sink.text();
    LogSink::uninstall();

    assert!(
        proc.calls().is_empty(),
        "no spawn without the venv interpreter"
    );
    assert!(
        log.contains("U5 bytecode pre-warm skipped: venv python missing"),
        "the skip is logged:\n{log}"
    );
}

/// Same lock in vault and payload (empty delta, `none` provider: hermetic).
const LOCK: &str = "version = 1\n\n[[package]]\nname = \"tepochcalli-flow\"\nversion = \"0.1.0\"\nsource = { editable = \".\" }\n\n[[package]]\nname = \"torch\"\nversion = \"2.15.0+cpu\"\n";

type Recorded = (String, Vec<String>, PathBuf);

/// Reply of the fake to the `compileall` pre-warm.
#[derive(Clone, Copy)]
enum PrewarmReply {
    /// Child ran and exited with this status.
    Exit(i32),
    /// Spawning the child failed (`CommandRunner` error).
    SpawnError,
}

/// Records every spawn; answers `cmd_ok` to everything except the
/// `compileall` pre-warm, which follows `reply`.
struct PrewarmProc {
    reply: PrewarmReply,
    calls: RefCell<Vec<Recorded>>,
}

impl PrewarmProc {
    fn new(reply: PrewarmReply) -> Self {
        Self {
            reply,
            calls: RefCell::new(Vec::new()),
        }
    }

    fn calls(&self) -> Vec<Recorded> {
        self.calls.borrow().clone()
    }
}

impl CommandRunner for PrewarmProc {
    fn run(
        &self,
        program: &str,
        args: &[&str],
        cwd: &Path,
        _env: &[(&str, &str)],
    ) -> Result<CommandOutput, WizardError> {
        self.calls.borrow_mut().push((
            program.to_string(),
            args.iter().map(ToString::to_string).collect(),
            cwd.to_path_buf(),
        ));
        if args.contains(&"compileall") {
            return match self.reply {
                PrewarmReply::Exit(status) => Ok(CommandOutput {
                    status,
                    stdout: String::new(),
                    stderr: if status == 0 {
                        String::new()
                    } else {
                        "SyntaxError: boom".to_string()
                    },
                }),
                PrewarmReply::SpawnError => Err(WizardError::PhaseFailed),
            };
        }
        cmd_ok("")
    }
}

fn payload_fixture() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("payload fixture");
    write_rel(dir.path(), ".opencode/agents/a.md", "# agente\n");
    write_rel(
        dir.path(),
        ".tepochcalli/pyproject.toml",
        "version = \"0.1.0\"\n",
    );
    write_rel(dir.path(), ".tepochcalli/uv.lock", LOCK);
    write_rel(dir.path(), "opencode.json", "{\"payload\": true}\n");
    write_rel(
        dir.path(),
        ".tepochcalli/mcp/tepochcalli_mcp/__init__.py",
        "# mcp package\n",
    );
    write_rel(
        dir.path(),
        ".tepochcalli/flow/tepochcalli_flow/__init__.py",
        "import torch  # compileall must never execute this\n",
    );
    dir
}

fn vault_fixture() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("vault fixture");
    write_rel(
        dir.path(),
        "opencode.json",
        "{\"mcp\": {\"servers\": {}}}\n",
    );
    write_rel(
        dir.path(),
        ".tepochcalli/pyproject.toml",
        "version = \"0.0.9\"\n",
    );
    write_rel(dir.path(), ".tepochcalli/uv.lock", LOCK);
    write_rel(
        dir.path(),
        ".tepochcalli/tepochcalli.toml",
        "[embedding]\nprovider = \"none\"\n",
    );
    write_rel(dir.path(), ".tepochcalli/.installed-extra", "cpu\n");
    write_rel(dir.path(), ".tepochcalli/bin/uv", "fake-uv\n");
    write_rel(dir.path(), ".tepochcalli/venv/bin/python", "python\n");
    let site = dir
        .path()
        .join(".tepochcalli/venv/lib/python3.12/site-packages");
    std::fs::create_dir_all(site.join("tepochcalli_mcp")).expect("paquete mcp");
    let torch = site.join("torch-2.15.0+cpu.dist-info");
    std::fs::create_dir_all(&torch).expect("torch dist-info");
    std::fs::write(torch.join("METADATA"), "Name: torch\n").expect("torch metadata");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(
            dir.path().join(".tepochcalli/venv/bin/python"),
            std::fs::Permissions::from_mode(0o755),
        )
        .expect("chmod python");
    }
    dir
}

#[test]
fn update_succeeds_when_the_compileall_prewarm_fails_and_pin_its_invocation() {
    let payload = payload_fixture();
    let vault = vault_fixture();
    let proc = PrewarmProc::new(PrewarmReply::Exit(1));
    let http = FakeHttp::new(HashMap::new());
    let host = host_16gb();
    let ui = TapUi::new(vec![], vec![]);
    let deps = UpdateDeps {
        proc: &proc,
        http: &http,
        host: &host,
        non_interactive: true,
    };

    let sink = LogSink::install();
    let report = run_update(&FakePayload::new(payload.path()), &ui, vault.path(), &deps);
    let log = sink.text();
    LogSink::uninstall();

    let report = report.expect("a failed pre-warm must never fail the update");
    assert!(report.written > 0, "the payload was published: {report:?}");
    assert!(
        vault
            .path()
            .join(".tepochcalli/mcp/tepochcalli_mcp/__init__.py")
            .is_file(),
        "payload .py published before the pre-warm"
    );
    // Outside the rollback: the merged config was NOT restored to the
    // pre-update bytes (as a rollback would).
    let merged = std::fs::read_to_string(vault.path().join("opencode.json")).expect("merged");
    assert!(
        merged.contains("tepochcalli-rag"),
        "no rollback compensation ran: {merged}"
    );

    let calls = proc.calls();
    let prewarm: Vec<&Recorded> = calls
        .iter()
        .filter(|(_, args, _)| args.iter().any(|arg| arg == "compileall"))
        .collect();
    assert_eq!(prewarm.len(), 1, "exactly one pre-warm: {calls:?}");
    let (program, args, cwd) = prewarm[0];
    let expected_python = vault
        .path()
        .join(".tepochcalli/venv/bin/python")
        .to_string_lossy()
        .into_owned();
    assert_eq!(program, &expected_python, "the vault venv interpreter");
    assert_eq!(cwd, vault.path(), "cwd is the vault");
    assert_eq!(
        args,
        &[
            "-P".to_string(),
            "-m".to_string(),
            "compileall".to_string(),
            "-q".to_string(),
            vault
                .path()
                .join(".tepochcalli/mcp")
                .to_string_lossy()
                .into_owned(),
            vault
                .path()
                .join(".tepochcalli/flow")
                .to_string_lossy()
                .into_owned(),
        ],
        "bytecode only: -P -m compileall -q over mcp+flow (no payload module runs)"
    );
    assert!(
        log.contains("pre-warm") && log.contains("ignored"),
        "the failure is logged and ignored:\n{log}"
    );
}

/// gap13: a staged `opencode.json` that is missing, unparseable or without
/// `permissions` skips S5b with one log line and leaves the vault config
/// exactly as U2 merged it (no `permissions` key invented, byte-identical
/// across the three variants).
#[test]
fn staged_payload_without_permissions_skips_s5b_and_leaves_the_vault_config() {
    fn run_with_payload_opencode(payload_opencode: Option<&str>) -> (String, String) {
        let payload = payload_fixture();
        match payload_opencode {
            Some(body) => write_rel(payload.path(), "opencode.json", body),
            None => std::fs::remove_file(payload.path().join("opencode.json"))
                .expect("remove payload opencode.json"),
        }
        let vault = vault_fixture();
        let proc = PrewarmProc::new(PrewarmReply::Exit(0));
        let http = FakeHttp::new(HashMap::new());
        let host = host_16gb();
        let ui = TapUi::new(vec![], vec![]);
        let deps = UpdateDeps {
            proc: &proc,
            http: &http,
            host: &host,
            non_interactive: true,
        };
        let sink = LogSink::install();
        let report = run_update(&FakePayload::new(payload.path()), &ui, vault.path(), &deps);
        let log = sink.text();
        LogSink::uninstall();
        report.expect("missing/malformed staged opencode.json is not an error");
        let vault_config = std::fs::read_to_string(vault.path().join("opencode.json"))
            .expect("vault opencode.json");
        (log, vault_config)
    }

    let (missing_log, missing_vault) = run_with_payload_opencode(None);
    let (malformed_log, malformed_vault) = run_with_payload_opencode(Some("{not json"));
    let (keyless_log, keyless_vault) = run_with_payload_opencode(Some("{\"payload\": true}\n"));
    for (variant, log) in [
        ("missing", &missing_log),
        ("malformed", &malformed_log),
        ("without permissions", &keyless_log),
    ] {
        assert!(
            log.contains("U3 permissions propagation skipped"),
            "{variant}: the skip is logged once:\n{log}"
        );
    }
    assert_eq!(
        missing_vault, malformed_vault,
        "S5b writes nothing when the staged file is missing or malformed"
    );
    assert_eq!(
        keyless_vault, missing_vault,
        "a payload without permissions leaves the vault config untouched"
    );
    let doc: serde_json::Value =
        serde_json::from_str(&malformed_vault).expect("U2 merged config parses");
    assert!(
        doc.get("permissions").is_none(),
        "no permissions key invented: {malformed_vault}"
    );
    assert!(
        doc["mcp"]["servers"]["tepochcalli-rag"].is_object(),
        "U2 merge still happened: {malformed_vault}"
    );
}

/// B4: a no-op Update (nothing published, `written == 0`) must not spawn the
/// `compileall` pre-warm: there is no new source to warm.
#[test]
fn noop_update_does_not_spawn_the_compileall_prewarm() {
    let payload = payload_fixture();
    let vault = vault_fixture();
    let http = FakeHttp::new(HashMap::new());
    let host = host_16gb();
    let ui = TapUi::new(vec![], vec![]);

    let first_proc = PrewarmProc::new(PrewarmReply::Exit(1));
    let deps = UpdateDeps {
        proc: &first_proc,
        http: &http,
        host: &host,
        non_interactive: true,
    };
    let first = run_update(&FakePayload::new(payload.path()), &ui, vault.path(), &deps)
        .expect("first update");
    assert!(first.written > 0, "the first update publishes: {first:?}");
    assert!(
        first_proc
            .calls()
            .iter()
            .any(|(_, args, _)| args.iter().any(|a| a == "compileall")),
        "a publishing update pre-warms"
    );

    let second_proc = PrewarmProc::new(PrewarmReply::Exit(1));
    let deps = UpdateDeps {
        proc: &second_proc,
        http: &http,
        host: &host,
        non_interactive: true,
    };
    let second = run_update(&FakePayload::new(payload.path()), &ui, vault.path(), &deps)
        .expect("second update");
    assert_eq!(
        second.written, 0,
        "no-op update publishes nothing: {second:?}"
    );
    assert!(
        !second_proc
            .calls()
            .iter()
            .any(|(_, args, _)| args.iter().any(|a| a == "compileall")),
        "no-op update must not spawn compileall: {:?}",
        second_proc.calls()
    );
}

/// Runs one Update with `proc` and returns `(report, captured log)`.
fn run_with_proc(
    payload: &Path,
    vault: &TempVault,
    proc: &PrewarmProc,
) -> (tepochcalli::UpdateReport, String) {
    let http = FakeHttp::new(HashMap::new());
    let host = host_16gb();
    let ui = TapUi::new(vec![], vec![]);
    let deps = UpdateDeps {
        proc,
        http: &http,
        host: &host,
        non_interactive: true,
    };
    let sink = LogSink::install();
    let report = run_update(&FakePayload::new(payload), &ui, vault.path(), &deps);
    let log = sink.text();
    LogSink::uninstall();
    (report.expect("update succeeds"), log)
}

type TempVault = tempfile::TempDir;

fn compileall_calls(proc: &PrewarmProc) -> usize {
    proc.calls()
        .iter()
        .filter(|(_, args, _)| args.iter().any(|a| a == "compileall"))
        .count()
}

/// gap14: the success path logs `done` and spawns once.
#[test]
fn prewarm_success_logs_done() {
    let payload = payload_fixture();
    let vault = vault_fixture();
    let proc = PrewarmProc::new(PrewarmReply::Exit(0));

    let (report, log) = run_with_proc(payload.path(), &vault, &proc);

    assert!(report.written > 0, "published: {report:?}");
    assert_eq!(compileall_calls(&proc), 1, "exactly one pre-warm");
    assert!(
        log.contains("U5 bytecode pre-warm done"),
        "success is logged:\n{log}"
    );
}

/// gap14: a spawn error from the runner is logged as ignored and never
/// fails the Update.
#[test]
fn prewarm_spawn_error_is_logged_and_ignored() {
    let payload = payload_fixture();
    let vault = vault_fixture();
    let proc = PrewarmProc::new(PrewarmReply::SpawnError);

    let (report, log) = run_with_proc(payload.path(), &vault, &proc);

    assert!(report.written > 0, "published: {report:?}");
    assert_eq!(compileall_calls(&proc), 1, "the spawn was attempted");
    assert!(
        log.contains("U5 bytecode pre-warm failed (ignored)"),
        "spawn failure is logged and ignored:\n{log}"
    );
}

/// gap14: with no `mcp`/`flow` subdirs under the runtime, the pre-warm has
/// nothing to compile and does not spawn at all.
#[test]
fn prewarm_without_runtime_subdirs_does_not_spawn() {
    let payload = payload_fixture();
    std::fs::remove_dir_all(payload.path().join(".tepochcalli/mcp")).expect("remove mcp fixture");
    std::fs::remove_dir_all(payload.path().join(".tepochcalli/flow")).expect("remove flow fixture");
    let vault = vault_fixture();
    let proc = PrewarmProc::new(PrewarmReply::Exit(1));

    let (report, _log) = run_with_proc(payload.path(), &vault, &proc);

    assert!(
        report.written > 0,
        "other files still published: {report:?}"
    );
    assert!(
        !vault.path().join(".tepochcalli/mcp").is_dir()
            && !vault.path().join(".tepochcalli/flow").is_dir(),
        "no runtime sources in the vault"
    );
    assert_eq!(
        compileall_calls(&proc),
        0,
        "nothing to compile ⇒ no spawn: {:?}",
        proc.calls()
    );
}
