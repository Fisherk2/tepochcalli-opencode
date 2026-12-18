//! Re-exports of V-* screens (implementation lives in port).
//!
//! `Screen` and its common block are pure data without I/O: since the
//! 2026-12-10 fixer they live in `crate::ports` so that `application`
//! builds operation headers and rollback screens without importing
//! `adapters/`. Here they are only re-exported so as not to break the
//! existing paths (`adapters::ui_screen::…`) and `frame()` – the `== …
//! ==` frame of the **non**-Screen panels (faults, warnings) – remains
//! in place.

pub use crate::ports::{
    clear_screen, hardware_block, hardware_lines, header_line, menu_screen, menu_status,
    Decoration, Screen, CONTACT_FOOTER, KEYS_MENU, KEYS_OPERATION, REPO_FOOTER, SEPARATOR,
};

/// Framework `== {title} ==` of NO-Screen panels (errors, warnings): a
/// single composition so that both layers do not drift. Screens with
/// `Screen` DO NOT have this wrapper (they go by `Ui::screen_panel`).
#[must_use]
pub fn frame(title: &str) -> String {
    format!("== {title} ==")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(title: &str, decoration: Decoration) -> Screen {
        Screen {
            title: title.to_string(),
            wizard: "0.1.0-beta.7".to_string(),
            installed: Some("0.1.0-beta.6".to_string()),
            embedder: "not configured".to_string(),
            vault: "/tmp/vault".to_string(),
            keys: Some(KEYS_MENU),
            intro: None,
            notice: Some("⚠️ Back up your vault".to_string()),
            decoration,
            footer: true,
            body: "❔ Do you want to install Tepochcalli?\n\n-> Yes\n   No".to_string(),
        }
    }

    #[test]
    fn every_screen_carries_the_common_block() {
        let rendered = screen("❔ Confirmation ❔", Decoration::Angles).render();
        assert!(rendered.starts_with(
            "Tepochcalli 0.1.0-beta.7 · Installed version 0.1.0-beta.6 · embedder: not configured"
        ));
        for expected in [
            KEYS_MENU,
            "📂 /tmp/vault",
            "⚠️ Back up your vault",
            REPO_FOOTER,
            CONTACT_FOOTER,
        ] {
            assert!(
                rendered.contains(expected),
                "`{expected}` is missing in:\n{rendered}"
            );
        }
        // With a frame there is no separator (guide order: frame after header).
        assert!(
            !rendered.contains(SEPARATOR),
            "framed view, no separator:\n{rendered}"
        );
        assert!(
            rendered.find("⎡ ❔ Confirmation ❔ ⎦").expect("marco")
                < rendered.find(KEYS_MENU).expect("ayuda"),
            "the frame goes after the header and before the help:\n{rendered}"
        );
    }

    #[test]
    fn decorative_frame_comes_from_the_guide_and_v17_has_its_own() {
        let plain = screen(" menu ", Decoration::None).render();
        assert!(!plain.contains("◢◤"), "the menu carries no frame: {plain}");
        assert!(
            plain.contains(SEPARATOR),
            "with no frame the separator does go:\n{plain}"
        );
        let angles = screen("❔ Confirmation ❔", Decoration::Angles).render();
        assert!(angles.contains("⎡ ❔ Confirmation ❔ ⎦"));
        assert!(angles.contains("◢◤"), "{angles}");
        let summary = screen("Resumen", Decoration::Summary).render();
        assert!(summary.contains("📋 Resumen 📋"), "{summary}");
    }

    #[test]
    fn a_screen_without_installed_version_says_so_honestly() {
        let mut view = screen("t", Decoration::None);
        view.installed = None;
        assert!(
            view.render()
                .starts_with("Tepochcalli 0.1.0-beta.7 · not installed · embedder:"),
            "with no `.tepochcalli/pyproject.toml` no version is invented"
        );
    }

    #[test]
    fn clear_sequence_never_uses_an_alternate_screen() {
        // The block is text: the only control sequence is `clear_screen`,
        // checked here as a literal (no alternate-screen 1049).
        let mut view = screen("t", Decoration::None);
        view.body = "\x1b[H\x1b[2J\x1b[3J".to_string();
        let rendered = view.render();
        assert!(!rendered.contains("\x1b[?1049"), "no alternate screen");
    }
}
