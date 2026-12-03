//! The MangoHud sub-tab's service calls: the built-in display presets
//! (`CatalogService::mangohud_presets`, Classic `get_mangohud_presets`), the
//! profile's `launch.mangohud` as the tab loads it, and its section save
//! (`ProfileWriter::save_mangohud_config_with_origin`, Classic
//! `profile_save_mangohud_config`) behind the shared revision check
//! ([`super::record`]). The record never carries the section's unknown TOML
//! keys: the prediction keeps the loaded profile's, and the writer takes them
//! from disk.

use crosshook_app::bootstrap::BootstrappedApp;
use crosshook_core::profile::{GameProfile, MangoHudConfig};
use crosshook_view_model::launch::options::{MangoHudPreset, MangoHudRecord};
use crosshook_view_model::profile::autosave::RevisionHash;
use crosshook_view_model::ServiceError;

use super::super::profile_editor::ProfileBase;
use super::record::{RecordLoad, RecordSaveJob, RecordSaveOutcome, SectionMap};

/// One MangoHud autosave write.
pub type MangoHudSaveJob = RecordSaveJob<MangoHudRecord>;
/// The profile's MangoHud section as the tab loads it.
pub type MangoHudLoad = RecordLoad<MangoHudRecord>;
/// What a MangoHud write did.
pub type MangoHudSaveOutcome = RecordSaveOutcome<MangoHudRecord>;

fn extract(profile: &GameProfile) -> MangoHudRecord {
    MangoHudRecord::from(&profile.launch.mangohud)
}

/// `base` with `record` as its MangoHud section; the unknown keys stay.
fn apply(base: &GameProfile, record: &MangoHudRecord) -> GameProfile {
    let mut profile = base.clone();
    record.apply_to(&mut profile.launch.mangohud);
    profile
}

const SECTION: SectionMap<MangoHudRecord> = SectionMap { extract, apply };

/// The revision of `base` with `record` saved.
#[must_use]
pub fn mangohud_revision(base: &ProfileBase, record: &MangoHudRecord) -> RevisionHash {
    SECTION.revision(base, record)
}

/// A load for UI tests whose fake port has no store: `record` on a default profile.
#[cfg(any(test, feature = "test-support"))]
#[must_use]
pub fn mangohud_test_load(record: &MangoHudRecord) -> MangoHudLoad {
    SECTION.load(apply(&GameProfile::default(), record))
}

/// The built-in display presets, in catalog order.
pub(super) async fn presets(app: &BootstrappedApp) -> Vec<MangoHudPreset> {
    app.services()
        .catalog
        .mangohud_presets()
        .await
        .into_iter()
        .map(Into::into)
        .collect()
}

/// `name`'s MangoHud section as the editor loads the profile.
pub(super) async fn load(
    app: &BootstrappedApp,
    name: String,
) -> Result<MangoHudLoad, ServiceError> {
    SECTION.read(app, name).await
}

/// One MangoHud autosave through the shared revision-checked flow.
pub(super) async fn write(app: BootstrappedApp, job: MangoHudSaveJob) -> MangoHudSaveOutcome {
    let mut config = MangoHudConfig::default();
    job.record.apply_to(&mut config);
    let section = app.services().profiles.save_mangohud_config_with_origin(
        job.name.clone(),
        config,
        job.origin,
    );
    SECTION
        .write(&app, job, async move { section.await.map(|_| ()) })
        .await
}
