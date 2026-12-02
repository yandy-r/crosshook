//! The revision-checked profile write every section autosave goes through,
//! and the revision hash its check compares.
//!
//! One [`RevisionHash`] identifies a profile *as `ProfileWriter::save` would
//! write it*: run through core's `normalize_profile`, unknown keys cleared,
//! hashed with `DefaultHasher` ([`revision_of`]). Hashing that form on both
//! sides (the draft a port holds and the file re-read from disk) lets the
//! M2-12 autosave machine detect no-op writes. Each write also carries the
//! caller's runtime-only [`WriteOrigin`] (its save request id), so the machine
//! recognises its own `profiles-changed` echo by id in either delivery order.
//!
//! [`save_checked`] is the flow, in order:
//!
//! 1. **Load for edit.** The file is re-read as the editor loads it
//!    ([`load_for_edit`]). A missing file is only tolerated under `keep_mine`
//!    ("Keep my changes" after an outside delete saves the profile again;
//!    [`save_section_checked`] never tolerates it);
//!    any other read error ends the write with nothing persisted.
//! 2. **Revision check.** Unless `keep_mine`, a file whose revision differs
//!    from the one the caller last saw (`None` skips the check) is refused
//!    as [`WriteRefusal::ChangedOnDisk`], so an edit made outside CrossHook
//!    is never overwritten by a stale draft. The check and the write are not
//!    atomic: a write landing between them is reported by its event.
//! 3. **Write.** The caller's `build` closure receives the file as it is now
//!    (`None` when it is gone) and returns the profile to persist through
//!    `ProfileWriter::save_with_origin`; the closure owns how the caller's edit merges
//!    with that file (a whole draft onto the base, changed fields onto the
//!    newer file, one section replaced).
//! 4. **Re-read.** The written profile is re-read so the caller continues
//!    from what the writer stored. When the re-read fails (logged) the
//!    snapshot handed to the writer is returned instead, since a keep-mine
//!    merge can differ from the caller's old base.
//!
//! Revisions are runtime-only (`DefaultHasher`, fixed keys); nothing here
//! persists. [`super::profile_autosave`] (the editor's autosave),
//! [`super::hero_trainer`] (Trainer tab) and [`super::launch_options`]
//! (Environment sub-tab) share [`revision_of`]; the latter two write through
//! [`save_checked`].

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash as _, Hasher as _};

use crosshook_app::bootstrap::BootstrappedApp;
use crosshook_app::WriteOrigin;
use crosshook_core::profile::{normalize_profile, GameProfile};
use crosshook_view_model::profile::autosave::RevisionHash;
use crosshook_view_model::{ServiceError, ServiceErrorKind};

use super::profile_editor::load_for_edit;

/// Serializes the read-modify-write of every section autosave here (the
/// Trainer tab and the launch sub-tabs). `ProfileWriter` serializes the
/// persist, but each flow reads the file and checks its revision before
/// that: without this gate, a full-profile write (Environment) could pass its
/// check, then persist its snapshot over a section write (Command Arguments)
/// that committed in between. A write from another surface can still land in
/// that window; closing it needs the check inside the writer's lock
/// (YAN-2824).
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
    let mut profile = normalize_profile(profile);
    profile.clear_extra();
    let mut hasher = DefaultHasher::new();
    // `GameProfile` holds only ordered collections, so its `Debug` text is
    // deterministic.
    format!("{profile:?}").hash(&mut hasher);
    RevisionHash::new(format!("{:016x}", hasher.finish()))
}

/// The autosave write flow: re-read the file, check its revision, write
/// through `ProfileWriter::save_with_origin` (tagged with `origin`) and
/// re-read the result. Returns the profile
/// as the writer left it; the module docs list the steps.
///
/// A missing file is only tolerated under `keep_mine` ("Keep my changes"
/// after an outside delete saves the profile again); any other read error is
/// returned. Unless `keep_mine`, a file whose revision differs from
/// `expected` (`None` skips the check) is refused as
/// [`WriteRefusal::ChangedOnDisk`] so an outside edit is never overwritten.
/// `build` receives the file as it is now (`None` when it is gone) and
/// returns the profile to write. The written profile is re-read; when that
/// fails (logged) the snapshot handed to the writer is returned instead,
/// since a keep-mine merge can differ from the caller's old base.
pub(super) async fn save_checked(
    app: &BootstrappedApp,
    name: String,
    origin: WriteOrigin,
    expected: Option<&RevisionHash>,
    keep_mine: bool,
    build: impl FnOnce(Option<&GameProfile>) -> GameProfile + Send,
) -> Result<GameProfile, WriteRefusal> {
    let _gate = WRITE_GATE.lock().await;
    let disk = checked_disk(app, &name, expected, keep_mine).await?;
    // Keep the exact profile handed to the writer: when the re-read
    // fails, the fallback must adopt what was written, not the stale base.
    let snapshot = build(disk.as_ref());
    if let Err(error) = app
        .services()
        .profiles
        .save_with_origin(name.clone(), snapshot.clone(), origin)
        .await
    {
        return Err(WriteRefusal::Failed(error.into()));
    }
    Ok(reread_or(app, name, snapshot).await)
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

/// Re-reads `name` and checks its revision (see [`save_checked`]): the file
/// as it is now, `None` when it is gone under `keep_mine`.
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
