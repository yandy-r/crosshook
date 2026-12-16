//! Full-profile autosaves that compare and merge against disk under the writer lock.
//!
//! Two concurrency contracts share one mutation: the native autosaves compare
//! a runtime-only revision of the whole profile, and Classic's Environment
//! autosave compares the Environment record it last saw. Both build their
//! snapshot from the file as it is under the lock and persist it through the
//! ordinary full-save pipeline (same TOML, metadata and events).

use std::collections::hash_map::DefaultHasher;
use std::collections::BTreeMap;
use std::hash::{Hash as _, Hasher as _};

use crosshook_core::profile::{normalize_profile, GameProfile, ProfileStore, ProfileStoreError};

use super::lifecycle::persist_full_save;
use super::reads::profile_for_edit;
use super::types::{Persisted, ProfileMutation};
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

/// The outcome of an Environment record autosave ([`ProfileWriter::save_environment`]).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum EnvironmentSave {
    /// Written; the Environment record as saved.
    Saved {
        /// `launch.custom_env_vars` as re-read after the write.
        custom_env_vars: BTreeMap<String, String>,
    },
    /// The Environment record changed since the caller last saw it.
    /// Nothing was written.
    Conflict {
        /// `launch.custom_env_vars` on disk now.
        custom_env_vars: BTreeMap<String, String>,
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
    /// and effects as [`Self::save`], with the event tagged with `origin`.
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
        let guard = match expected {
            Some(revision) if !keep_mine => Guard::Revision(revision),
            _ => Guard::None,
        };
        let saved = self
            .commit(
                CheckedSave {
                    name,
                    origin: Some(origin),
                    guard,
                    recreate: keep_mine,
                    build,
                },
                ProfileChangeReason::Saved,
            )
            .await?
            .into_output();
        Ok(match saved {
            Checked::Committed(written) => CheckedProfileSave::Committed(written),
            Checked::Stale(disk) => CheckedProfileSave::ChangedOnDisk {
                revision: profile_revision(*disk),
            },
        })
    }

    /// Replaces `launch.custom_env_vars` of profile `name` (trimmed) on the
    /// file as it is under the writer lock, leaving every other field as
    /// stored (Classic's Environment autosave). With `expected`, the write is
    /// declined when the stored record differs from it ([`EnvironmentSave::Conflict`]:
    /// no TOML, event or metadata effect). A successful write is an untagged
    /// full save: same TOML, `Saved` event and metadata effects as [`Self::save`].
    ///
    /// # Errors
    /// Invalid profile name, a missing profile (`NotFound`), a reserved or
    /// invalid entry the record would add or change (`custom_env_vars`;
    /// entries already stored are kept with a logged warning), load or save
    /// failure.
    pub async fn save_environment(
        &self,
        name: String,
        custom_env_vars: BTreeMap<String, String>,
        expected: Option<BTreeMap<String, String>>,
    ) -> Result<EnvironmentSave, AppError> {
        let name = ProfileStore::validate_profile_name(&name)?;
        let guard = expected.map_or(Guard::None, Guard::Environment);
        let saved = self
            .commit(
                CheckedSave {
                    name,
                    origin: None,
                    guard,
                    recreate: false,
                    build: move |disk: Option<&GameProfile>| {
                        let mut profile = disk
                            .cloned()
                            .expect("an existing profile, since recreate is off");
                        profile.launch.custom_env_vars = custom_env_vars;
                        profile
                    },
                },
                ProfileChangeReason::Saved,
            )
            .await?
            .into_output();
        Ok(match saved {
            Checked::Committed(written) => EnvironmentSave::Saved {
                custom_env_vars: written.launch.custom_env_vars,
            },
            Checked::Stale(disk) => EnvironmentSave::Conflict {
                custom_env_vars: disk.launch.custom_env_vars,
            },
        })
    }
}

/// What the stored profile must still match for a checked save to write.
enum Guard {
    /// No comparison.
    None,
    /// The runtime-only [`profile_revision`] of the whole profile.
    Revision(String),
    /// The Environment record (`launch.custom_env_vars`).
    Environment(BTreeMap<String, String>),
}

impl Guard {
    fn is_stale(&self, disk: &GameProfile) -> bool {
        match self {
            Self::None => false,
            Self::Revision(expected) => profile_revision(disk.clone()) != *expected,
            Self::Environment(expected) => disk.launch.custom_env_vars != *expected,
        }
    }
}

/// A checked save's result before the caller maps it to its own contract.
enum Checked {
    /// The saved profile as loaded for editing.
    Committed(Box<GameProfile>),
    /// The stored profile, as loaded for editing, failed the guard.
    Stale(Box<GameProfile>),
}

struct CheckedSave<B> {
    name: String,
    origin: Option<WriteOrigin>,
    guard: Guard,
    /// Build from `None` when the profile is missing instead of failing.
    recreate: bool,
    build: B,
}

impl<B> ProfileMutation for CheckedSave<B>
where
    B: FnOnce(Option<&GameProfile>) -> GameProfile + Send + 'static,
{
    type Output = Checked;

    fn accepts(&self, reason: &ProfileChangeReason) -> bool {
        matches!(reason, ProfileChangeReason::Saved)
    }

    fn write_origin(&self) -> Option<WriteOrigin> {
        self.origin
    }

    fn persist(self, ctx: &CommitContext<'_>) -> Result<Persisted<Self::Output>, AppError> {
        let Self {
            name,
            guard,
            recreate,
            build,
            ..
        } = self;
        let existing = match ctx.profiles.load(&name) {
            Ok(profile) => Some(profile),
            Err(ProfileStoreError::NotFound(_)) if recreate => None,
            Err(error) => return Err(error.into()),
        };
        let disk = existing.clone().map(profile_for_edit);
        if let Some(disk) = disk.as_ref().filter(|disk| guard.is_stale(disk)) {
            return Ok(Persisted {
                output: Checked::Stale(Box::new(disk.clone())),
                effects: Vec::new(),
                names: None,
            });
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
            output: Checked::Committed(Box::new(written)),
            effects,
            names,
        })
    }
}
