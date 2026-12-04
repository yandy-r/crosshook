use crate::args::{DiagnosticsArgs, DiagnosticsCommand, GlobalOptions};
use crate::cli_error::CliError;
use crate::store::{load_settings, profile_store, settings_store};
use crosshook_core::export::diagnostics::DiagnosticBundleOptions;
use crosshook_core::metadata::{MetadataStatus, MetadataStore};
use crosshook_core::settings::RecentFilesStore;

pub(crate) fn handle_diagnostics_command(
    args: DiagnosticsArgs,
    global: &GlobalOptions,
) -> Result<(), CliError> {
    match args.command {
        DiagnosticsCommand::Export(command) => {
            let settings_store = settings_store(global.config.as_deref())?;
            let profile_store = profile_store(&load_settings(&settings_store)?, &settings_store)?;

            // Best-effort: a missing/unopenable metadata DB must not block the bundle;
            // the bundle records it as disabled instead. Reason is generic (no paths).
            let (metadata_status, metadata_backup_files) = match MetadataStore::try_new() {
                Ok(store) => (Some(store.status()), store.backup_files()),
                Err(_) => (
                    Some(MetadataStatus::Disabled {
                        reason: "metadata store unavailable".to_string(),
                    }),
                    Vec::new(),
                ),
            };

            let options = DiagnosticBundleOptions {
                redact_paths: command.redact_paths,
                output_dir: command.output,
                metadata_status,
                metadata_backup_files,
                extra_files: Vec::new(),
                recent_files_path: RecentFilesStore::try_new().ok().map(|store| store.path),
            };

            let result = crosshook_core::export::export_diagnostic_bundle(
                &profile_store,
                &settings_store,
                &options,
            )?;

            if global.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("Diagnostic bundle exported: {}", result.archive_path);
                println!("  Profiles:        {}", result.summary.profile_count);
                println!("  Log files:       {}", result.summary.log_file_count);
                println!("  Proton versions: {}", result.summary.proton_install_count);
            }

            Ok(())
        }
    }
}
