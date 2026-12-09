//! Pure installer domain: phases, vault path, embedder menu, errors.
//!
//! No I/O here: no filesystem, process, or network access, no `adapters/`,
//! no third-party infra crates — only std core types plus `thiserror`.

pub mod cancel;
pub mod clock;
pub mod embedder;
pub mod error;
pub mod failure;
pub mod menu;
pub mod phase;
pub mod plan;
pub mod version;

pub use cancel::CancelToken;
pub use embedder::{
    is_sha40_revision, is_valid_device, Badge, EmbedderChoice, Provider, ResourceFacts,
};
pub use error::WizardError;
pub use menu::{
    choose, installed_state, menu_spec, InstalledState, MenuAction, MenuButton, MenuSpec,
};
pub use phase::Stage;
pub use plan::VaultPath;
pub use version::Version;
