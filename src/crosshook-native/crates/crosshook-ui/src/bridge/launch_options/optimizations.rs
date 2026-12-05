//! The Optimizations sub-tab's service calls: the launch optimization catalog,
//! the bundled presets, the host capabilities (the cached readiness snapshot),
//! the profile's optimizations as the tab loads them, their section save
//! (`ProfileWriter::save_launch_optimizations_with_origin`) and the preset
//! actions (apply a bundled preset, switch to a saved one, save the toggles as
//! a new preset).

use crosshook_app::bootstrap::BootstrappedApp;
use crosshook_app::services::profiles::{BundledOptimizationPresetDto, LaunchOptimizationsPayload};
use crosshook_core::profile::GameProfile;
use crosshook_view_model::launch::options::{
    BundledPreset, CapabilityStatus, OptimizationEntry, OptimizationsRecord,
};
use crosshook_view_model::profile::autosave::RevisionHash;
use crosshook_view_model::ServiceError;

use super::super::profile_editor::{load_for_edit, ProfileBase};
use super::record::{RecordLoad, RecordSaveJob, RecordSaveOutcome, SectionMap};

/// One optimizations autosave write.
pub type OptimizationsSaveJob = RecordSaveJob<OptimizationsRecord>;
/// The profile's optimizations as the tab loads them.
pub type OptimizationsLoad = RecordLoad<OptimizationsRecord>;
/// What an optimizations write did.
pub type OptimizationsSaveOutcome = RecordSaveOutcome<OptimizationsRecord>;

/// A preset action of the Optimizations sub-tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OptimizationPresetAction {
    /// Materialize and activate bundled preset `preset_id`.
    Bundled {
        /// Saved profile name.
        name: String,
        /// The catalog preset id.
        preset_id: String,
    },
    /// Switch to the saved preset `key` (`switch_active_preset`).
    Saved {
        /// Saved profile name.
        name: String,
        /// The `launch.presets` key.
        key: String,
    },
    /// Save `enabled_option_ids` as the new preset `preset_name` and activate it.
    Manual {
        /// Saved profile name.
        name: String,
        /// The new preset's key (validated by the view-model).
        preset_name: String,
        /// The ids it enables.
        enabled_option_ids: Vec<String>,
    },
}

fn extract(profile: &GameProfile) -> OptimizationsRecord {
    let launch = &profile.launch;
    OptimizationsRecord {
        enabled_option_ids: launch.optimizations.enabled_option_ids.clone(),
        active_preset: launch.active_preset.clone(),
        presets: launch
            .presets
            .iter()
            .map(|(key, preset)| (key.clone(), preset.enabled_option_ids.clone()))
            .collect(),
    }
}

/// `base` with `record`'s enabled ids saved, as the section save leaves it:
/// core's own mutation, which also mirrors the ids into the active preset.
/// Ids it refuses are still set (with the same mirroring), so the revision
/// differs from the file and the write runs; the section save then refuses
/// them and the tab rolls back.
fn apply(base: &GameProfile, record: &OptimizationsRecord) -> GameProfile {
    let mut profile = base.clone();
    if profile
        .apply_launch_optimizations(record.enabled_option_ids.clone(), None)
        .is_err()
    {
        let ids = record.enabled_option_ids.clone();
        let active = profile.launch.active_preset.trim().to_owned();
        if let Some(slot) = profile.launch.presets.get_mut(&active) {
            slot.enabled_option_ids.clone_from(&ids);
        }
        profile.launch.optimizations.enabled_option_ids = ids;
    }
    profile
}

const SECTION: SectionMap<OptimizationsRecord> = SectionMap { extract, apply };

/// The revision of `base` with `record` saved.
#[must_use]
pub fn optimizations_revision(base: &ProfileBase, record: &OptimizationsRecord) -> RevisionHash {
    SECTION.revision(base, record)
}

/// A load for UI tests whose fake port has no store: `record`'s ids, active
/// preset and presets on a default profile.
#[cfg(any(test, feature = "test-support"))]
#[must_use]
pub fn optimizations_test_load(record: &OptimizationsRecord) -> OptimizationsLoad {
    let mut profile = GameProfile::default();
    profile.launch.optimizations.enabled_option_ids = record.enabled_option_ids.clone();
    profile.launch.active_preset = record.active_preset.clone();
    for (key, ids) in &record.presets {
        let mut preset = crosshook_core::profile::LaunchOptimizationsSection::default();
        preset.enabled_option_ids = ids.clone();
        profile.launch.presets.insert(key.clone(), preset);
    }
    SECTION.load(profile)
}

/// The catalog, in catalog order.
pub(super) async fn catalog(app: &BootstrappedApp) -> Vec<OptimizationEntry> {
    app.services()
        .catalog
        .optimization_catalog()
        .await
        .entries
        .into_iter()
        .map(Into::into)
        .collect()
}

fn bundled(dto: BundledOptimizationPresetDto) -> BundledPreset {
    BundledPreset {
        preset_id: dto.preset_id,
        display_name: dto.display_name,
        vendor: dto.vendor,
        mode: dto.mode,
        enabled_option_ids: dto.enabled_option_ids,
    }
}

/// The bundled presets of the metadata catalog.
pub(in crate::bridge) async fn bundled_presets(
    app: &BootstrappedApp,
) -> Result<Vec<BundledPreset>, ServiceError> {
    Ok(app
        .services()
        .profiles
        .list_bundled_optimization_presets()
        .await?
        .into_iter()
        .map(bundled)
        .collect())
}

/// The host capabilities, from the cached readiness snapshot (probed once
/// when none is cached yet, as the Steam Options advisories are).
pub(in crate::bridge) async fn capabilities(
    app: &BootstrappedApp,
) -> Result<Vec<CapabilityStatus>, ServiceError> {
    Ok(app
        .services()
        .onboarding
        .capabilities()
        .await?
        .iter()
        .map(Into::into)
        .collect())
}

/// `name`'s optimizations as the editor loads the profile.
pub(super) async fn load(
    app: &BootstrappedApp,
    name: String,
) -> Result<OptimizationsLoad, ServiceError> {
    SECTION.read(app, name).await
}

/// One optimizations autosave through the shared revision-checked flow.
pub(super) async fn write(
    app: BootstrappedApp,
    job: OptimizationsSaveJob,
) -> OptimizationsSaveOutcome {
    let payload = LaunchOptimizationsPayload {
        enabled_option_ids: job.record.enabled_option_ids.clone(),
        switch_active_preset: None,
    };
    let section = app
        .services()
        .profiles
        .save_launch_optimizations_with_origin(job.name.clone(), payload, job.origin);
    SECTION
        .write(&app, job, async move { section.await.map(|_| ()) })
        .await
}

/// Runs `action` and re-reads the profile.
pub(super) async fn preset(
    app: &BootstrappedApp,
    action: OptimizationPresetAction,
) -> Result<OptimizationsLoad, ServiceError> {
    let profiles = &app.services().profiles;
    let name = match action {
        OptimizationPresetAction::Bundled { name, preset_id } => {
            profiles
                .apply_bundled_optimization_preset(name.clone(), preset_id)
                .await?;
            name
        }
        OptimizationPresetAction::Saved { name, key } => {
            let payload = LaunchOptimizationsPayload {
                enabled_option_ids: Vec::new(),
                switch_active_preset: Some(key),
            };
            profiles
                .save_launch_optimizations(name.clone(), payload)
                .await?;
            name
        }
        OptimizationPresetAction::Manual {
            name,
            preset_name,
            enabled_option_ids,
        } => {
            profiles
                .save_manual_optimization_preset(name.clone(), preset_name, enabled_option_ids)
                .await?;
            name
        }
    };
    Ok(SECTION.load(load_for_edit(app, name).await?))
}
