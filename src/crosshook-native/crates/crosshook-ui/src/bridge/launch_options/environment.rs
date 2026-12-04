//! The Environment sub-tab's service calls: loading the profile's custom
//! environment variables and saving them through `ProfileWriter` with the
//! autosave revision check, on the flow every section autosave shares
//! ([`super::super::profile_write::save_checked`]).
//!
//! The record is the profile's whole `launch.custom_env_vars`: a save
//! replaces it, so the record goes onto the file as it is now and every other
//! section keeps whatever it holds, including a section another CrossHook
//! surface saved between the tab's load and save.

use crosshook_app::bootstrap::BootstrappedApp;
use crosshook_app::WriteOrigin;
use crosshook_core::profile::GameProfile;
use crosshook_view_model::launch::options::EnvVarRecord;
use crosshook_view_model::profile::autosave::RevisionHash;
use crosshook_view_model::ServiceError;

use super::super::profile_editor::{load_for_edit, ProfileBase};
use super::super::profile_write::{revision_of, save_checked, WriteRefusal};

/// A profile's custom environment variables and the base they were read from.
#[derive(Debug, Clone)]
pub struct EnvironmentLoad {
    /// The backend profile the record was read from.
    pub base: ProfileBase,
    /// The profile's `launch.custom_env_vars`, in key order.
    pub env_vars: EnvVarRecord,
    /// Revision of the file as loaded.
    pub revision: RevisionHash,
}

/// One environment autosave write.
#[derive(Debug, Clone)]
pub struct EnvironmentSaveJob {
    /// Runtime-only correlation token derived from the save request id.
    pub origin: WriteOrigin,
    /// Saved profile name (trimmed).
    pub name: String,
    /// The base the record was edited from.
    pub base: ProfileBase,
    /// The record to write as `launch.custom_env_vars`.
    pub env_vars: EnvVarRecord,
    /// The revision the file must still have; `None` skips the check.
    pub expected: Option<RevisionHash>,
    /// Write the record onto the file as it is now ("Keep my changes")
    /// instead of refusing a changed file.
    pub keep_mine: bool,
}

/// What an environment write did.
#[derive(Debug)]
pub enum EnvironmentSaveOutcome {
    /// Written; the record as re-read and the revision.
    Committed {
        /// Re-read record and base.
        loaded: Box<EnvironmentLoad>,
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

/// The revision of `base` with `env_vars` applied, as the writer would store it.
#[must_use]
pub fn environment_revision(base: &ProfileBase, env_vars: &EnvVarRecord) -> RevisionHash {
    revision_of(apply_env_vars(&base.0, env_vars))
}

/// `base` with `env_vars` as its `launch.custom_env_vars`. Unknown keys and
/// every other section stay as `base` holds them.
#[must_use]
pub fn apply_env_vars(base: &GameProfile, env_vars: &EnvVarRecord) -> GameProfile {
    let mut profile = base.clone();
    profile.launch.custom_env_vars = env_vars.clone();
    profile
}

/// `name`'s environment record as the editor loads the profile. Runs on the
/// app runtime.
pub(super) async fn load(
    app: &BootstrappedApp,
    name: String,
) -> Result<EnvironmentLoad, ServiceError> {
    Ok(environment_load(load_for_edit(app, name).await?))
}

#[cfg(any(test, feature = "test-support"))]
/// An environment load for UI tests whose fake port has no store: `env_vars`
/// on a default profile, with that profile's revision.
#[must_use]
pub fn environment_test_load(env_vars: &EnvVarRecord) -> EnvironmentLoad {
    environment_load(apply_env_vars(&GameProfile::default(), env_vars))
}

/// `profile` as an environment load: its record and the revision of the file.
fn environment_load(profile: GameProfile) -> EnvironmentLoad {
    let base = ProfileBase(profile);
    let env_vars = base.0.launch.custom_env_vars.clone();
    let revision = revision_of(base.0.clone());
    EnvironmentLoad {
        base,
        env_vars,
        revision,
    }
}

/// One environment autosave through the shared revision-checked flow.
pub(super) async fn write(app: BootstrappedApp, job: EnvironmentSaveJob) -> EnvironmentSaveOutcome {
    let EnvironmentSaveJob {
        origin,
        name,
        base,
        env_vars,
        expected,
        keep_mine,
    } = job;
    let saved = save_checked(
        &app,
        name,
        origin,
        expected.as_ref(),
        keep_mine,
        // The record replaces one section wholesale, so it goes onto the
        // file as it is now whenever there is one; a deleted profile is
        // saved again from the base the tab loaded.
        move |disk| match disk {
            Some(disk) => apply_env_vars(disk, &env_vars),
            None => apply_env_vars(&base.0, &env_vars),
        },
    )
    .await;
    match saved {
        Ok(profile) => {
            let loaded = Box::new(environment_load(profile));
            EnvironmentSaveOutcome::Committed {
                revision: loaded.revision.clone(),
                loaded,
            }
        }
        Err(WriteRefusal::ChangedOnDisk { revision }) => {
            EnvironmentSaveOutcome::ChangedOnDisk { revision }
        }
        Err(WriteRefusal::Failed(error)) => EnvironmentSaveOutcome::Failed(error),
    }
}
