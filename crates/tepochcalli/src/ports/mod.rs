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

pub use host::{GpuInfo, HostFacts, HostProbe};
pub use net::HttpClient;
pub use payload::{MergeReport, PayloadSource};
pub use proc::{CommandOutput, CommandRunner};
pub use ui::{
    advance_active_stage, clear_screen, current_live_output, emit_log, emit_milestone,
    emit_progress, full_line, has_active_progress, is_progress_line, milestone_line,
    normalize_line, progress_header, run_stage, screen_line, set_active_progress,
    set_active_stage_label, set_live_output, LiveOutput, MenuView, Progress, ProgressSpec, Ui,
    ESC_ROLLBACK_WARNING, MAX_LOG_COLS, NO_DEFAULT,
};
