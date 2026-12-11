pub mod adapters;
pub mod application;
pub mod domain;
pub mod ports;

pub use application::{
    apply_trust_consent, check_prereqs_on, choose_action, compensate_phase3, compensate_phase4,
    compensate_phase5, compensate_phase6, compensate_phase7, completed_phases, config_path,
    embedder_label, embedder_rows, ensure_vault_dir, guard_offline_before_touch, home_view,
    index_meta_path, is_phase_done, is_supported_os, litellm_config_present, mark_phase_done,
    mcp_python_command, mcp_python_command_for, merge_mcp_config, payload_endpoint,
    payload_local_ready, read_completed_report, resolve_vault_dir, rollback_install,
    rollback_install_with_progress, rollback_update, run_deps_sync, run_embedder_change,
    run_install_gate, run_phase3, run_phase4, run_phase4_with, run_phase6, run_phase7, run_reindex,
    run_uninstall, run_update, run_update_with_cancel, run_venv_setup, take_install_plan,
    tool_present_in, venv_python, verify_installation, write_install_config, ChangeDeps,
    ChangeOptions, ChangeOutcome, ChangeReport, ConfigBackup, DeleteReport, HomeView, InstallPlan,
    InstallSnapshot, Phase3Report, Phase4Report, Phase5Report, Phase6Deps, Phase6Report,
    Phase7Report, Phase8Report, PrereqReport, Provenance, ReindexReport, UninstallReport,
    UpdateDeps, UpdateReport, DEFAULT_VAULT_DIR, IMPORT_CHECK, INSTALL_INTENT_PATH,
    INSTALL_STATE_PATH, MANAGED_RAG, MIN_DISK_FREE_GB, MIN_RAM_GB, MODEL_DIR_ENV, OPENCODE_JSON,
    PLACEHOLDER_MD_NAME, PLACEHOLDER_PDF_NAME, RESOURCES_DIR, RUNTIME_DIR, STAGING_DIR,
    STALE_MARKITDOWN, SUPPORTED_OS, UNINSTALL_SCOPES, UPDATE_BACKUP_PREFIX, UPDATE_EXCLUDES,
    UPDATE_SCOPES, UV_BIN_DIR, UV_MANAGED_PYTHON, UV_PROJECT_ENVIRONMENT, UV_STAGE_DIR,
    VENV_DIR_NAME,
};

pub use domain::{
    Badge, CancelToken, EmbedderChoice, ResourceFacts, Stage, VaultPath, WizardError,
};
pub use ports::{
    CommandOutput, CommandRunner, GpuInfo, GpuVendor, HostProbe, HttpClient, MenuView,
    PayloadSource, Ui,
};
