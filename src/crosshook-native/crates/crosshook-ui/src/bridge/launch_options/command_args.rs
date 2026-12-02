//! The Command Arguments sub-tab's service calls: the curated catalog, the
//! profile's `launch.command_arguments` as the tab loads it, and its section
//! save (`ProfileWriter::save_command_arguments_with_origin`, which writes
//! only that section and leaves the health snapshot alone) behind the shared
//! revision check ([`super::super::profile_write::save_section_checked`]).

use crosshook_app::bootstrap::BootstrappedApp;
use crosshook_app::services::profiles::CommandArgumentsPayload;
use crosshook_app::WriteOrigin;
use crosshook_core::profile::GameProfile;
use crosshook_view_model::launch::options::{CommandArgEntry, CommandArgs};
use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::profile::autosave::RevisionHash;
use crosshook_view_model::ServiceError;

use super::super::profile_editor::{load_for_edit, ProfileBase};
use super::super::profile_write::{revision_of, save_section_checked, WriteRefusal};

/// The profile's command arguments as the tab loads them.
#[derive(Debug, Clone)]
pub struct CommandArgsLoad {
    /// The backend profile the record was read from.
    pub base: ProfileBase,
    /// `launch.command_arguments`.
    pub args: CommandArgs,
    /// Revision of the file as loaded.
    pub revision: RevisionHash,
}

/// One command-arguments autosave write.
#[derive(Debug, Clone)]
pub struct CommandArgsSaveJob {
    /// Runtime-only correlation token derived from the save request id.
    pub origin: WriteOrigin,
    /// Saved profile name (trimmed).
    pub name: String,
    /// The record to write, normalized for save.
    pub args: CommandArgs,
    /// The launch method the tab shows; the service validates the ids against it.
    pub method: LaunchMethod,
    /// The revision the file must still have; `None` skips the check.
    pub expected: Option<RevisionHash>,
    /// Write onto the file as it is now ("Keep my changes").
    pub keep_mine: bool,
}

/// What a command-arguments write did.
#[derive(Debug)]
pub enum CommandArgsSaveOutcome {
    /// Written; the record as re-read and the revision.
    Committed {
        /// Re-read record and base.
        loaded: Box<CommandArgsLoad>,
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

/// `base` with `args` as its `launch.command_arguments`.
#[must_use]
pub fn apply_command_args(base: &GameProfile, args: &CommandArgs) -> GameProfile {
    let mut profile = base.clone();
    profile.launch.command_arguments.enabled_argument_ids = args.enabled_argument_ids.clone();
    profile.launch.command_arguments.custom_args = args.custom_args.clone();
    profile
}

/// The revision of `base` with `args` applied, as the writer would store it.
#[must_use]
pub fn command_args_revision(base: &ProfileBase, args: &CommandArgs) -> RevisionHash {
    revision_of(apply_command_args(&base.0, args))
}

/// `profile` as a command-arguments load.
fn command_args_load(profile: GameProfile) -> CommandArgsLoad {
    let section = &profile.launch.command_arguments;
    let args = CommandArgs {
        enabled_argument_ids: section.enabled_argument_ids.clone(),
        custom_args: section.custom_args.clone(),
    };
    let revision = revision_of(profile.clone());
    CommandArgsLoad {
        base: ProfileBase(profile),
        args,
        revision,
    }
}

/// A load for UI tests whose fake port has no store: `args` on a default profile.
#[cfg(any(test, feature = "test-support"))]
#[must_use]
pub fn command_args_test_load(args: &CommandArgs) -> CommandArgsLoad {
    command_args_load(apply_command_args(&GameProfile::default(), args))
}

/// The curated catalog, in catalog order.
pub(super) async fn catalog(app: &BootstrappedApp) -> Vec<CommandArgEntry> {
    app.services()
        .catalog
        .command_argument_catalog()
        .await
        .entries
        .into_iter()
        .map(Into::into)
        .collect()
}

/// `name`'s command arguments as the editor loads the profile.
pub(super) async fn load(
    app: &BootstrappedApp,
    name: String,
) -> Result<CommandArgsLoad, ServiceError> {
    Ok(command_args_load(load_for_edit(app, name).await?))
}

/// One command-arguments autosave through the shared revision-checked flow.
pub(super) async fn write(app: BootstrappedApp, job: CommandArgsSaveJob) -> CommandArgsSaveOutcome {
    let CommandArgsSaveJob {
        origin,
        name,
        args,
        method,
        expected,
        keep_mine,
    } = job;
    let payload = CommandArgumentsPayload {
        enabled_argument_ids: args.enabled_argument_ids.clone(),
        custom_args: args.custom_args.clone(),
    };
    let method =
        crosshook_view_model::launch::options::command_args::method_wire(method).to_owned();
    let section = app.services().profiles.save_command_arguments_with_origin(
        name.clone(),
        payload,
        Some(method),
        origin,
    );
    let saved = save_section_checked(
        &app,
        name,
        expected.as_ref(),
        keep_mine,
        |disk| apply_command_args(disk, &args),
        async move { section.await.map(|_| ()) },
    )
    .await;
    match saved {
        Ok(profile) => {
            let loaded = Box::new(command_args_load(profile));
            CommandArgsSaveOutcome::Committed {
                revision: loaded.revision.clone(),
                loaded,
            }
        }
        Err(WriteRefusal::ChangedOnDisk { revision }) => {
            CommandArgsSaveOutcome::ChangedOnDisk { revision }
        }
        Err(WriteRefusal::Failed(error)) => CommandArgsSaveOutcome::Failed(error),
    }
}
