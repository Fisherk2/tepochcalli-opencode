//! Real adapters behind the T4 ports (T5): OS processes, HTTP, host probe.
//!
//! Each adapter maps its failures to [`crate::domain::WizardError`] with
//! `map_err` — no `unwrap`/`expect` in this tree.

pub mod archive;
pub mod embedder_v12;
pub mod fetch;
pub mod host;
pub mod http;
pub mod logging;
pub mod payload;
pub mod std_proc;
pub mod ui;
pub mod ui_progress;
pub mod ui_screen;
pub mod ui_wizard;
pub mod ui_wizard_model;

pub use host::{find_tool_in, path_dirs, SysHostProbe};
pub use http::UreqHttpClient;
pub use payload::{
    embedded_payload_dir, is_loopback_base, merge_tree, mirror_http_non_loopback, redact_url,
    LocalPayload, ReleasePayload, ENV_PAYLOAD_DIR,
};
pub use std_proc::StdCommandRunner;
pub use ui::{HeadlessUi, TtyUi};
pub use ui_screen::clear_screen;
