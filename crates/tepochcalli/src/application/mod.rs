//! Application layer: installer use-cases over the T4 ports (T7).
//!
//! Depends on `domain` + `ports` only — never on `adapters/` (hexagonal
//! rule, same direction as `domain/`).

mod config_migration;
pub(crate) mod deps_delta;
mod embedder_config;
mod embedder_delete;
mod embedder_estimate;
mod embedder_flow;
mod embedder_gate;
pub mod embedder_menu;
mod embedder_options;
mod embedder_pick;
mod embedder_probe;
mod embedder_snapshots;
pub mod embedder_stages;
mod embedder_types;
pub mod failure;
pub(crate) mod flow_cli;
pub mod flow_contract;
mod hf_cli;
pub use embedder_gate::take_gate_stage;
pub use embedder_probe::{probe_api_model, ApiProbeOutcome};
pub use flow_contract::{take_gate_cause, GateCause};
mod home;
mod installed;
pub mod installed_extra;
pub mod installer;
mod installer_venv;
pub mod maintenance;
pub mod model_dir;
pub mod model_download;
pub mod phase7;
pub mod phase8;
mod phase8_verify;
mod preflight;
mod prereqs;
#[cfg(unix)]
mod removal;
mod remove_stages;
mod resume;
mod rollback;
mod rollback_verify;
mod snapshots;
pub mod staging;
pub mod text;
pub mod update;
mod update_backup;
pub use embedder_delete::DeleteReport;
pub use embedder_menu::{
    apply_trust_consent, compensate_phase6, config_path, download_preview, embedder_rows,
    litellm_config_present, probe_download_line, read_completed_report, remember_download_preview,
    run_install_gate, run_phase6, take_install_plan, write_install_config, InstallPlan, LastProbe,
    Phase6Deps, Phase6Report, Provenance,
};
pub(crate) use embedder_snapshots::{
    entry_is_active, materialized_snapshots, prompt_snapshot_choice, SnapshotChoice,
};
pub use embedder_snapshots::{
    format_weights, list_snapshots, snapshot_row, snapshot_rows, v11_options, SnapshotEntry,
};
pub use embedder_stages::{
    run_embedder_change, ChangeDeps, ChangeOptions, ChangeOutcome, ChangeReport,
};
pub use home::{choose_action, embedder_label, home_view, HomeView};
pub use installed::{
    embedder_header, embedder_presence, installed_version, wizard_version, EmbedderPresence,
};
pub use installer::{
    check_prereqs_on, compensate_phase3, compensate_phase4, compensate_phase5, completed_phases,
    confirm_dependencies, ensure_vault_dir, guard_offline_before_touch, is_phase_done,
    is_supported_os, mark_phase_done, offer_cpu_retry, payload_local_ready, resolve_vault_dir,
    run_deps_sync, run_phase3, run_phase4, run_phase4_with, run_venv_setup, should_offer_cpu_retry,
    tool_present_in, uv_binary_name, v19_gate, v20_gate, venv_python, Phase3Report, Phase4Report,
    Phase5Report, PrereqReport, DEFAULT_VAULT_DIR, IMPORT_CHECK, INSTALL_INTENT_PATH,
    INSTALL_STATE_PATH, MIN_DISK_FREE_GB, MIN_RAM_GB, PLACEHOLDER_MD_NAME, PLACEHOLDER_PDF_NAME,
    RESOURCES_DIR, RUNTIME_DIR, SUPPORTED_OS, UV_BIN_DIR, UV_MANAGED_PYTHON,
    UV_PROJECT_ENVIRONMENT, UV_STAGE_DIR, VENV_DIR_NAME,
};
pub use maintenance::{
    run_uninstall, run_uninstall_with_cancel, UninstallReport, UNINSTALL_SCOPES,
};
pub use phase7::{compensate_phase7, index_meta_path, run_phase7, Phase7Report};
pub use phase8::{
    mcp_python_command, mcp_python_command_for, merge_mcp_config, verify_installation,
    Phase8Report, MANAGED_RAG, MODEL_DIR_ENV, OPENCODE_JSON, STALE_MARKITDOWN,
};
pub use preflight::payload_endpoint;
pub use rollback::{
    rollback_install, rollback_install_with_progress, InstallSnapshot, RollbackReport,
};
pub use staging::STAGING_DIR;
pub use update::{
    run_update, run_update_with_cancel, UpdateDeps, UpdateReport, UPDATE_BACKUP_PREFIX,
    UPDATE_EXCLUDES, UPDATE_SCOPES,
};
pub use update_backup::{backup_configs, rollback_update, ConfigBackup};
