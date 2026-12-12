//! Etapas por operación (ADR-023 §4.1): Install I1–I5, Update U1–U5,
//! Change C1–C3, Delete D1–D3, Remove R1–R4. El preámbulo
//! (preflight de red, prereqs, destino) no se numera: corre siempre,
//! antes de la primera etapa, y no deja marcador.

/// Etapa de una operación del wizard, en orden de ejecución global.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// I1: unión de árboles del payload + merge `mcp.servers` (define `MODEL_DIR`).
    I1,
    /// I2: descarga del modelo vía CLI de HF a `<MODEL_DIR>/<slug>@<sha>/`.
    I2,
    /// I3: escribe solo `.tepochcalli/tepochcalli.toml`.
    I3,
    /// I4: puerta V-19, bootstrap del `uv` pineado y creación del venv.
    I4,
    /// I5: deps en el venv + gate `test-embed` + `index-meta.json` + verificación.
    I5,
    /// U1: backup de los 2 configs.
    U1,
    /// U2: actualización de la configuración.
    U2,
    /// U3: copia de las 3 entradas gestionadas.
    U3,
    /// U4: actualización del venv.
    U4,
    /// U5: actualización de las dependencias.
    U5,
    /// C1: lista `MODEL_DIR` (cambiar modelo).
    C1,
    /// C2: descarga del modelo nuevo (acumula, sin auto-GC).
    C2,
    /// C3: actualiza `[embedding]` del TOML.
    C3,
    /// D1: lista `MODEL_DIR` (borrar modelo).
    D1,
    /// D2: borra el snapshot del modelo activo.
    D2,
    /// D3: vacía las variables del TOML afectadas.
    D3,
    /// R1: lista los modelos instalados.
    R1,
    /// R2: elimina `.opencode/` + `opencode.json`.
    R2,
    /// R3: elimina `MODEL_DIR`.
    R3,
    /// R4: elimina `.tepochcalli/`.
    R4,
}

impl Stage {
    /// Posición en el orden global (0 para I1 .. 19 para R4).
    #[must_use]
    pub fn order_index(self) -> u8 {
        self as u8
    }

    /// Nombre corto de la etapa (`"I1"` .. `"R4"`).
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::I1 => "I1",
            Self::I2 => "I2",
            Self::I3 => "I3",
            Self::I4 => "I4",
            Self::I5 => "I5",
            Self::U1 => "U1",
            Self::U2 => "U2",
            Self::U3 => "U3",
            Self::U4 => "U4",
            Self::U5 => "U5",
            Self::C1 => "C1",
            Self::C2 => "C2",
            Self::C3 => "C3",
            Self::D1 => "D1",
            Self::D2 => "D2",
            Self::D3 => "D3",
            Self::R1 => "R1",
            Self::R2 => "R2",
            Self::R3 => "R3",
            Self::R4 => "R4",
        }
    }

    /// Literal visible en inglés (ADR-023 §4.1, spinner de la vista).
    #[must_use]
    pub fn ui_label(self) -> &'static str {
        match self {
            Self::I1 | Self::U3 => "Copying workspace files…",
            Self::I2 | Self::C2 => "Downloading embedding model…",
            Self::I3 | Self::C3 => "Writing configuration…",
            Self::I4 => "Creating virtual environment…",
            Self::I5 => "Installing dependencies…",
            Self::U1 => "Backing up configurations…",
            Self::U2 => "Updating configuration…",
            Self::U4 => "Updating virtual environment…",
            Self::U5 => "Updating dependencies…",
            Self::C1 | Self::D1 | Self::R1 => "Scanning installed models…",
            Self::D2 => "Deleting embedding model…",
            Self::D3 => "Clearing configuration…",
            Self::R2 => "Removing harness files…",
            Self::R3 => "Removing embedding models…",
            Self::R4 => "Removing runtime files…",
        }
    }

    /// Todas las etapas en orden de ejecución global.
    #[must_use]
    pub fn all() -> [Self; 20] {
        [
            Self::I1,
            Self::I2,
            Self::I3,
            Self::I4,
            Self::I5,
            Self::U1,
            Self::U2,
            Self::U3,
            Self::U4,
            Self::U5,
            Self::C1,
            Self::C2,
            Self::C3,
            Self::D1,
            Self::D2,
            Self::D3,
            Self::R1,
            Self::R2,
            Self::R3,
            Self::R4,
        ]
    }

    /// Solo Install, en orden: lo que `--resume` y el rollback del install recorren.
    #[must_use]
    pub fn install_all() -> [Self; 5] {
        [Self::I1, Self::I2, Self::I3, Self::I4, Self::I5]
    }
}

#[cfg(test)]
mod tests {
    //! Tier 1: `order_index` alimenta resume/rollback y `name` es lo que
    //! pinta el panel de fallo, así que ambos deben seguir únicos y completos.

    use super::Stage;

    #[test]
    fn all_son_las_veinte_etapas_en_orden_de_operacion() {
        assert_eq!(Stage::all().len(), 20);
        assert_eq!(
            &Stage::all()[..5],
            &Stage::install_all(),
            "Install abre el orden global"
        );
    }

    #[test]
    fn order_index_is_positional_therefore_strictly_increasing_and_unique() {
        // Equality with the position proves both properties in one table: a
        // duplicate or an out-of-order variant breaks it immediately.
        for (position, stage) in Stage::all().iter().enumerate() {
            assert_eq!(
                usize::from(stage.order_index()),
                position,
                "{stage:?} must sit at position {position}"
            );
        }
    }

    #[test]
    fn name_is_non_empty_and_unique() {
        let mut seen: Vec<&str> = Vec::new();
        for stage in Stage::all() {
            let name = stage.name();
            assert!(!name.is_empty(), "{stage:?} has no printable name");
            assert!(!seen.contains(&name), "duplicate stage name {name}");
            seen.push(name);
        }
    }

    #[test]
    fn install_names_match_the_order_index() {
        for (position, stage) in Stage::install_all().iter().enumerate() {
            assert_eq!(
                stage.name(),
                format!("I{}", position + 1).as_str(),
                "{stage:?} name/order mismatch"
            );
        }
    }

    #[test]
    fn ui_labels_are_the_adr_literals_in_english() {
        assert_eq!(Stage::I1.ui_label(), "Copying workspace files…");
        assert_eq!(Stage::I2.ui_label(), "Downloading embedding model…");
        assert_eq!(Stage::I3.ui_label(), "Writing configuration…");
        assert_eq!(Stage::I4.ui_label(), "Creating virtual environment…");
        assert_eq!(Stage::I5.ui_label(), "Installing dependencies…");
        for stage in Stage::all() {
            assert!(!stage.ui_label().is_empty(), "{stage:?} has no UI literal");
        }
    }
}
