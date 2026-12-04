use std::path::Path;
use std::time::SystemTime;

use crate::args::{GlobalOptions, LaunchCommand};
use crate::cli_error::CliError;
use crate::session_presenter::SessionPresenter;
use crate::store::{is_configured_profiles_dir, load_settings, profile_store, settings_store};
use crosshook_app::services::launch::{CliLaunchOptions, LaunchService, LaunchStartError};
use crosshook_app::AppErrorKind;
use crosshook_core::launch::{self, build_launch_preview, LaunchRequest, METHOD_STEAM_APPLAUNCH};
use crosshook_core::metadata::MetadataStore;
use crosshook_core::profile::{resolve_launch_method, ProfileStore};
use crosshook_core::runtime_files::{launch_log_dir, prune_stale, RetentionPolicy};
use crosshook_core::runtime_helpers::RuntimeHelper;
use crosshook_core::steam::resolve_steam_client_install_path;
use crosshook_core::umu_database;

pub(crate) async fn launch_profile(
    command: LaunchCommand,
    global: &GlobalOptions,
) -> Result<(), CliError> {
    let profile_name = command
        .profile
        .or_else(|| global.profile.clone())
        .ok_or("a profile name is required via --profile")?;
    let installed_settings_store = settings_store(None)?;
    let launch_settings_store = match &global.config {
        Some(path) => installed_settings_store
            .clone()
            .with_settings_path(path.clone()),
        None => installed_settings_store.clone(),
    };
    let settings = load_settings(&launch_settings_store)?;
    let store = match command.profile_dir {
        Some(path) => ProfileStore::with_base_path(path),
        None => profile_store(&settings, &launch_settings_store)?,
    };
    let profile = store.load(&profile_name).map_err(|e| {
        CliError::ProfileNotFound(format!("profile \"{profile_name}\" not found: {e}"))
    })?;
    let steam_client_install_path =
        resolve_steam_client_install_path(&profile.steam.compatdata_path, "");
    let mut request = LaunchRequest::from_profile(
        &profile,
        resolve_launch_method(&profile),
        &steam_client_install_path.to_string_lossy(),
        &profile_name,
        settings.umu_preference,
    )
    .map_err(|e| CliError::LaunchFailure(e.to_string()))?;
    request.launch_game_only = true;
    let metadata_store = MetadataStore::try_new().unwrap_or_else(|_| MetadataStore::disabled());
    launch::validate(&request).map_err(|e| CliError::LaunchFailure(e.to_string()))?;

    if command.dry_run {
        // A real launch gets its GAMEID from the service.
        request.resolved_umu_game_id = Some(
            umu_database::resolve_umu_game_id(
                &request,
                settings.umu_database_lookup,
                &metadata_store,
            )
            .await,
        );
        if global.json {
            let preview = build_launch_preview(&request)
                .map_err(|e| CliError::LaunchFailure(e.to_string()))?;
            println!("{}", serde_json::to_string_pretty(&preview)?);
        } else {
            let preview = build_launch_preview(&request)
                .map_err(|e| CliError::LaunchFailure(e.to_string()))?;
            println!("Method:     {}", request.method);
            println!("Game:       {}", request.game_path);
            if !request.trainer_path.is_empty() {
                println!("Trainer:    {}", request.trainer_path);
            }
            if let Some(ref cmd) = preview.effective_command {
                println!("Command:    {cmd}");
            }
            if let Some(ref env) = preview.environment {
                if !env.is_empty() {
                    println!("Environment:");
                    for var in env {
                        println!("  {}={}", var.key, var.value);
                    }
                }
            }
            if let Some(ref wrappers) = preview.wrappers {
                if !wrappers.is_empty() {
                    println!("Wrappers:   {}", wrappers.join(" → "));
                }
            }
            if let Some(ref opts) = preview.steam_launch_options {
                println!("Steam opts: {opts}");
            }
            if let Some(ref err) = preview.directives_error {
                eprintln!("warning: {err}");
            }
        }
        return Ok(());
    }

    let steam_helper = request.method == METHOD_STEAM_APPLAUNCH;
    let scripts_dir = command.scripts_dir.clone();
    // `RuntimeDirError` text is path-free, so it is safe to show.
    let log_dir = launch_log_dir().map_err(|e| CliError::LaunchFailure(e.to_string()))?;
    prune_stale(&log_dir, &RetentionPolicy::default(), SystemTime::now());
    // History and tags are keyed by profile name, so a profile from another
    // directory must not write to the same-named profile's records.
    let record_profile = if global.config.is_some() {
        match load_settings(&installed_settings_store) {
            Ok(installed) => {
                is_configured_profiles_dir(&store, &installed, &installed_settings_store)
            }
            Err(error) => {
                eprintln!(
                    "warning: launch history is disabled because the installed settings could not be loaded ({error})"
                );
                false
            }
        }
    } else {
        is_configured_profiles_dir(&store, &settings, &installed_settings_store)
    };
    let service = LaunchService::for_cli(
        store,
        launch_settings_store,
        metadata_store,
        log_dir,
        CliLaunchOptions {
            profile_name,
            scripts_dir: command.scripts_dir,
            record_profile,
        },
    );
    let mut session = service
        .start_game(request)
        .await
        .map_err(|failure| start_failure(&failure, steam_helper, scripts_dir.as_deref()))?;

    let mut presenter =
        SessionPresenter::new(std::io::stdout(), std::io::stderr(), &session.log_path);
    presenter.warnings(&session.warnings);
    while let Some(event) = session.events.recv().await {
        presenter.event(event);
    }
    // The process ends with this session: let the post-exit hooks, cascade
    // and portal cleanup finish before the runtime is dropped.
    let end = session.events.finished().await;
    presenter.finish(end)
}

/// The CLI error for a launch that never started. Helper resolution is the
/// service's only `Unavailable` start failure.
fn start_failure(
    failure: &LaunchStartError,
    steam_helper: bool,
    scripts_dir: Option<&Path>,
) -> CliError {
    let message = failure.error.message();
    if !steam_helper || failure.error.kind() != AppErrorKind::Unavailable {
        return CliError::LaunchFailure(message.to_string());
    }
    CliError::LaunchFailure(match scripts_dir {
        Some(dir) => explicit_helper_problem(dir).unwrap_or_else(|| message.to_string()),
        None => {
            format!("{message}; pass --scripts-dir <dir containing steam-launch-helper.sh>")
        }
    })
}

/// Why a `--scripts-dir` holds no helper, in the CLI's own words. The service
/// has already refused it; `None` means it failed the core trust check.
fn explicit_helper_problem(dir: &Path) -> Option<String> {
    let helper = dir.join(RuntimeHelper::SteamLaunchHelper.file_name());
    match std::fs::metadata(&helper) {
        Err(error) => Some(format!(
            "helper script not found at {}: {error}",
            helper.display()
        )),
        Ok(meta) if !meta.is_file() => Some(format!(
            "helper script is not a regular file: {}",
            helper.display()
        )),
        Ok(_) => None,
    }
}
