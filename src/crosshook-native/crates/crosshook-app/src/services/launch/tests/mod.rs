//! `LaunchService` tests. `helpers` is the shared harness (frozen in B1); each
//! slice owns its own file.

mod cascade;
mod cli;
mod diagnostics;
mod external_watch;
mod finalizer;
mod gamescope;
mod helpers;
mod inherited_env;
mod parity;
mod portal;
mod proton_watch;
mod queries;
mod request_golden;
mod sessions;
mod snapshot;
mod snapshot_manual_versions;
mod snapshot_missing_manifest;
mod start;
mod steam_cascade;
mod steam_hooks;
mod steam_trainer;
mod steam_watch;
mod steam_watch_early_exit;
mod streaming;
mod teardown_override;
mod warnings;
