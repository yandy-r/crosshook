use std::path::PathBuf;

use crate::args::{GlobalOptions, ProfileArgs, ProfileCommand};
use crate::cli_error::{profile_load_error, CliError};
use crate::store::{load_settings, profile_store, settings_store, shares_installed_metadata};
use crosshook_app::services::profiles::{LegacyImport, ProfileWriter};
use crosshook_app::EventBus;
use crosshook_core::metadata::MetadataStore;
use crosshook_core::profile::{export_community_profile, resolve_launch_method};

pub(crate) async fn handle_profile_command(
    command: ProfileArgs,
    global: &GlobalOptions,
) -> Result<(), CliError> {
    let open_profiles = || {
        let store = settings_store(global.config.as_deref())?;
        profile_store(&load_settings(&store)?, &store)
    };
    match command.command {
        ProfileCommand::List => {
            let store = open_profiles()?;
            let profiles = store
                .list()
                .map_err(|e| format!("failed to list profiles: {e}"))?;
            let count = profiles.len();
            let profiles_dir = store.base_path.to_string_lossy().into_owned();

            if global.json {
                #[derive(serde::Serialize)]
                struct ListOutput<'a> {
                    profiles: &'a [String],
                    count: usize,
                    profiles_dir: String,
                }
                let output = ListOutput {
                    profiles: &profiles,
                    count,
                    profiles_dir,
                };
                println!("{}", serde_json::to_string_pretty(&output)?);
            } else {
                for name in &profiles {
                    println!("{name}");
                }
                println!("{count} profile(s) in {profiles_dir}");
            }
        }
        ProfileCommand::Import(command) => {
            if global.verbose {
                eprintln!("legacy profile: {}", command.legacy_path.display());
            }

            let imported = import_legacy(command.legacy_path.clone(), global).await?;
            let profile_name = imported.name.as_str();
            let launch_method = resolve_launch_method(&imported.profile);

            if global.json {
                let output = serde_json::json!({
                    "imported": true,
                    "profile_name": profile_name,
                    "legacy_path": command.legacy_path.display().to_string(),
                    "launch_method": launch_method,
                });
                println!("{}", serde_json::to_string_pretty(&output)?);
            } else {
                println!(
                    "Imported profile \"{}\" from {} (launch method: {})",
                    profile_name,
                    command.legacy_path.display(),
                    launch_method
                );
            }
        }
        ProfileCommand::Export(command) => {
            let profile_name = command
                .profile
                .or_else(|| global.profile.clone())
                .ok_or("a profile name is required; use --profile or -p")?;

            let output_path = command.output.unwrap_or_else(|| {
                std::env::current_dir()
                    .unwrap_or_else(|_| PathBuf::from("."))
                    .join(format!("{profile_name}.crosshook.json"))
            });

            // W-4 security mitigation: reject symlinks at output path
            if output_path
                .symlink_metadata()
                .map(|m| m.file_type().is_symlink())
                .unwrap_or(false)
            {
                return Err("output path is a symlink; refusing to write".into());
            }

            if let Some(parent) = output_path.parent() {
                if !parent.as_os_str().is_empty() && !parent.exists() {
                    return Err(
                        format!("output directory does not exist: {}", parent.display()).into(),
                    );
                }
            }

            let store = open_profiles()?;
            // Load first so a missing profile exits 3, as in `launch`; the
            // exchange error no longer says which store error it was.
            store
                .load(&profile_name)
                .map_err(|e| profile_load_error(&profile_name, e))?;
            export_community_profile(store.base_path.as_path(), &profile_name, &output_path)
                .map_err(|e| format!("failed to export profile: {e}"))?;

            if global.json {
                let output = serde_json::json!({
                    "exported": true,
                    "profile_name": profile_name,
                    "output_path": output_path.display().to_string(),
                });
                println!("{}", serde_json::to_string_pretty(&output)?);
            } else {
                println!(
                    "Exported profile \"{}\" to {}",
                    profile_name,
                    output_path.display()
                );
            }
        }
    }

    Ok(())
}

/// Imports the legacy `.profile` at `legacy_path` through the same
/// [`ProfileWriter`] path as the GUI: one `O_NOFOLLOW` read of a regular
/// file, the shared write lock, metadata observe and an `Import` revision.
/// A relative path is made absolute lexically (links are not resolved).
/// Metadata is recorded only when the profiles directory is the one the
/// installed database describes.
async fn import_legacy(
    legacy_path: PathBuf,
    global: &GlobalOptions,
) -> Result<LegacyImport, CliError> {
    let legacy_path = std::path::absolute(&legacy_path)
        .map_err(|e| format!("cannot resolve import path: {e}"))?;
    let installed_settings_store = settings_store(None)?;
    let active_settings_store = settings_store(global.config.as_deref())?;
    let settings = load_settings(&active_settings_store)?;
    let profiles = profile_store(&settings, &active_settings_store)?;
    let metadata = if shares_installed_metadata(
        &profiles,
        &settings,
        &installed_settings_store,
        global.config.is_some(),
        "profile history",
    ) {
        MetadataStore::try_new().unwrap_or_else(|_| MetadataStore::disabled())
    } else {
        MetadataStore::disabled()
    };
    let writer = ProfileWriter::new(
        profiles,
        metadata,
        active_settings_store,
        EventBus::default(),
    );
    let failed = |e: crosshook_app::AppError| format!("failed to import profile: {e}");
    let preview = writer
        .preview_legacy(legacy_path.clone())
        .await
        .map_err(failed)?;
    let commit = writer
        .import_legacy(legacy_path, preview.fingerprint)
        .await
        .map_err(failed)?;
    Ok(commit.into_output())
}
