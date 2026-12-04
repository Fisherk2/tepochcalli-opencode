//! Binary-only CLI modules split out of `main.rs` (pure relocations: the
//! messages, exit codes and phase order are byte-identical). They never
//! cross `lib.rs` — the `application::*` public exports are unchanged.

mod cancel_aware;
mod commands;
mod flags;
mod home;
mod install;
mod install_phases;
mod report;
mod usage;

pub(crate) use commands::{
    run_config_embedder, run_reindex_cmd, run_uninstall_cmd, run_update_cmd,
};
pub(crate) use home::run_home_cmd;
pub(crate) use install::run_install;
pub(crate) use usage::{bare_config, print_help, print_version, unknown};
