//! Delta of dependencies between the installed and new `uv.lock` (beta.22,
//! Fix 1): pure function that feeds the Update/Install V‑19 gate without
//! painting the entire lock. Reuse the `[[package]]` scan and the extra
//! filter from `installer_venv` (without a new TOML parser).

use std::collections::{BTreeMap, BTreeSet, HashSet};

use super::installed_extra::params_for_extra;
use super::installer_venv::{filter_lock_packages, parse_lock_packages};

/// Normalizes a PEP name 503: lowercase and run from `-_.` to a `-`.
fn normalize(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut separator = false;
    for ch in name.chars() {
        if matches!(ch, '-' | '_' | '.') {
            if !separator {
                out.push('-');
                separator = true;
            }
        } else {
            out.push(ch.to_ascii_lowercase());
            separator = false;
        }
    }
    out.trim_matches('-').to_string()
}

/// Names (normalized) of the `[package.dev-dependencies]` block of the root
/// package in the lock. Those roots are development (user sync is
/// `--no-dev`): they are never delta. No block ⇒ empty set. shortcut:
/// dev-only transitives (e.g. what only enters through pytest) are not
/// excluded; they remain in the delta if they change.
fn dev_root_names(text: &str) -> HashSet<String> {
    let Some(start) = text.find("[package.dev-dependencies]") else {
        return HashSet::new();
    };
    let rest = &text[start..];
    let end = rest[1..].find("\n[").map_or(rest.len(), |index| index + 1);
    let block = &rest[..end];
    let mut names = HashSet::new();
    let mut search = block;
    while let Some(at) = search.find("name = \"") {
        let after = &search[at + "name = \"".len()..];
        let Some(close) = after.find('"') else { break };
        names.insert(normalize(&after[..close]));
        search = &after[close..];
    }
    names
}

/// Collapses the lock filtered by `extra` to `normalized name -> version`.
/// Duplicate in the same list (bare torch + `+cpu` in cpu): the version
/// with a `+` suffix wins. `None` = unreadable lock for this extra (no
/// packages after the filter).
fn collapsed(
    text: &str,
    extra: &str,
    dev_roots: &HashSet<String>,
) -> Option<BTreeMap<String, String>> {
    let filtered = filter_lock_packages(&parse_lock_packages(text), extra);
    if filtered.is_empty() {
        return None;
    }
    let mut map: BTreeMap<String, String> = BTreeMap::new();
    for (name, version) in filtered {
        let name = normalize(&name);
        if dev_roots.contains(&name) {
            continue;
        }
        match map.get(&name) {
            Some(existing) if existing.contains('+') || !version.contains('+') => {}
            _ => {
                map.insert(name, version);
            }
        }
    }
    Some(map)
}

/// Old→new changes already formatted and sorted by normalized name: `name
/// old -> new`, `name -> NEW`, `name old -> DELETE`.
/// `old_lock`/`old_extra` absent, illegible or without reliable extra ⇒
/// everything is `NEW`. `None` = the new lock is not readable (caller
/// falls to generic V‑19 text). Version comparison: exact strings.
#[must_use]
pub(crate) fn deps_delta(
    old_lock: Option<&str>,
    old_extra: Option<&str>,
    new_lock: &str,
    target_extra: &str,
) -> Option<Vec<String>> {
    let mut dev_roots = dev_root_names(new_lock);
    if let Some(old) = old_lock {
        dev_roots.extend(dev_root_names(old));
    }
    let new_map = collapsed(new_lock, target_extra, &dev_roots)?;
    let old_map = match (old_lock, old_extra) {
        (Some(text), Some(extra)) if params_for_extra(extra).is_some() => {
            collapsed(text, extra, &dev_roots).unwrap_or_default()
        }
        _ => BTreeMap::new(),
    };
    let names: BTreeSet<&String> = old_map.keys().chain(new_map.keys()).collect();
    let mut lines = Vec::new();
    for name in names {
        match (old_map.get(name), new_map.get(name)) {
            (Some(old), Some(new)) if old != new => {
                lines.push(format!("{name} {old} -> {new}"));
            }
            (Some(old), None) => lines.push(format!("{name} {old} -> DELETE")),
            (None, Some(_)) => lines.push(format!("{name} -> NEW")),
            _ => {}
        }
    }
    Some(lines)
}

#[cfg(test)]
mod tests {
    use super::deps_delta;

    /// Minimal synthetic lock: editable root (own version) + dev block.
    pub(super) fn lock(root: &str, packages: &[(&str, &str)], dev: &[&str]) -> String {
        let mut text = format!(
            "version = 1\n\n[[package]]\nname = \"tepochcalli-flow\"\nversion = \"{root}\"\nsource = {{ editable = \".\" }}\n"
        );
        if !dev.is_empty() {
            text.push_str("[package.dev-dependencies]\ndev = [\n");
            for name in dev {
                text.push_str(&format!("    {{ name = \"{name}\" }},\n"));
            }
            text.push_str("]\n");
        }
        for (name, version) in packages {
            text.push_str(&format!(
                "\n[[package]]\nname = \"{name}\"\nversion = \"{version}\"\n"
            ));
        }
        text
    }

    const HUB: &[(&str, &str)] = &[("huggingface-hub", "2.6.9"), ("tqdm", "4.67.1")];

    #[test]
    fn identical_except_root_version_is_empty_beta20_to_beta21() {
        let old = lock("0.1.0b20", HUB, &["pytest"]);
        let new = lock("0.1.0b21", HUB, &["pytest"]);
        assert_eq!(
            deps_delta(Some(&old), Some("cpu"), &new, "cpu"),
            Some(vec![]),
            "only the own root version changed: no delta"
        );
    }

    #[test]
    fn one_pin_change_new_and_delete_formats() {
        let old = lock(
            "0.1.0b20",
            &[("huggingface-hub", "2.6.9"), ("idna", "3.20")],
            &[],
        );
        let new = lock(
            "0.1.0b21",
            &[("huggingface-hub", "2.7.0"), ("hyperframe", "6.0.0")],
            &[],
        );
        assert_eq!(
            deps_delta(Some(&old), Some("cpu"), &new, "cpu"),
            Some(vec![
                "huggingface-hub 2.6.9 -> 2.7.0".to_string(),
                "hyperframe -> NEW".to_string(),
                "idna 3.20 -> DELETE".to_string(),
            ])
        );
    }

    #[test]
    fn dev_root_only_change_is_empty() {
        let old = lock(
            "0.1.0b20",
            &[("pytest", "9.0.0"), ("tqdm", "4.67.1")],
            &["pytest"],
        );
        let new = lock(
            "0.1.0b21",
            &[("pytest", "9.1.0"), ("tqdm", "4.67.1")],
            &["pytest"],
        );
        assert_eq!(
            deps_delta(Some(&old), Some("cpu"), &new, "cpu"),
            Some(vec![])
        );
    }

    #[test]
    fn torch_bare_and_cpu_collapse_and_bump_shows_one_line() {
        let bare_cpu = [("torch", "2.15.0"), ("torch", "2.15.0+cpu")];
        let old = lock("0.1.0b20", &bare_cpu, &[]);
        let same = lock("0.1.0b21", &bare_cpu, &[]);
        assert_eq!(
            deps_delta(Some(&old), Some("cpu"), &same, "cpu"),
            Some(vec![]),
            "bare and +cpu collapse to +cpu on both sides"
        );
        let bumped = lock(
            "0.1.0b21",
            &[("torch", "2.15.0"), ("torch", "2.16.0+cpu")],
            &[],
        );
        assert_eq!(
            deps_delta(Some(&old), Some("cpu"), &bumped, "cpu"),
            Some(vec!["torch 2.15.0+cpu -> 2.16.0+cpu".to_string()])
        );
    }

    #[test]
    fn pep503_names_match_case_and_separators() {
        let old = lock("0.1.0b20", &[("Foo_Bar", "1.0.0")], &[]);
        let same = lock("0.1.0b21", &[("foo-bar", "1.0.0")], &[]);
        assert_eq!(
            deps_delta(Some(&old), Some("cpu"), &same, "cpu"),
            Some(vec![])
        );
        let bumped = lock("0.1.0b21", &[("foo-bar", "1.1.0")], &[]);
        assert_eq!(
            deps_delta(Some(&old), Some("cpu"), &bumped, "cpu"),
            Some(vec!["foo-bar 1.0.0 -> 1.1.0".to_string()])
        );
    }

    #[test]
    fn extra_flip_cpu_to_cu130_shows_torch_and_subtree() {
        let old = lock(
            "0.1.0b20",
            &[("torch", "2.15.0+cpu"), ("tqdm", "4.67.1")],
            &[],
        );
        let new = lock(
            "0.1.0b21",
            &[
                ("torch", "2.15.0+cu130"),
                ("nvidia-cublas", "13.1.0.3"),
                ("tqdm", "4.67.1"),
            ],
            &[],
        );
        let delta = deps_delta(Some(&old), Some("cpu"), &new, "cu130").expect("legible");
        assert!(
            delta.contains(&"torch 2.15.0+cpu -> 2.15.0+cu130".to_string()),
            "{delta:?}"
        );
        assert!(
            delta.contains(&"nvidia-cublas -> NEW".to_string()),
            "{delta:?}"
        );
        assert!(
            !delta.iter().any(|line| line.starts_with("tqdm")),
            "{delta:?}"
        );
    }

    #[test]
    fn missing_or_untrusted_old_means_everything_new() {
        let new = lock("0.1.0b21", HUB, &[]);
        let old = lock("0.1.0b20", HUB, &[]);
        for (old_lock, old_extra) in [
            (None, Some("cpu")),
            (Some(old.as_str()), None),
            (Some("lock v1\n"), Some("cpu")),
            (Some(old.as_str()), Some("bogus")),
        ] {
            let delta = deps_delta(old_lock, old_extra, &new, "cpu").expect("nuevo legible");
            assert_eq!(delta.len(), 2, "everything NEW: {delta:?}");
            assert!(
                delta.iter().all(|line| line.ends_with("-> NEW")),
                "{delta:?}"
            );
        }
    }

    #[test]
    fn illegible_new_lock_returns_none() {
        assert_eq!(deps_delta(None, None, "lock v1\n", "cpu"), None);
        let old = lock("0.1.0b20", HUB, &[]);
        assert_eq!(deps_delta(Some(&old), Some("cpu"), "", "cpu"), None);
    }
}

#[cfg(test)]
mod gate_tests {
    use std::cell::RefCell;

    use crate::application::installer_venv::v19_gate;
    use crate::application::{EmbedderPresence, HomeView};
    use crate::domain::{menu_spec, InstalledState, MenuAction, WizardError};
    use crate::ports::{MenuView, Ui};

    use super::tests::lock;

    /// Minimal Ui of the gate: records panels and counts selects.
    #[derive(Default)]
    struct GateCapture {
        panel: RefCell<Option<(String, String)>>,
        selects: RefCell<usize>,
    }

    impl Ui for GateCapture {
        fn select(
            &self,
            _prompt: &str,
            _options: &[&str],
            _default_index: usize,
        ) -> Result<usize, WizardError> {
            *self.selects.borrow_mut() += 1;
            Ok(0)
        }

        fn input(&self, _prompt: &str, _default: Option<&str>) -> Result<String, WizardError> {
            Err(WizardError::UserAborted)
        }

        fn input_secret(&self, _prompt: &str) -> Result<String, WizardError> {
            Err(WizardError::UserAborted)
        }

        fn panel(&self, title: &str, body: &str) {
            *self.panel.borrow_mut() = Some((title.to_string(), body.to_string()));
        }

        fn menu(&self, _view: &MenuView<'_>) -> Result<MenuAction, WizardError> {
            Err(WizardError::UserAborted)
        }
    }

    fn vault_with_lock(new_lock: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("vault fixture");
        let runtime = dir.path().join(".tepochcalli");
        std::fs::create_dir_all(&runtime).expect("runtime dir");
        std::fs::write(runtime.join("uv.lock"), new_lock).expect("lock fixture");
        dir
    }

    fn view(vault: &std::path::Path) -> HomeView {
        HomeView {
            spec: menu_spec(InstalledState::NotInstalled),
            wizard: "0.1.0-beta.22".to_string(),
            installed: None,
            embedder: EmbedderPresence::None,
            embedder_detail: "not configured".to_string(),
            vault: vault.to_string_lossy().into_owned(),
        }
    }

    #[test]
    fn empty_delta_with_skip_never_asks() {
        let pkgs = [("huggingface-hub", "2.6.9")];
        let old = lock("0.1.0b20", &pkgs, &[]);
        let vault = vault_with_lock(&lock("0.1.0b21", &pkgs, &[]));
        let ui = GateCapture::default();
        let delta = v19_gate(
            &ui,
            false,
            "update",
            "U4",
            vault.path(),
            None,
            None,
            None,
            None,
            &view(vault.path()),
            Some(&old),
            Some("cpu"),
            true,
        )
        .expect("gate with no delta");
        assert_eq!(delta, Some(vec![]));
        assert_eq!(
            *ui.selects.borrow(),
            0,
            "no select with an empty delta and skip"
        );
        assert!(ui.panel.borrow().is_none(), "no screen");
    }

    #[test]
    fn delta_shows_the_three_forms_before_asking() {
        let old = lock(
            "0.1.0b20",
            &[
                ("huggingface-hub", "2.6.9"),
                ("idna", "3.20"),
                ("tqdm", "4.67.1"),
            ],
            &[],
        );
        let new = lock(
            "0.1.0b21",
            &[
                ("huggingface-hub", "2.7.0"),
                ("hyperframe", "6.0.0"),
                ("tqdm", "4.67.1"),
            ],
            &[],
        );
        let vault = vault_with_lock(&new);
        let ui = GateCapture::default();
        let delta = v19_gate(
            &ui,
            false,
            "update",
            "U4",
            vault.path(),
            None,
            None,
            None,
            None,
            &view(vault.path()),
            Some(&old),
            Some("cpu"),
            true,
        )
        .expect("gate with a delta");
        assert_eq!(delta.expect("legible").len(), 3);
        assert_eq!(*ui.selects.borrow(), 1, "with a delta it does ask");
        let (_, body) = ui.panel.borrow().clone().expect("pantalla V-19");
        for expected in [
            "Dependencies that will be downloaded: (3)",
            " - huggingface-hub 2.6.9 -> 2.7.0\n",
            " - hyperframe -> NEW\n",
            " - idna 3.20 -> DELETE\n",
        ] {
            assert!(body.contains(expected), "falta `{expected}`:\n{body}");
        }
    }

    #[test]
    fn non_interactive_warn_counts_the_delta_not_the_lock() {
        let old = lock("0.1.0b20", &[("huggingface-hub", "2.6.9")], &[]);
        let new = lock("0.1.0b21", &[("huggingface-hub", "2.7.0")], &[]);
        let vault = vault_with_lock(&new);
        let ui = GateCapture::default();
        let delta = v19_gate(
            &ui,
            true,
            "update",
            "U4",
            vault.path(),
            None,
            None,
            None,
            None,
            &view(vault.path()),
            Some(&old),
            Some("cpu"),
            false,
        )
        .expect("non-interactive gate");
        assert_eq!(delta.expect("legible").len(), 1);
        assert_eq!(*ui.selects.borrow(), 0);
        let (_, body) = ui.panel.borrow().clone().expect("aviso V-19");
        assert!(body.contains("(1 dependency changes)"), "{body}");
    }
}
