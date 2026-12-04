//! Native section autosaves share the profile writer's revision hash and
//! tag saves with a runtime-only [`WriteOrigin`] to identify their event echoes.

use crosshook_app::bootstrap::BootstrappedApp;
use crosshook_app::services::profiles::{profile_revision, CheckedProfileSave};
use crosshook_app::WriteOrigin;
use crosshook_core::profile::GameProfile;
use crosshook_view_model::profile::autosave::RevisionHash;
use crosshook_view_model::{ServiceError, ServiceErrorKind};

use super::profile_editor::load_for_edit;

/// Orders native autosaves while the dedicated section mutations still
/// perform their conflict check and re-read at the bridge. The writer lock
/// protects the entire checked full-profile mutation from other writers.
static WRITE_GATE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Why a revision-checked profile write wrote nothing.
#[derive(Debug)]
pub(super) enum WriteRefusal {
    /// The file changed since the caller last saw it; nothing written.
    ChangedOnDisk {
        /// The file's revision now.
        revision: RevisionHash,
    },
    /// Nothing written, or the write failed.
    Failed(ServiceError),
}

/// The revision of `profile` as `ProfileWriter::save` would store it:
/// normalized, unknown keys cleared. Every autosave port predicts its write
/// with it and the machine hashes the re-read file with it, so the two
/// compare equal.
pub(super) fn revision_of(profile: GameProfile) -> RevisionHash {
    RevisionHash::new(profile_revision(profile))
}

/// Checks, builds, and persists a full profile under the profile writer's
/// lock. The builder merges onto the current file or recreates it when
/// "Keep my changes" follows a delete.
pub(super) async fn save_checked(
    app: &BootstrappedApp,
    name: String,
    origin: WriteOrigin,
    expected: Option<&RevisionHash>,
    keep_mine: bool,
    build: impl FnOnce(Option<&GameProfile>) -> GameProfile + Send + 'static,
) -> Result<GameProfile, WriteRefusal> {
    let _gate = WRITE_GATE.lock().await;
    match app
        .services()
        .profiles
        .save_checked_with_origin(
            name,
            origin,
            expected.map(|revision| revision.as_str().to_owned()),
            keep_mine,
            build,
        )
        .await
    {
        Ok(CheckedProfileSave::Committed(written)) => Ok(*written),
        Ok(CheckedProfileSave::ChangedOnDisk { revision }) => Err(WriteRefusal::ChangedOnDisk {
            revision: RevisionHash::new(revision),
        }),
        Err(error) => Err(WriteRefusal::Failed(error.into())),
    }
}

/// The section-save variant of [`save_checked`]: the same re-read and
/// revision check, then `write` (one `ProfileWriter` section save, which
/// replaces only its section of the file as it is now) and the re-read.
/// `predicted` is the profile the section save is expected to leave, the
/// fallback when the re-read fails. A missing file is never written, even
/// under `keep_mine`: a section save needs the profile to exist (Classic's
/// section save fails the same way), so "Keep my changes" after an outside
/// delete reports `NotFound`, which Retry does not recover.
pub(super) async fn save_section_checked<W>(
    app: &BootstrappedApp,
    name: String,
    expected: Option<&RevisionHash>,
    keep_mine: bool,
    predicted: impl FnOnce(&GameProfile) -> GameProfile + Send,
    write: W,
) -> Result<GameProfile, WriteRefusal>
where
    W: std::future::Future<Output = Result<(), crosshook_app::AppError>> + Send,
{
    let _gate = WRITE_GATE.lock().await;
    let Some(disk) = checked_disk(app, &name, expected, keep_mine).await? else {
        return Err(WriteRefusal::Failed(ServiceError::new(
            ServiceErrorKind::NotFound,
            "the profile no longer exists",
        )));
    };
    let snapshot = predicted(&disk);
    if let Err(error) = write.await {
        return Err(WriteRefusal::Failed(error.into()));
    }
    Ok(reread_or(app, name, snapshot).await)
}

/// Loads and checks the current profile before a dedicated section mutation.
async fn checked_disk(
    app: &BootstrappedApp,
    name: &str,
    expected: Option<&RevisionHash>,
    keep_mine: bool,
) -> Result<Option<GameProfile>, WriteRefusal> {
    let disk = match load_for_edit(app, name.to_owned()).await {
        Ok(disk) => Some(disk),
        Err(error) => {
            let error = ServiceError::from(error);
            // "Keep my changes" after an outside delete saves the profile again.
            if !(keep_mine && error.kind == ServiceErrorKind::NotFound) {
                return Err(WriteRefusal::Failed(error));
            }
            None
        }
    };
    if let (false, Some(disk)) = (keep_mine, disk.as_ref()) {
        let current = revision_of(disk.clone());
        if expected.is_some_and(|expected| *expected != current) {
            return Err(WriteRefusal::ChangedOnDisk { revision: current });
        }
    }
    Ok(disk)
}

/// `name` as the writer left it, or `snapshot` when the re-read fails (logged).
async fn reread_or(app: &BootstrappedApp, name: String, snapshot: GameProfile) -> GameProfile {
    match load_for_edit(app, name).await {
        Ok(written) => written,
        Err(error) => {
            tracing::warn!(%error, "profile re-read after autosave failed");
            snapshot
        }
    }
}
