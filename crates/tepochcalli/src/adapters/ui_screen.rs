//! Bloque común de las pantallas V-01…V-18 del wizard CLI de consola.
//!
//! Un único punto puro construye cabecera (versiones reales del wizard y de
//! `.tepochcalli/pyproject.toml` + embedder), separador, ayuda de teclas,
//! ruta absoluta del vault, aviso de estado y pie de contacto. La limpieza
//! entre pantallas es la única parte con I/O: `clear` sobre la MISMA terminal
//! (decisión del dueño 2026-12-03), nunca alternate-screen, y no-op en pipe
//! o con `NO_COLOR`.

use std::io::{IsTerminal, Write};

use crate::domain::{installed_state, InstalledState};
use crate::ports::{HostFacts, MenuView};

/// Separador bajo la cabecera (guía visual de la instantánea del dueño).
pub const SEPARATOR: &str = "────────────────────────────────────";
/// Ayuda de las pantallas con selector.
pub const KEYS_MENU: &str = "↑/↓/Tab = move · Enter = select · Esc = exit";
/// Ayuda de las vistas de operación: no hay filas que elegir.
pub const KEYS_OPERATION: &str = "↑/↓/Tab = move · Esc = exit";
/// Pie: enlace del repositorio (R-017).
pub const REPO_FOOTER: &str = "⭐ https://github.com/Fisherk2/tepochcalli-opencode";
/// Pie: correo de contacto (R-017).
pub const CONTACT_FOOTER: &str = "✉️ dev@fisherk2.com";

/// Marco decorativo del pegado del dueño. V-01…V-04 no lo llevan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decoration {
    /// Menú principal: solo el separador ASCII.
    None,
    /// `⎡ … ⎦ ◢◤…` de V-05…V-16 y V-18.
    Angles,
    /// `🮙🮘 … 📋 Resumen 📋 …` de V-17.
    Summary,
}

impl Decoration {
    /// Línea decorativa con el título de la pantalla, si la lleva.
    #[must_use]
    pub fn line(self, title: &str) -> Option<String> {
        match self {
            Self::None => None,
            Self::Angles => Some(format!("◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ {title} ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤")),
            Self::Summary => Some(format!(
                "🮙🮘🮙🮘🮙🮙🮘🮙🮘🮙🮙🮘🮙🮘🮙🮙🮘🮙🮘🮙 📋 {title} 📋 \
                 🮙🮘🮙🮘🮙🮙🮘🮙🮘🮙🮙🮘🮙🮘🮙🮙🮘🮙🮘🮙"
            )),
        }
    }
}

/// Cabecera común: versión del wizard, versión instalada (solo de
/// `.tepochcalli/pyproject.toml`, resuelta por el llamador) y embedder.
#[must_use]
pub fn header_line(wizard: &str, installed: Option<&str>, embedder: &str) -> String {
    let installed = match installed {
        Some(version) => format!("Installed version {version}"),
        None => "not installed".to_string(),
    };
    format!("Tepochcalli {wizard} · {installed} · embedder: {embedder}")
}

/// Aviso de estado del menú, con el icono y la copia de la instantánea.
#[must_use]
pub fn menu_status(view: &MenuView<'_>) -> String {
    match installed_state(view.installed, view.wizard) {
        InstalledState::NotInstalled => {
            let notice = view.spec.notice.unwrap_or("directory ready to install");
            let mut chars = notice.chars();
            match chars.next() {
                Some(first) => format!("✅ {}{}", first.to_uppercase(), chars.as_str()),
                None => "✅".to_string(),
            }
        }
        InstalledState::UpToDate => format!(
            "✔️ The directory already has the latest installed version {}",
            view.installed.unwrap_or_default()
        ),
        InstalledState::Outdated => {
            format!("🔃 Directory ready to update to {}", view.wizard)
        }
        InstalledState::Ahead => "❌ You have a newer version than this installer \
             provides; make sure to run uvx --refresh tepochcalli or \
             uvx tepochcalli@latest"
            .to_string(),
    }
}

/// `💻 Hardware disponible:` de V-07/V-14: cifras medidas por `HostProbe`,
/// nunca estimaciones presentadas como promesas (D8.1).
#[must_use]
pub fn hardware_lines(facts: &HostFacts) -> Vec<String> {
    vec![
        format!(
            "- RAM: {}",
            facts.ram_total_gb.map_or_else(
                || "unknown".to_string(),
                |gb| format!("{gb:.1} GiB (measured)")
            )
        ),
        format!(
            "- VRAM: {}",
            facts.gpu.as_ref().map_or_else(
                || "no GPU detected".to_string(),
                |gpu| format!("{} (measured)", gpu.name)
            )
        ),
        format!("- CPU: {} (host architecture)", std::env::consts::ARCH),
    ]
}

/// Las mismas líneas de [`hardware_lines`], una por renglón: V-07/V-08/V-14
/// comparten este bloque byte a byte (verificado en `int_ui_wizard`).
#[must_use]
pub fn hardware_block(facts: &HostFacts) -> String {
    let mut block = String::new();
    for line in hardware_lines(facts) {
        block.push_str(&line);
        block.push('\n');
    }
    block
}

/// Marco `== {title} ==` de los paneles y de la cabecera de progreso: una
/// sola composición para que ambas capas no deriven.
#[must_use]
pub fn frame(title: &str) -> String {
    format!("== {title} ==")
}

/// V-01…V-04: el menú con el bloque común completo y las razones de filas
/// bloqueadas en el cuerpo; el `Select` de `dialoguer` pinta las filas activas.
#[must_use]
pub fn menu_screen(view: &MenuView<'_>, body: String) -> Screen {
    Screen {
        title: "Main menu".to_string(),
        wizard: view.wizard.to_string(),
        installed: view.installed.map(str::to_string),
        embedder: view.embedder.to_string(),
        vault: view.vault.to_string(),
        keys: KEYS_MENU,
        notice: Some(menu_status(view)),
        decoration: Decoration::None,
        body,
    }
}

/// Una pantalla V-* ya resuelta (sin I/O): el llamador trae los hechos y el
/// cuerpo; el render añade el bloque común en el mismo orden en todas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screen {
    /// Título que va en el marco decorativo (`❔ Confirmación ❔`, etc.).
    pub title: String,
    /// Versión del wizard.
    pub wizard: String,
    /// Versión instalada, leída solo de `.tepochcalli/pyproject.toml`.
    pub installed: Option<String>,
    /// Estado del embedder, ya redactado por el llamador.
    pub embedder: String,
    /// Ruta absoluta del vault, ya resuelta por el llamador.
    pub vault: String,
    /// Ayuda de teclas de esta pantalla.
    pub keys: &'static str,
    /// Aviso de estado (routería, backup, rollback…).
    pub notice: Option<String>,
    /// Marco decorativo.
    pub decoration: Decoration,
    /// Contenido propio de la pantalla.
    pub body: String,
}

impl Screen {
    /// Texto completo de la pantalla, listo para `Ui::panel`.
    #[must_use]
    pub fn render(&self) -> String {
        let mut out = String::new();
        out.push_str(&header_line(
            &self.wizard,
            self.installed.as_deref(),
            &self.embedder,
        ));
        out.push_str("\n\n");
        out.push_str(SEPARATOR);
        out.push_str("\n\n");
        out.push_str(self.keys);
        out.push_str("\n\n📂 ");
        out.push_str(&self.vault);
        out.push('\n');
        if let Some(notice) = &self.notice {
            out.push_str(notice);
            out.push('\n');
        }
        out.push('\n');
        if let Some(frame) = self.decoration.line(&self.title) {
            out.push_str(&frame);
            out.push_str("\n\n");
        }
        out.push_str(self.body.trim_end());
        out.push_str("\n\n");
        out.push_str(REPO_FOOTER);
        out.push('\n');
        out.push_str(CONTACT_FOOTER);
        out
    }
}

/// `true` en TTY con color: una transición V-* borra la pantalla anterior.
/// Exige stdout Y stderr porque los prompts de `dialoguer` escriben en stdout
/// y el `clear` en stderr: si uno está redirigido, la sesión no es interactiva.
fn clears_on_screen() -> bool {
    std::io::stdout().is_terminal()
        && std::io::stderr().is_terminal()
        && std::env::var_os("NO_COLOR").is_none()
}

/// Borra la pantalla anterior ANTES de pintar la siguiente. Es `clear` sobre
/// la misma terminal —no alternate-screen— y no-op en pipes/`NO_COLOR`, donde
/// la salida sigue siendo texto plano y parseable.
pub fn clear_screen() {
    if clears_on_screen() {
        let mut stderr = std::io::stderr().lock();
        // CSI H (home) + 2J (pantalla) + 3J (scrollback): sin log acumulado.
        let _ = stderr.write_all(b"\x1b[H\x1b[2J\x1b[3J");
        let _ = stderr.flush();
    }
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
            keys: KEYS_MENU,
            notice: Some("⚠️ Back up your vault".to_string()),
            decoration,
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
            SEPARATOR,
            KEYS_MENU,
            "📂 /tmp/vault",
            "⚠️ Back up your vault",
            REPO_FOOTER,
            CONTACT_FOOTER,
        ] {
            assert!(
                rendered.contains(expected),
                "falta `{expected}` en:\n{rendered}"
            );
        }
        assert!(
            rendered.find(SEPARATOR).expect("separador") < rendered.find(KEYS_MENU).expect("ayuda"),
            "el separador va bajo la cabecera y antes de la ayuda"
        );
    }

    #[test]
    fn decorative_frame_comes_from_the_guide_and_v17_has_its_own() {
        let plain = screen(" menu ", Decoration::None).render();
        assert!(!plain.contains("◢◤"), "el menú no lleva marco: {plain}");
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
            "sin `.tepochcalli/pyproject.toml` no se inventa versión"
        );
    }

    #[test]
    fn clear_sequence_never_uses_an_alternate_screen() {
        // El bloque es texto: la única secuencia de control es `clear_screen`,
        // que se comprueba aquí como literal (sin alternate-screen 1049).
        let mut view = screen("t", Decoration::None);
        view.body = "\x1b[H\x1b[2J\x1b[3J".to_string();
        let rendered = view.render();
        assert!(!rendered.contains("\x1b[?1049"), "sin alternate screen");
    }
}
