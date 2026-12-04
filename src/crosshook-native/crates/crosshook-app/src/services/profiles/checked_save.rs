//! Full-profile autosaves that compare and merge against disk under the writer lock.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash as _, Hasher as _};

use crosshook_core::profile::{normalize_profile, GameProfile, ProfileStore, ProfileStoreError};

use super::lifecycle::persist_full_save;
use super::reads::profile_for_edit;
use super::types::{Persisted, ProfileCommit, ProfileMutation};
use super::writer::CommitContext;
use super::ProfileWriter;
use crate::{AppError, ProfileChangeReason, WriteOrigin};

/// The outcome of an autosave that can decline a stale revision.
#[derive(Debug)]
pub enum CheckedProfileSave {
    /// The saved profile as loaded for editing.
    Committed(Box<GameProfile>),
    /// The profile changed before the write acquired the lock. Nothing was written.
    ChangedOnDisk {
        /// The current, runtime-only revision.
        revision: String,
    },
}

/// Hashes the profile as a full save would normalize it, excluding unknown
/// keys. The hash is runtime-only and is also used to predict an autosave's
/// revision from a draft.
#[must_use]
pub fn profile_revision(profile: GameProfile) -> String {
    let mut profile = normalize_profile(profile);
    profile.clear_extra();
    let mut hasher = DefaultHasher::new();
    // GameProfile contains ordered collections, so its debug text is deterministic.
    format!("{profile:?}").hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

impl ProfileWriter {
    /// Loads the profile, compares its revision, runs `build`, and persists
    /// under the shared writer lock. A stale revision publishes no event
    /// and runs no advisory effects. A successful save uses the same TOML
    /// and effects as [`Self::save_with_origin`].
    ///
    /// `expected: None` skips comparison. With `keep_mine`, comparison is
    /// skipped and a deleted profile can be recreated by building from `None`.
    /// Otherwise the builder receives the latest editable profile. The builder
    /// runs on the blocking pool and must perform only the in-memory edit.
    ///
    /// # Errors
    /// Invalid profile name, load or save failure. A missing profile is an
    /// error unless `keep_mine` is set.
    pub async fn save_checked_with_origin(
        &self,
        name: String,
        origin: WriteOrigin,
        expected: Option<String>,
        keep_mine: bool,
        build: impl FnOnce(Option<&GameProfile>) -> GameProfile + Send + 'static,
    ) -> Result<CheckedProfileSave, AppError> {
        let name = ProfileStore::validate_profile_name(&name)?;
        self.commit(
            CheckedSave {
                name,
                origin,
                expected,
                keep_mine,
                build,
            },
            ProfileChangeReason::Saved,
        )
        .await
        .map(ProfileCommit::into_output)
    }
}

struct CheckedSave<B> {
    name: String,
    origin: WriteOrigin,
    expected: Option<String>,
    keep_mine: bool,
    build: B,
}

impl<B> ProfileMutation for CheckedSave<B>
where
    B: FnOnce(Option<&GameProfile>) -> GameProfile + Send + 'static,
{
    type Output = CheckedProfileSave;

    fn accepts(&self, reason: &ProfileChangeReason) -> bool {
        matches!(reason, ProfileChangeReason::Saved)
    }

    fn write_origin(&self) -> Option<WriteOrigin> {
        Some(self.origin)
    }

    fn persist(self, ctx: &CommitContext<'_>) -> Result<Persisted<Self::Output>, AppError> {
        let Self {
            name,
            expected,
            keep_mine,
            build,
            ..
        } = self;
        let existing = match ctx.profiles.load(&name) {
            Ok(profile) => Some(profile),
            Err(ProfileStoreError::NotFound(_)) if keep_mine => None,
            Err(error) => return Err(error.into()),
        };
        let disk = existing.clone().map(profile_for_edit);
        if let (false, Some(expected), Some(disk)) = (keep_mine, expected, &disk) {
            let revision = profile_revision(disk.clone());
            if revision != expected {
                return Ok(Persisted {
                    output: CheckedProfileSave::ChangedOnDisk { revision },
                    effects: Vec::new(),
                    names: None,
                });
            }
        }

        let snapshot = build(disk.as_ref());
        let Persisted { effects, names, .. } =
            persist_full_save(ctx, &name, snapshot.clone(), || Ok(existing))?;
        // Return this commit's profile before any queued mutation can replace it.
        let written = ctx
            .profiles
            .load(&name)
            .map(profile_for_edit)
            .unwrap_or_else(|error| {
                let error = AppError::from(error);
                tracing::warn!(%error, "profile re-read after autosave failed");
                snapshot
            });
        Ok(Persisted {
            output: CheckedProfileSave::Committed(Box::new(written)),
            effects,
            names,
        })
    }
}
