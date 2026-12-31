//! I11a: secret-looking user keys in the managed `mcp.servers` entry require
//! consent before `merge_mcp_config` persists them (decline/confirm/headless).
//!
//! Real `tempfile` vaults (D26: no FS port); no process at all.

mod common;

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use tepochcalli::application::phase8::{
    mcp_python_command, merge_mcp_config, MANAGED_RAG, MODEL_DIR_ENV, OPENCODE_JSON,
};
use tepochcalli::domain::WizardError;

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().expect("tempdir for T13 fixtures")
}

/// FakeUi for the I11a consent gate: scripted `select` answers (1 = confirm,
/// 0 = decline) plus a count of the warning panels shown.
struct ConsentUi {
    select_answers: RefCell<VecDeque<usize>>,
    panels: RefCell<Vec<(String, String)>>,
}

/// Errors that should never happen in these scripts surface as UserAborted
/// (the adapters' prompt-failure invariant).
impl ConsentUi {
    fn confirming() -> Self {
        Self::new([1])
    }

    fn declining() -> Self {
        Self::new([0])
    }

    fn new(answers: impl IntoIterator<Item = usize>) -> Self {
        Self {
            select_answers: RefCell::new(answers.into_iter().collect()),
            panels: RefCell::new(Vec::new()),
        }
    }

    fn panels(&self) -> Vec<(String, String)> {
        self.panels.borrow().clone()
    }
}

impl tepochcalli::ports::Ui for ConsentUi {
    fn select(
        &self,
        _prompt: &str,
        _options: &[&str],
        _default_index: usize,
    ) -> Result<usize, WizardError> {
        self.select_answers
            .borrow_mut()
            .pop_front()
            .ok_or(WizardError::UserAborted)
    }

    fn input(&self, _prompt: &str, _default: Option<&str>) -> Result<String, WizardError> {
        Err(WizardError::UserAborted)
    }

    fn input_secret(&self, _prompt: &str) -> Result<String, WizardError> {
        Err(WizardError::UserAborted)
    }

    fn panel(&self, title: &str, body: &str) {
        self.panels
            .borrow_mut()
            .push((title.to_string(), body.to_string()));
    }

    fn menu(
        &self,
        _view: &tepochcalli::ports::MenuView<'_>,
    ) -> Result<tepochcalli::domain::MenuAction, WizardError> {
        Err(WizardError::UserAborted)
    }
}

fn write_config(vault: &Path, body: &str) -> PathBuf {
    let target = vault.join(OPENCODE_JSON);
    std::fs::write(&target, body).expect("fixture opencode.json");
    target
}

/// Vault venv interpreter fixture (I4 artifact).
fn venv_python(vault: &Path) -> PathBuf {
    let python = vault.join(mcp_python_command());
    std::fs::create_dir_all(python.parent().expect("venv bin parent")).expect("venv fixture dir");
    std::fs::write(&python, b"fake-python").expect("venv python fixture");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&python, std::fs::Permissions::from_mode(0o755))
            .expect("fake python executable");
    }
    python
}

/// `tepochcalli_mcp` under the venv's `site-packages` (I4 artifact).
fn site_packages(vault: &Path) -> PathBuf {
    let package = vault
        .join(".tepochcalli/venv")
        .join("lib")
        .join("python3.13")
        .join("site-packages")
        .join("tepochcalli_mcp");
    std::fs::create_dir_all(&package).expect("site-packages fixture");
    package
}

/// `tepochcalli.toml` (I3 artifact): `provider` is the anchor I5 re-checks.
fn runtime_config(vault: &Path, body: &str) -> PathBuf {
    let target = vault.join(".tepochcalli/tepochcalli.toml");
    std::fs::create_dir_all(target.parent().expect("runtime dir")).expect("runtime dir fixture");
    std::fs::write(&target, body).expect("runtime config fixture");
    target
}

/// Everything I4/I3 leave behind, so I5 verification passes.
fn installed_vault() -> tempfile::TempDir {
    let vault = tmp();
    venv_python(vault.path());
    site_packages(vault.path());
    runtime_config(vault.path(), "[embedding]\nprovider = \"none\"\n");
    vault
}

/// The managed entry exactly as I1 writes it, with a caller-supplied
/// `environment` (so a test can pre-seed user keys).
fn managed_entry(environment: serde_json::Value) -> String {
    serde_json::json!({"mcp": {"servers": {MANAGED_RAG: {
        "type": "local",
        "command": [mcp_python_command(), "-P", "-m", "tepochcalli_mcp"],
        "cwd": ".",
        "protocol": "legacy",
        "environment": environment,
        "timeout": {"startup": 180000, "catalog": 180000, "execution": 3600000},
        "disabled": false
    }}}})
    .to_string()
}

/// I11a consent fixtures: a user key whose value looks like a plaintext
/// secret inside the managed entry.
fn secret_config() -> String {
    managed_entry(serde_json::json!({
        "TEPOCHCALLI_EMBED_API_KEY": "sk-proj-this-would-be-a-real-literal-secret"
    }))
}

#[test]
fn i1_secret_environment_decline_fails_clean_and_writes_nothing() {
    let vault = installed_vault();
    let original = secret_config();
    write_config(vault.path(), &original);
    let ui = ConsentUi::declining();

    assert_eq!(
        merge_mcp_config(vault.path(), Some(&ui))
            .expect_err("a declined consent is a typed failure"),
        WizardError::PhaseFailed
    );
    assert_eq!(
        std::fs::read(vault.path().join(OPENCODE_JSON)).expect("config exists"),
        original.as_bytes(),
        "decline ⇒ nothing persisted, byte-identical"
    );
    assert!(
        !vault.path().join("opencode.json.bak").exists(),
        "a failed run leaves no .bak"
    );
    let panels = ui.panels();
    assert!(
        !panels.is_empty(),
        "the risk is explained before the question"
    );
    for (_, body) in panels {
        assert!(
            !body.contains("sk-proj"),
            "values never travel to the panel, only key names: {body}"
        );
        assert!(
            body.contains("TEPOCHCALLI_EMBED_API_KEY"),
            "the panel names the affected keys"
        );
    }
}

#[test]
fn i1_secret_environment_confirm_persists_and_rerun_is_noop() {
    let vault = installed_vault();
    write_config(vault.path(), &secret_config());
    // Two passes: both confirm (every pass that would WRITE asks again).
    let ui = ConsentUi::confirming();

    let first = merge_mcp_config(vault.path(), Some(&ui)).expect("consent ⇒ I1 succeeds");
    assert!(first.changed, "the confirmed merge is written");
    let after_first =
        std::fs::read(vault.path().join(OPENCODE_JSON)).expect("merged config exists");
    let doc: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&after_first)).expect("merged parses");
    // The secret stays (D32: user keys are data) and gains the imposed keys.
    assert_eq!(
        doc["mcp"]["servers"][MANAGED_RAG]["environment"]["TEPOCHCALLI_EMBED_API_KEY"],
        "sk-proj-this-would-be-a-real-literal-secret"
    );
    assert_eq!(
        doc["mcp"]["servers"][MANAGED_RAG]["environment"]["TEPOCHCALLI_ROOT"],
        "."
    );
    assert_eq!(
        doc["mcp"]["servers"][MANAGED_RAG]["environment"][MODEL_DIR_ENV],
        ".tepochcalli/models"
    );

    // Identical rerun: nothing to persist ⇒ no gate, byte-identical file.
    let second = merge_mcp_config(vault.path(), Some(&ui)).expect("second I1");
    assert!(!second.changed, "idempotent rerun never re-asks");
    let after_second =
        std::fs::read(vault.path().join(OPENCODE_JSON)).expect("config still exists");
    assert_eq!(after_first, after_second, "no-op rerun ⇒ byte-identical");
}

#[test]
fn i1_secret_environment_without_tui_fails_instead_of_persisting() {
    // Headless has no confirmation surface: fail typed, never persist the
    // secret silently (same rule as the mirror-http door in main).
    let vault = installed_vault();
    let original = secret_config();
    write_config(vault.path(), &original);

    assert_eq!(
        merge_mcp_config(vault.path(), None).expect_err("no TUI ⇒ no persistence of secrets"),
        WizardError::PhaseFailed
    );
    assert_eq!(
        std::fs::read(vault.path().join(OPENCODE_JSON)).expect("config exists"),
        original.as_bytes(),
        "headless never writes the secret entry"
    );
}
