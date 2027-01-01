//! F2 guard: `--vault` cannot itself be a link (`x -> /`), or the write
//! probe would materialize outside the destination vault.
#![cfg(unix)]

use tepochcalli::application::ensure_vault_dir;
use tepochcalli::domain::WizardError;

#[test]
fn symlinked_vault_root_is_rejected() {
    let outside = tempfile::tempdir().expect("outside");
    let parent = tempfile::tempdir().expect("parent");
    let link = parent.path().join("vault");
    std::os::unix::fs::symlink(outside.path(), &link).expect("linked root");

    let err = ensure_vault_dir(&link).expect_err("a link is not a valid vault");
    assert!(matches!(err, WizardError::PermissionDenied), "got: {err:?}");
    assert!(
        !outside.path().join(".tepochcalli-write-probe").exists(),
        "the probe is not written through the linked root"
    );
}
