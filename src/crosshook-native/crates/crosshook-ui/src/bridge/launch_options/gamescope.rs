//! The Gamescope sub-tab's service calls: the profile's `launch.gamescope` as
//! the tab loads it, and its section save
//! (`ProfileWriter::save_gamescope_config_with_origin`, Classic
//! `profile_save_gamescope_config`) behind the shared revision check
//! ([`super::record`]). The record never carries the section's unknown TOML
//! keys: the prediction keeps the loaded profile's, and the writer takes them
//! from disk.

use crosshook_app::bootstrap::BootstrappedApp;
use crosshook_core::profile::{GameProfile, GamescopeConfig};
use crosshook_view_model::launch::options::GamescopeRecord;
use crosshook_view_model::profile::autosave::RevisionHash;
use crosshook_view_model::ServiceError;

use super::super::profile_editor::ProfileBase;
use super::record::{RecordLoad, RecordSaveJob, RecordSaveOutcome, SectionMap};

/// One gamescope autosave write.
pub type GamescopeSaveJob = RecordSaveJob<GamescopeRecord>;
/// The profile's gamescope section as the tab loads it.
pub type GamescopeLoad = RecordLoad<GamescopeRecord>;
/// What a gamescope write did.
pub type GamescopeSaveOutcome = RecordSaveOutcome<GamescopeRecord>;

fn extract(profile: &GameProfile) -> GamescopeRecord {
    GamescopeRecord::from(&profile.launch.gamescope)
}

/// `base` with `record` as its gamescope section; the unknown keys stay.
fn apply(base: &GameProfile, record: &GamescopeRecord) -> GameProfile {
    let mut profile = base.clone();
    record.apply_to(&mut profile.launch.gamescope);
    profile
}

const SECTION: SectionMap<GamescopeRecord> = SectionMap { extract, apply };

/// The revision of `base` with `record` saved.
#[must_use]
pub fn gamescope_revision(base: &ProfileBase, record: &GamescopeRecord) -> RevisionHash {
    SECTION.revision(base, record)
}

/// A load for UI tests whose fake port has no store: `record` on a default profile.
#[cfg(any(test, feature = "test-support"))]
#[must_use]
pub fn gamescope_test_load(record: &GamescopeRecord) -> GamescopeLoad {
    SECTION.load(apply(&GameProfile::default(), record))
}

/// `name`'s gamescope section as the editor loads the profile.
pub(super) async fn load(
    app: &BootstrappedApp,
    name: String,
) -> Result<GamescopeLoad, ServiceError> {
    SECTION.read(app, name).await
}

/// One gamescope autosave through the shared revision-checked flow.
pub(super) async fn write(app: BootstrappedApp, job: GamescopeSaveJob) -> GamescopeSaveOutcome {
    let mut config = GamescopeConfig::default();
    job.record.apply_to(&mut config);
    let section = app.services().profiles.save_gamescope_config_with_origin(
        job.name.clone(),
        config,
        job.origin,
    );
    SECTION
        .write(&app, job, async move { section.await.map(|_| ()) })
        .await
}
