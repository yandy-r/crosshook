//! Injectable boundaries of the prefix-dependency service and their core
//! implementations.

use std::path::Path;

use crosshook_core::launch::{METHOD_PROTON_RUN, METHOD_STEAM_APPLAUNCH};
use crosshook_core::metadata::{MetadataStore, MetadataStoreError, PrefixVersionRestoreJournalRow};
use crosshook_core::platform::is_flatpak;
use crosshook_core::prefix_deps::detection::{
    detect_binary, resolve_protontricks_path, resolve_winetricks_path,
};
use crosshook_core::prefix_deps::runner::{
    normalize_prefix_path, resolve_proton_build, restore_prefix_windows_version,
    setup_prefix_with_proton, ProtonBuild,
};
use crosshook_core::prefix_deps::{
    BinaryDetectionResult, PrefixVersionRestoreOutcome, PrefixVersionRestorePlan,
};
use crosshook_core::profile::{resolve_launch_method, GameProfile, ProfileStore};

use super::tools::profile_proton_path;
use crate::jobs::processes_using_prefix;
use crate::services::BoxFuture;

/// Host detection of winetricks/protontricks.
pub(crate) trait ToolProbe: Send + Sync + 'static {
    /// Detects the tool, honouring the settings override path.
    fn detect(&self, settings_path: &str) -> BinaryDetectionResult;
    /// `winetricks` on PATH, for the protontricks fallback.
    fn winetricks_on_path(&self) -> Option<String>;
    /// `protontricks` on PATH, preferred for a Steam app's own prefix.
    fn protontricks_on_path(&self) -> Option<String>;
}

/// Storage of the Windows-version restore journal.
pub(crate) trait JournalStore: Send + Sync + 'static {
    fn is_available(&self) -> bool;
    fn load(
        &self,
        prefix: &str,
    ) -> Result<Option<PrefixVersionRestoreJournalRow>, MetadataStoreError>;
    fn list(&self) -> Result<Vec<PrefixVersionRestoreJournalRow>, MetadataStoreError>;
    fn upsert_pending(
        &self,
        row: &PrefixVersionRestoreJournalRow,
    ) -> Result<(), MetadataStoreError>;
    fn mark_failed(&self, prefix: &str, error: &str) -> Result<(), MetadataStoreError>;
    fn delete(&self, prefix: &str) -> Result<(), MetadataStoreError>;
    /// Atomically moves the row of `from` to `to` (a moved prefix).
    fn rekey(&self, from: &str, to: &str) -> Result<(), MetadataStoreError>;
}

/// Restores and verifies a prefix's Windows version.
pub(crate) trait PrefixVersionRestorer: Send + Sync + 'static {
    fn restore(
        &self,
        plan: PrefixVersionRestorePlan,
    ) -> BoxFuture<'static, PrefixVersionRestoreOutcome>;

    /// Sets the Proton prefix `prefix` up with the build at `proton_path`
    /// before an explicit repair restores it (upgrading the prefix to that
    /// build); `Err` is the sanitized reason it failed.
    fn setup_prefix(
        &self,
        prefix: String,
        proton_path: String,
    ) -> BoxFuture<'static, Result<(), String>>;
}

/// Whether a live process uses a prefix.
pub(crate) trait PrefixInUse: Send + Sync + 'static {
    fn in_use(&self, canonical_prefix: &Path) -> bool;
}

/// The Proton build a replayed winetricks restore runs with (the journal
/// keeps no Proton path).
pub(crate) trait ProtonLocator: Send + Sync + 'static {
    /// The build for the row's canonical `pfx` and profile, else (explicit
    /// repair only) the build of `requester`, the profile asking for the
    /// repair, as core's [`resolve_proton_build`] picks it: the first usable
    /// build, else the last candidate marked unusable, else `None`.
    fn proton_for(
        &self,
        canonical_prefix: &Path,
        profile_id: Option<&str>,
        requester: Option<&str>,
    ) -> Option<ProtonBuild>;
}

/// Locator that knows no build (the journal default: such a restore fails
/// closed rather than run the host's system Wine).
pub(crate) struct NoProtonLocator;

impl ProtonLocator for NoProtonLocator {
    fn proton_for(
        &self,
        _canonical_prefix: &Path,
        _profile_id: Option<&str>,
        _requester: Option<&str>,
    ) -> Option<ProtonBuild> {
        None
    }
}

/// The candidates of core's [`resolve_proton_build`], in its order:
/// 1. the prefix's own build (Proton's `config_info` next to `pfx`: its Wine
///    matches the prefix, so the restore never "updates" it, and it survives
///    a deleted profile or a row from before Proton paths were used);
/// 2. the row's profile, found by metadata id (or, for an unindexed profile,
///    by name, the id the check falls back to);
/// 3. the requesting profile of an explicit repair, offered only when one of
///    its prefix fields resolves to this `pfx` (never an unrelated profile's).
///
/// An uninstalled build falls through to the next; the last candidate is
/// kept unusable so the restore fails with "no wine and wineserver". Never
/// the host's system Wine. Blocking.
pub(crate) struct ProtonBuildLocator {
    pub(crate) profiles: ProfileStore,
    pub(crate) metadata: MetadataStore,
}

impl ProtonBuildLocator {
    fn profile_proton(&self, profile_id: &str) -> Option<String> {
        let name = self.profiles.list().ok()?.into_iter().find(|name| {
            name == profile_id
                || self
                    .metadata
                    .lookup_profile_id(name)
                    .ok()
                    .flatten()
                    .is_some_and(|id| id == profile_id)
        })?;
        let profile = self.profiles.load(&name).ok()?;
        profile_proton_path(&profile.effective_profile())
    }

    /// Profile `name` when it launches in `canonical_prefix`: its
    /// `steam.compatdata_path` for a Steam launch, its `runtime.prefix_path`
    /// for a Proton run (the fields its Proton path comes from,
    /// [`profile_proton_path`]).
    fn requester_on_prefix(&self, name: &str, canonical_prefix: &Path) -> Option<GameProfile> {
        let profile = self.profiles.load(name).ok()?.effective_profile();
        let prefix = match resolve_launch_method(&profile) {
            METHOD_STEAM_APPLAUNCH => &profile.steam.compatdata_path,
            METHOD_PROTON_RUN => &profile.runtime.prefix_path,
            _ => return None,
        };
        let uses_prefix = Some(prefix.trim())
            .filter(|path| !path.is_empty())
            .is_some_and(|path| {
                normalize_prefix_path(path)
                    .is_ok_and(|resolved| Path::new(&resolved) == canonical_prefix)
            });
        uses_prefix.then_some(profile)
    }
}

impl ProtonLocator for ProtonBuildLocator {
    fn proton_for(
        &self,
        canonical_prefix: &Path,
        profile_id: Option<&str>,
        requester: Option<&str>,
    ) -> Option<ProtonBuild> {
        let profile = || profile_id.and_then(|id| self.profile_proton(id));
        // A requester on another prefix is no candidate at all, so the
        // installing profile's build stays the last one.
        let requester = requester
            .and_then(|name| self.requester_on_prefix(name, canonical_prefix))
            .map(|profile| move || profile_proton_path(&profile));
        resolve_proton_build(
            canonical_prefix,
            &profile,
            requester
                .as_ref()
                .map(|requester| requester as &dyn Fn() -> Option<String>),
        )
    }
}

/// Core host detection.
pub(crate) struct CoreToolProbe;

impl ToolProbe for CoreToolProbe {
    fn detect(&self, settings_path: &str) -> BinaryDetectionResult {
        detect_binary(settings_path)
    }

    fn winetricks_on_path(&self) -> Option<String> {
        resolve_winetricks_path()
    }

    fn protontricks_on_path(&self) -> Option<String> {
        resolve_protontricks_path()
    }
}

/// The metadata-store journal table.
pub(crate) struct MetadataJournalStore(pub(crate) MetadataStore);

impl JournalStore for MetadataJournalStore {
    fn is_available(&self) -> bool {
        self.0.is_available()
    }

    fn load(
        &self,
        prefix: &str,
    ) -> Result<Option<PrefixVersionRestoreJournalRow>, MetadataStoreError> {
        self.0.load_prefix_version_restore(prefix)
    }

    fn list(&self) -> Result<Vec<PrefixVersionRestoreJournalRow>, MetadataStoreError> {
        self.0.list_prefix_version_restores()
    }

    fn upsert_pending(
        &self,
        row: &PrefixVersionRestoreJournalRow,
    ) -> Result<(), MetadataStoreError> {
        self.0.upsert_prefix_version_restore(row)
    }

    fn mark_failed(&self, prefix: &str, error: &str) -> Result<(), MetadataStoreError> {
        self.0.mark_prefix_version_restore_failed(prefix, error)
    }

    fn delete(&self, prefix: &str) -> Result<(), MetadataStoreError> {
        self.0.delete_prefix_version_restore(prefix)
    }

    fn rekey(&self, from: &str, to: &str) -> Result<(), MetadataStoreError> {
        self.0.rekey_prefix_version_restore(from, to)
    }
}

/// Core restore + `system.reg` verification (90 s timeout), and core prefix
/// setup (120 s timeout).
pub(crate) struct CoreRestorer;

impl PrefixVersionRestorer for CoreRestorer {
    fn restore(
        &self,
        plan: PrefixVersionRestorePlan,
    ) -> BoxFuture<'static, PrefixVersionRestoreOutcome> {
        Box::pin(async move { restore_prefix_windows_version(&plan).await })
    }

    fn setup_prefix(
        &self,
        prefix: String,
        proton_path: String,
    ) -> BoxFuture<'static, Result<(), String>> {
        Box::pin(async move { setup_prefix_with_proton(&prefix, &proton_path).await })
    }
}

/// `/proc/*/environ` scan for processes whose `WINEPREFIX` or
/// `STEAM_COMPAT_DATA_PATH` is the prefix (canonical path comparison).
///
/// Under Flatpak host processes are invisible to the sandbox `/proc`, so the
/// probe fails closed: the prefix is reported in use and its row waits for an
/// explicit repair.
pub(crate) struct ProcPrefixInUse;

impl PrefixInUse for ProcPrefixInUse {
    fn in_use(&self, canonical_prefix: &Path) -> bool {
        prefix_in_use_with(canonical_prefix, is_flatpak())
    }
}

/// [`ProcPrefixInUse`] with an explicit Flatpak decision.
pub(crate) fn prefix_in_use_with(canonical_prefix: &Path, flatpak: bool) -> bool {
    flatpak || !processes_using_prefix(canonical_prefix).is_empty()
}
