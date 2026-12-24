//! Construction of the service for `crosshook-cli`.
//!
//! The CLI runs one launch per process, beside a possibly running GUI, so it
//! cannot go through `App::bootstrap` (single-instance lock, startup jobs). It
//! builds one service over its own stores instead; that service owns the
//! process's only session registry. Everything else is the shared pipeline.

use std::path::PathBuf;

use crosshook_core::metadata::MetadataStore;
use crosshook_core::profile::ProfileStore;
use crosshook_core::runtime_files::PrivateDir;
use crosshook_core::settings::SettingsStore;

use super::{HelperSource, LaunchService};
use crate::events::EventBus;
use crate::jobs::{slugify_target, LogDir};

/// The CLI's log name prefix; the diagnostic bundle files `cli-*.log` under
/// `logs/launch-cli`.
const CLI_LOG_PREFIX: &str = "cli";

/// What differs between a CLI launch and a GUI launch.
#[derive(Debug, Clone)]
pub struct CliLaunchOptions {
    /// Profile being launched; the log is named after it.
    pub profile_name: String,
    /// `--scripts-dir`: resolve helper scripts from exactly this directory
    /// instead of the detected roots.
    pub scripts_dir: Option<PathBuf>,
    /// Whether the profile is the one the metadata database describes under
    /// this name. When false (a profile from another directory), nothing keyed
    /// by profile name is read or written: no history, snapshot, known-good
    /// tag or profile advisory. The shared UMU GAMEID cache stays in use.
    pub record_profile: bool,
}

impl LaunchService {
    /// Builds the service for one CLI process.
    ///
    /// Session logs are named `cli-<profile slug>-<millis>.log` in `log_dir`.
    /// A named `scripts_dir` narrows helper resolution, never loosens it: the
    /// script must pass the same core trust check as an installed one (owner,
    /// file and directory modes, sibling helpers) on every launch.
    pub fn for_cli(
        profiles: ProfileStore,
        settings: SettingsStore,
        metadata: MetadataStore,
        log_dir: PrivateDir,
        options: CliLaunchOptions,
    ) -> Self {
        let mut service = Self::new(
            profiles,
            settings,
            metadata,
            EventBus::default(),
            None,
            LogDir::fixed(log_dir),
        );
        service.log_name = Some((
            CLI_LOG_PREFIX,
            slugify_target(&options.profile_name, "profile"),
        ));
        service.hooks_follow_steam_game = false;
        if !options.record_profile {
            service.metadata = MetadataStore::disabled();
        }
        if let Some(dir) = options.scripts_dir {
            service.helpers = HelperSource::Directory(dir);
        }
        service
    }
}
