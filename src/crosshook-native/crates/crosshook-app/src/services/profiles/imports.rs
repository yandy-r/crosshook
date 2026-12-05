//! Lutris and community import facades.
//!
//! Both run the core importer under the writer lock, so an import
//! cannot interleave with another profile write, then queue the shared
//! effects (observe → `Import` revision → health invalidation) and publish
//! one `Imported` event naming every written profile. The Lutris import can
//! additionally report each entry's terminal status as it is settled, inside
//! that same commit.

use std::path::PathBuf;

use crosshook_core::metadata::{ConfigRevisionSource, SyncSource};
use crosshook_core::profile::lutris_import::apply_lutris_import_with_progress;
use crosshook_core::profile::{
    import_community_profile_contents, CommunityImportResult, GameProfile, LutrisImportEntry,
    LutrisImportOutcome, LutrisImportProgress, LutrisImportResult,
};

use super::types::{Effect, Persisted, ProfileCommit, ProfileMutation};
use super::writer::CommitContext;
use super::ProfileWriter;
use crate::{AppError, ProfileChangeReason};

impl ProfileWriter {
    /// Imports the selected Lutris entries, each under a unique profile name.
    /// Per-entry failures and skipped entries are reported in the result,
    /// not as errors. Publishes `Imported` with the written names; nothing
    /// when no entry was written.
    ///
    /// # Errors
    /// Only pipeline failures (cancellation); advisory metadata failures are
    /// returned as commit warnings.
    pub async fn import_lutris(
        &self,
        entries: Vec<LutrisImportEntry>,
    ) -> Result<ProfileCommit<LutrisImportResult>, AppError> {
        self.import_lutris_with_progress(entries, |_| {}).await
    }

    /// Like [`Self::import_lutris`], additionally reporting each entry's
    /// terminal status through `on_progress` as soon as it is settled.
    ///
    /// The whole batch is one commit: it holds the writer lock from the
    /// first entry to the one `Imported` event, so the callback runs under
    /// that lock on the blocking pool and must not block or write profiles.
    ///
    /// # Errors
    /// Only pipeline failures (cancellation); advisory metadata failures are
    /// returned as commit warnings.
    pub async fn import_lutris_with_progress(
        &self,
        entries: Vec<LutrisImportEntry>,
        on_progress: impl FnMut(LutrisImportProgress) + Send + 'static,
    ) -> Result<ProfileCommit<LutrisImportResult>, AppError> {
        self.commit(
            LutrisImport {
                entries,
                on_progress: Box::new(on_progress),
            },
            ProfileChangeReason::Imported,
        )
        .await
    }

    /// Imports a community profile manifest as a new profile and seeds its
    /// display-only version snapshot from the manifest metadata. `contents`
    /// is the manifest the caller already read through its containment
    /// check (the writer never reopens `path`, which only names the source).
    /// The profile takes the derived name, or the first free `<name>-N` when
    /// that name is taken, so an existing profile is never overwritten; the
    /// collision check runs under the writer lock. Publishes `Imported` with
    /// the name actually written ([`CommunityImportResult::profile_name`]).
    ///
    /// # Errors
    /// Unreadable or invalid manifest, unsupported schema version, no free
    /// name, or a profile write failure; nothing is published in those cases.
    pub async fn import_community(
        &self,
        path: PathBuf,
        contents: String,
    ) -> Result<ProfileCommit<CommunityImportResult>, AppError> {
        self.commit(
            CommunityImport { path, contents },
            ProfileChangeReason::Imported,
        )
        .await
    }
}

/// Observe (`source`), `Import` revision and health invalidation of one
/// imported profile.
pub(super) fn import_effects(
    effects: &mut Vec<Effect>,
    name: &str,
    profile: GameProfile,
    source: SyncSource,
) {
    effects.push(Effect::ObserveWrite {
        name: name.to_string(),
        profile: profile.clone(),
        source,
        source_profile_id: None,
    });
    effects.push(Effect::Revision {
        name: name.to_string(),
        profile,
        source: ConfigRevisionSource::Import,
        source_revision_id: None,
    });
    effects.push(Effect::InvalidateHealth {
        name: name.to_string(),
    });
}

/// Commit mutation for [`ProfileWriter::import_lutris`] and
/// [`ProfileWriter::import_lutris_with_progress`].
struct LutrisImport {
    entries: Vec<LutrisImportEntry>,
    /// Receives each entry's terminal status as it is settled under the lock.
    on_progress: Box<dyn FnMut(LutrisImportProgress) + Send>,
}

impl ProfileMutation for LutrisImport {
    type Output = LutrisImportResult;

    fn accepts(&self, reason: &ProfileChangeReason) -> bool {
        matches!(reason, ProfileChangeReason::Imported)
    }

    fn persist(self, ctx: &CommitContext<'_>) -> Result<Persisted<LutrisImportResult>, AppError> {
        let Self {
            entries,
            on_progress,
        } = self;
        let result = apply_lutris_import_with_progress(ctx.profiles, entries, on_progress);
        let mut effects = Vec::with_capacity(result.imported_count * 3);
        let mut names = Vec::with_capacity(result.imported_count);
        for entry in &result.results {
            if entry.outcome != LutrisImportOutcome::Imported {
                continue;
            }
            let Some(name) = entry.profile_name.as_deref() else {
                continue;
            };
            import_effects(
                &mut effects,
                name,
                entry.entry.mapped.clone(),
                SyncSource::LutrisImport,
            );
            names.push(name.to_string());
        }
        Ok(Persisted {
            output: result,
            effects,
            names: (!names.is_empty()).then_some(names),
        })
    }
}

/// Commit mutation for [`ProfileWriter::import_community`].
struct CommunityImport {
    path: PathBuf,
    contents: String,
}

impl ProfileMutation for CommunityImport {
    type Output = CommunityImportResult;

    fn accepts(&self, reason: &ProfileChangeReason) -> bool {
        matches!(reason, ProfileChangeReason::Imported)
    }

    fn persist(
        self,
        ctx: &CommitContext<'_>,
    ) -> Result<Persisted<CommunityImportResult>, AppError> {
        let result =
            import_community_profile_contents(&self.path, &self.contents, &ctx.profiles.base_path)?;
        let name = result.profile_name.clone();
        let mut effects = Vec::with_capacity(4);
        import_effects(
            &mut effects,
            &name,
            result.profile.clone(),
            SyncSource::Import,
        );

        // Display-only version seed from community metadata (BR-8/W3):
        // game_version → human_game_ver, steam_build_id stays None.
        let metadata = &result.manifest.metadata;
        let non_empty = |value: &str| (!value.is_empty()).then(|| value.to_string());
        let trainer_version = non_empty(&metadata.trainer_version);
        let human_game_ver = non_empty(&metadata.game_version);
        if trainer_version.is_some() || human_game_ver.is_some() {
            effects.push(Effect::SeedVersionSnapshot {
                name: name.clone(),
                steam_app_id: result.profile.steam.app_id.trim().to_string(),
                trainer_version,
                human_game_ver,
            });
        }

        Ok(Persisted {
            output: result,
            effects,
            names: Some(vec![name]),
        })
    }
}
