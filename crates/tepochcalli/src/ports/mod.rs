//! Hexagonal ports: the wizard's seams to the outside world (T4).
//!
//! Ports depend on `domain` only (never on `adapters/` or infra crates), so
//! T5 adapters and `tests/common` fakes are interchangeable behind them.
//! No `FileSystem` port on purpose (D26): compensation tests run on a real
//! `tempfile` dir.

pub mod host;
pub mod net;
pub mod payload;
pub mod proc;
pub mod ui;

pub use host::{GpuInfo, GpuProbeOutcome, GpuVendor, HostFacts, HostProbe};
pub use net::{HttpClient, HttpPostError};
pub use payload::{MergeReport, PayloadSource};
pub use proc::{CommandOutput, CommandRunner};
pub use ui::{
    advance_active_stage, clear_screen, clears_on_screen, cuda_unavailable_note,
    current_live_output, emit_log, emit_milestone, emit_progress, emit_warn, esc_rollback_warning,
    full_line, hardware_block, hardware_lines, has_active_progress, header_line, is_progress_line,
    menu_screen, menu_status, milestone_line, normalize_line, operation_screen, rollback_screen,
    run_stage, screen_line, set_active_progress, set_active_stage_label, set_live_output,
    Decoration, LiveOutput, MenuView, Progress, ProgressSpec, Screen, Ui, CONTACT_FOOTER,
    KEYS_MENU, KEYS_OPERATION, MAX_LOG_COLS, NO_DEFAULT, REPO_FOOTER, SEPARATOR,
};
