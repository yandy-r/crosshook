//! Prefix dependency (winetricks/protontricks) checks and installs, run as
//! supervised jobs (installs keyed on the canonical prefix; the read-only
//! check unkeyed), with the restart-safe
//! Windows-version restore journal and its startup recovery.

mod check;
mod check_job;
mod install;
mod journal;
mod messages;
mod recovery;
mod repair;
mod seams;
mod status;
mod tool_status;
mod tools;
mod types;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crosshook_core::metadata::MetadataStore;
use crosshook_core::prefix_deps::runner::CHECK_TIMEOUT;
use crosshook_core::profile::ProfileStore;
use crosshook_core::settings::SettingsStore;

use crate::jobs::{JobRegistry, LogDir};

pub use messages::{
    msg_already_installing, MSG_APP_ID_REQUIRED, MSG_NO_TOOL_CHECK, MSG_NO_TOOL_INSTALL,
    MSG_OFFLINE, MSG_PROTONTRICKS_PREFIX_MISMATCH, MSG_REPAIR_REQUIRED, MSG_SETTINGS_PATH_UNUSABLE,
};
pub use status::PrefixActivity;
pub use tools::{
    is_steam_compatdata_prefix, profile_proton_path, profile_steam_app_id, resolve_tool,
    ResolvedTool, ToolContext, ToolSelectionError,
};
pub(crate) use types::{completion_payload, DepLogPayload};
pub use types::{
    DepCompletePayload, DepInstallCompletion, DependencyToolStatus, LastRecovery,
    PrefixVersionRepairStatus, RecoveryOutcome, RepairProton, RepairProtonSource, ToolFallback,
};

use check_job::{default_scope_sweep, ScopeSweep};
use journal::{PrefixVersionJournal, RecoveryResult};
use seams::{
    CoreRestorer, CoreToolProbe, MetadataJournalStore, ProcPrefixInUse, ProtonBuildLocator,
    ToolProbe,
};
#[cfg(test)]
use seams::{JournalStore, PrefixInUse, PrefixVersionRestorer, ProtonLocator};

/// Registry kind of a `list-installed` check job (unkeyed).
pub const PREFIX_DEPS_CHECK_JOB_KIND: &str = "prefix-deps-check";
/// Registry kind of a dependency install job.
pub const PREFIX_DEPS_INSTALL_JOB_KIND: &str = "prefix-deps-install";
/// Registry kind of an explicit Windows-version repair job.
pub const PREFIX_REPAIR_JOB_KIND: &str = "prefix-version-repair";
/// Registry kind of an automatic (startup) recovery job.
pub const PREFIX_RECOVERY_JOB_KIND: &str = "prefix-version-recovery";

/// Last automatic recovery per canonical prefix, for this session only.
#[derive(Clone, Default)]
pub(crate) struct RecoveryLedger(Arc<Mutex<HashMap<String, LastRecovery>>>);

impl RecoveryLedger {
    /// Records `result` for `canonical`: `Restored` → restored; a failed
    /// restore, cleanup or corrupt row → failed with its error. Other results
    /// leave the entry unchanged.
    pub(crate) fn record(&self, canonical: &str, result: &RecoveryResult) {
        let entry = match result {
            RecoveryResult::Restored => LastRecovery {
                outcome: RecoveryOutcome::Restored,
                message: None,
            },
            RecoveryResult::RestoreFailed { error }
            | RecoveryResult::CleanupFailed { error }
            | RecoveryResult::Corrupt { error } => LastRecovery {
                outcome: RecoveryOutcome::Failed,
                message: Some(error.clone()),
            },
            RecoveryResult::Clean
            | RecoveryResult::SkippedFailed
            | RecoveryResult::SkippedInUse
            | RecoveryResult::SkippedBusy
            | RecoveryResult::SkippedCancelled
            | RecoveryResult::StoreUnavailable => return,
        };
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(canonical.to_string(), entry);
    }

    /// Forgets the recorded recovery of `canonical` (an explicit repair
    /// superseded it; repairs are never reported as automatic recoveries).
    pub(crate) fn clear(&self, canonical: &str) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(canonical);
    }

    /// The last recorded recovery of `canonical`.
    pub(crate) fn get(&self, canonical: &str) -> Option<LastRecovery> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(canonical)
            .cloned()
    }
}

/// Toolkit-independent prefix dependency operations.
#[derive(Clone)]
pub struct PrefixDepsService {
    settings: SettingsStore,
    profiles: ProfileStore,
    metadata: MetadataStore,
    jobs: JobRegistry,
    journal: PrefixVersionJournal,
    tools: Arc<dyn ToolProbe>,
    recoveries: RecoveryLedger,
    log_dir: LogDir,
    /// How long a `list-installed` check may run.
    check_timeout: Duration,
    /// Ends a timed-out or cancelled check's processes.
    scope_sweep: ScopeSweep,
}

impl PrefixDepsService {
    /// Builds the service over the shared stores and job registry with the
    /// core tool detection, metadata journal, restorer and `/proc` probe;
    /// install logs are created in `log_dir` (the private directory resolved
    /// at bootstrap).
    pub fn new(
        settings: SettingsStore,
        profiles: ProfileStore,
        metadata: MetadataStore,
        jobs: JobRegistry,
        log_dir: LogDir,
    ) -> Self {
        let journal = PrefixVersionJournal::new(
            Arc::new(MetadataJournalStore(metadata.clone())),
            Arc::new(CoreRestorer),
            Arc::new(ProcPrefixInUse),
        )
        .with_proton_locator(Arc::new(ProtonBuildLocator {
            profiles: profiles.clone(),
            metadata: metadata.clone(),
        }));
        Self {
            settings,
            profiles,
            metadata,
            jobs,
            journal,
            tools: Arc::new(CoreToolProbe),
            recoveries: RecoveryLedger::default(),
            log_dir,
            check_timeout: CHECK_TIMEOUT,
            scope_sweep: default_scope_sweep(),
        }
    }

    /// Builds the service with injected seams and log directory.
    #[cfg(test)]
    pub(crate) fn with_seams(
        settings: SettingsStore,
        profiles: ProfileStore,
        metadata: MetadataStore,
        jobs: JobRegistry,
        store: Arc<dyn JournalStore>,
        restorer: Arc<dyn PrefixVersionRestorer>,
        in_use: Arc<dyn PrefixInUse>,
        tools: Arc<dyn ToolProbe>,
        proton: Arc<dyn ProtonLocator>,
        log_dir: LogDir,
    ) -> Self {
        Self {
            settings,
            profiles,
            metadata,
            jobs,
            journal: PrefixVersionJournal::new(store, restorer, in_use).with_proton_locator(proton),
            tools,
            recoveries: RecoveryLedger::default(),
            log_dir,
            check_timeout: CHECK_TIMEOUT,
            scope_sweep: default_scope_sweep(),
        }
    }

    /// The service with a `list-installed` timeout of `timeout`.
    #[cfg(test)]
    pub(crate) fn with_check_timeout(mut self, timeout: Duration) -> Self {
        self.check_timeout = timeout;
        self
    }

    /// The service with the check sweep `sweep`.
    #[cfg(test)]
    pub(crate) fn with_scope_sweep(mut self, sweep: ScopeSweep) -> Self {
        self.scope_sweep = sweep;
        self
    }

    /// The job registry the service's jobs run on.
    #[cfg(test)]
    pub(crate) fn jobs(&self) -> &JobRegistry {
        &self.jobs
    }
}

static_assertions::assert_impl_all!(PrefixDepsService: Send, Sync);

#[cfg(test)]
mod tests;
