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
use common::{cmd_ok, host_16gb, FakeHttp, FakePayload, LogSink, TapUi};
use tepochcalli::ports::{CommandOutput, CommandRunner};
use tepochcalli::WizardError;
use tepochcalli::{run_update, UpdateDeps};

/// Same lock in vault and payload (empty delta, `none` provider: hermetic).
const LOCK: &str = "version = 1\n\n[[package]]\nname = \"tepochcalli-flow\"\nversion = \"0.1.0\"\nsource = { editable = \".\" }\n\n[[package]]\nname = \"torch\"\nversion = \"2.15.0+cpu\"\n";

type Recorded = (String, Vec<String>, PathBuf);

/// Records every spawn; answers `cmd_ok` to everything except the
/// `compileall` pre-warm, which it fails with exit 1.
#[derive(Default)]
struct PrewarmFailProc {
    calls: RefCell<Vec<Recorded>>,
}

impl PrewarmFailProc {
    fn calls(&self) -> Vec<Recorded> {
        self.calls.borrow().clone()
    }
}

impl CommandRunner for PrewarmFailProc {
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
            return Ok(CommandOutput {
                status: 1,
                stdout: String::new(),
                stderr: "SyntaxError: boom".to_string(),
            });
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
    let proc = PrewarmFailProc::default();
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
