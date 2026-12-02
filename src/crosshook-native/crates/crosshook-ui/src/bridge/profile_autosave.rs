//! Autosave writes and disk revisions for the profile editor (YAN-887).
//!
//! A [`RevisionHash`] here identifies a profile **as `ProfileWriter::save`
//! would write it**: the editor's base with the draft applied, run through
//! core's `normalize_profile`, unknown keys cleared. Hashing that form on
//! both sides (the draft the editor holds and the file re-read from disk)
//! still detects ordinary no-op writes. Each write also carries its
//! `SaveRequest.id` as a runtime-only [`WriteOrigin`], so its own event is
//! recognised by id even when normalization (including custom-art import)
//! changes the committed revision and regardless of event/reply ordering.
//! Untagged or differently tagged writes remain external changes.
//!
//! Every write first re-reads the file. If it no longer matches the
//! revision the machine last saw, the write is refused
//! ([`SaveOutcome::ChangedOnDisk`]) so an edit made outside CrossHook (no
//! event) is never overwritten by a stale draft; the user then resolves the
//! conflict. "Keep my changes" ([`SaveJob::keep_mine`]) replays only the
//! fields the user edited onto the newer file. The check and the write are
//! not atomic: a write landing between them is reported by its event.
//!
//! Revisions are runtime-only (`DefaultHasher`, fixed keys); nothing here
//! persists.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash as _, Hasher as _};

use crosshook_app::bootstrap::BootstrappedApp;
use crosshook_app::{AppEvent, EventReceiver, WriteOrigin};
use crosshook_core::profile::{normalize_profile, GameProfile};
use crosshook_view_model::form::FormModel as _;
use crosshook_view_model::profile::autosave::{
    external_changes_from_app_event, ExternalChange, ProfileChangeKind, RevisionHash,
};
use crosshook_view_model::profile::editor::{
    apply_draft, apply_draft_onto, LoadedProfile, ProfileDraft, ProfileField, ALL_FIELDS,
};
use crosshook_view_model::{ServiceError, ServiceErrorKind};

use super::call::{EventSource, LocalFuture};
use super::profile_editor::{load_for_edit, loaded, ProfileBase};
use super::session::run_on;
use super::Session;

/// The revision of `draft` applied to `base`, as the writer would store it.
pub fn draft_revision(base: &ProfileBase, draft: &ProfileDraft) -> RevisionHash {
    revision_of(apply_draft(&base.0, draft))
}

/// The revision of a profile loaded for editing, unedited.
pub fn loaded_revision(base: &ProfileBase) -> RevisionHash {
    revision_of(base.0.clone())
}

fn revision_of(profile: GameProfile) -> RevisionHash {
    let mut profile = normalize_profile(profile);
    profile.clear_extra();
    let mut hasher = DefaultHasher::new();
    // `GameProfile` holds only ordered collections, so its `Debug` text is
    // deterministic.
    format!("{profile:?}").hash(&mut hasher);
    RevisionHash::new(format!("{:016x}", hasher.finish()))
}

/// One autosave write.
#[derive(Debug, Clone)]
pub struct SaveJob {
    /// Runtime-only correlation token derived from the save request id.
    pub origin: WriteOrigin,
    /// Saved profile name (trimmed).
    pub name: String,
    /// The base the draft was edited from.
    pub base: ProfileBase,
    /// The draft snapshot to write.
    pub draft: ProfileDraft,
    /// The revision the file must still have; `None` skips the check.
    pub expected: Option<RevisionHash>,
    /// Replay the user's edits onto the file as it is now ("Keep my
    /// changes") instead of refusing a changed file.
    pub keep_mine: bool,
}

/// What an autosave write did.
#[derive(Debug)]
pub enum SaveOutcome {
    /// Written; the profile as re-read and its revision.
    Committed {
        /// Re-read profile, draft and base.
        loaded: Box<LoadedProfile<ProfileBase>>,
        /// Its revision.
        revision: RevisionHash,
    },
    /// Nothing written: the file changed since the machine last saw it.
    ChangedOnDisk {
        /// The file's revision now.
        revision: RevisionHash,
    },
    /// Nothing written, or the write failed.
    Failed(ServiceError),
}

/// The calls the autosave makes. Every future resolves off the foreground
/// thread's critical path.
pub trait ProfileAutosavePort: 'static {
    /// Writes `job` through `ProfileWriter::save_with_origin`.
    fn save(&self, job: SaveJob) -> LocalFuture<SaveOutcome>;
    /// The fields whose values differ between `draft` and the file on disk
    /// (the conflict summary), in display order.
    fn conflicting_fields(
        &self,
        name: String,
        draft: ProfileDraft,
    ) -> LocalFuture<Result<Vec<ProfileField>, ServiceError>>;
}

/// The production autosave port over `crosshook-app`.
#[derive(Clone)]
pub struct AppProfileAutosave {
    app: BootstrappedApp,
}

impl AppProfileAutosave {
    /// A port over the session's app.
    pub fn new(session: &Session) -> Self {
        Self {
            app: session.app().clone(),
        }
    }

    /// A port over a test fixture's app.
    #[cfg(feature = "test-support")]
    pub fn for_fixture(fixture: &super::fixture::FixtureApp) -> Self {
        Self {
            app: fixture.app().clone(),
        }
    }
}

async fn write(app: BootstrappedApp, job: SaveJob) -> SaveOutcome {
    let SaveJob {
        origin,
        name,
        base,
        draft,
        expected,
        keep_mine,
    } = job;
    let disk = match load_for_edit(&app, name.clone()).await {
        Ok(disk) => Some(disk),
        Err(error) => {
            let error = ServiceError::from(error);
            // "Keep my changes" after an outside delete saves the profile again.
            if !(keep_mine && error.kind == ServiceErrorKind::NotFound) {
                return SaveOutcome::Failed(error);
            }
            None
        }
    };
    let profile = if keep_mine {
        match &disk {
            Some(disk) => apply_draft_onto(disk, &base.0, &draft),
            None => apply_draft(&base.0, &draft),
        }
    } else if let Some(disk) = disk {
        let current = revision_of(disk);
        if expected
            .as_ref()
            .is_some_and(|expected| *expected != current)
        {
            return SaveOutcome::ChangedOnDisk { revision: current };
        }
        apply_draft(&base.0, &draft)
    } else {
        unreachable!("a failed read returned above unless keeping local changes")
    };
    if let Err(error) = app
        .services()
        .profiles
        .save_with_origin(name.clone(), profile, origin)
        .await
    {
        return SaveOutcome::Failed(error.into());
    }
    match load_for_edit(&app, name.clone()).await {
        Ok(written) => {
            let revision = revision_of(written.clone());
            SaveOutcome::Committed {
                loaded: loaded(Some(name), written),
                revision,
            }
        }
        // Written, but not re-readable: report the predicted revision and
        // keep the snapshot as the base.
        Err(error) => {
            tracing::warn!(%error, "profile re-read after autosave failed");
            let revision = draft_revision(&base, &draft);
            SaveOutcome::Committed {
                loaded: Box::new(LoadedProfile {
                    name: Some(name),
                    base: ProfileBase(apply_draft(&base.0, &draft)),
                    draft,
                }),
                revision,
            }
        }
    }
}

impl ProfileAutosavePort for AppProfileAutosave {
    fn save(&self, job: SaveJob) -> LocalFuture<SaveOutcome> {
        let work = run_on(&self.app, write(self.app.clone(), job));
        Box::pin(async move {
            work.await
                .unwrap_or_else(|error: ServiceError| SaveOutcome::Failed(error))
        })
    }

    fn conflicting_fields(
        &self,
        name: String,
        draft: ProfileDraft,
    ) -> LocalFuture<Result<Vec<ProfileField>, ServiceError>> {
        let app = self.app.clone();
        let work = run_on(&self.app, async move {
            let disk = load_for_edit(&app, name.clone()).await?;
            Ok::<_, crosshook_app::AppError>(changed_fields(
                &ProfileDraft::from_profile(&disk, &name),
                &draft,
            ))
        });
        Box::pin(async move { Ok(work.await??) })
    }
}

/// Fields (other than the name) whose values differ between `a` and `b`.
pub fn changed_fields(a: &ProfileDraft, b: &ProfileDraft) -> Vec<ProfileField> {
    ALL_FIELDS
        .iter()
        .copied()
        .filter(|&field| field != ProfileField::ProfileName && a.field_changed(b, field))
        .collect()
}

/// Profile changes from the app event bus as autosave inputs. A change to
/// one profile's contents carries the file's revision (re-read on the app
/// runtime), and a tagged write carries its origin id. The autosave therefore
/// recognises its own normalized echo without hiding another writer's change.
pub struct ProfileChanges {
    app: BootstrappedApp,
    receiver: EventReceiver,
    queued: std::collections::VecDeque<ExternalChange>,
}

impl ProfileChanges {
    /// Subscribes now: nothing published after this returns is missed.
    pub fn subscribe(session: &Session) -> Self {
        Self::over(session.app().clone())
    }

    /// Subscribes to a test fixture's bus.
    #[cfg(feature = "test-support")]
    pub fn for_fixture(fixture: &super::fixture::FixtureApp) -> Self {
        Self::over(fixture.app().clone())
    }

    fn over(app: BootstrappedApp) -> Self {
        let receiver = app.subscribe();
        Self {
            app,
            receiver,
            queued: std::collections::VecDeque::new(),
        }
    }

    async fn revision(&self, event: &AppEvent) -> Option<RevisionHash> {
        let AppEvent::ProfilesChanged { reason, names, .. } = event else {
            return None;
        };
        let [name] = names.as_slice() else {
            return None;
        };
        let reads_contents = !matches!(
            ProfileChangeKind::from(reason),
            ProfileChangeKind::Deleted | ProfileChangeKind::FavoriteToggled
        );
        if !reads_contents {
            return None;
        }
        let app = self.app.clone();
        let name = name.clone();
        let read = run_on(&self.app, async move { load_for_edit(&app, name).await });
        match read.await {
            Ok(Ok(profile)) => Some(revision_of(profile)),
            _ => None,
        }
    }
}

impl EventSource for ProfileChanges {
    type Item = ExternalChange;

    async fn next(&mut self) -> Option<ExternalChange> {
        loop {
            if let Some(change) = self.queued.pop_front() {
                return Some(change);
            }
            let event = self.receiver.recv().await?;
            let revision = self.revision(&event).await;
            self.queued
                .extend(external_changes_from_app_event(&event, revision));
        }
    }
}

#[cfg(test)]
mod tests;
