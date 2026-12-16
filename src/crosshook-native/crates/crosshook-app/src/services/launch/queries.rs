//! Read-only launch commands and session reset.
//!
//! [`LaunchService::steam_launch_options_command`] (pure) and
//! [`LaunchService::reset_sessions`] (in-memory) are synchronous (S7).
//! [`LaunchService::validate`], [`LaunchService::preview`] and
//! [`LaunchService::launch_history`] touch the filesystem, host probes or
//! stores, so blocking work runs through Tokio's blocking pool
//! ([`run_blocking`] / `spawn_blocking`). The running-session snapshot lives
//! in `sessions`.

use std::collections::BTreeMap;

use crosshook_core::launch::{
    self, build_launch_preview, escape_steam_token, resolve_command_arguments_for_method,
    session_profile_key_for_name, LaunchPreview, LaunchRequest, LaunchRequestError,
    LaunchValidationIssue, TeardownReason, ValidationError, ValidationSeverity,
    METHOD_STEAM_APPLAUNCH,
};
use crosshook_core::metadata::{LaunchHistoryEntry, MetadataStore, MAX_HISTORY_LIST_LIMIT};
use crosshook_core::profile::{resolve_launch_method, GameProfile, GamescopeConfig};
use crosshook_core::settings::{AppSettingsData, SettingsStore, UmuPreference};
use crosshook_core::steam::resolve_steam_client_install_path;
use crosshook_core::umu_database;

use super::warnings::collect_mod_coexistence_warnings;
use super::{run_blocking, LaunchService};
use crate::AppError;

/// Default number of history rows returned by [`LaunchService::launch_history`]
/// when the caller passes no limit (the Tauri command's default).
const DEFAULT_HISTORY_LIST_LIMIT: u32 = 20;

/// Maps a blocking-task [`tokio::task::JoinError`] to a sanitized fatal
/// [`LaunchValidationIssue`] without leaking panic payloads across IPC.
pub(super) fn join_error_to_validation_issue(
    error: tokio::task::JoinError,
) -> LaunchValidationIssue {
    let sanitized = AppError::from(error);
    LaunchValidationIssue {
        message: sanitized.message().to_string(),
        help: "Retry launch validation; if this persists, export diagnostics.".to_string(),
        severity: ValidationSeverity::Fatal,
        code: Some("internal_error".to_string()),
        trainer_hash_stored: None,
        trainer_hash_current: None,
        trainer_sha256_community: None,
        hook_id: None,
        hook_name: None,
        hook_stage: None,
        hook_exit_code: None,
        hook_timed_out: None,
    }
}

/// Populates `req.resolved_umu_game_id` from settings and the umu database.
///
/// Settings default on a load error; the lookup itself is fail-soft (a failed
/// or disabled lookup resolves to the fallback GAMEID, never an error).
pub(super) async fn enrich_umu_gameid(
    settings: &SettingsStore,
    metadata: &MetadataStore,
    req: &mut LaunchRequest,
) {
    let settings = settings.clone();
    let loaded = match run_blocking(move || settings.load().map_err(AppError::from)).await {
        Ok(data) => data,
        Err(error) => {
            tracing::warn!(
                kind = ?error.kind(),
                %error,
                "failed to load settings for UMU GAMEID lookup; falling back to defaults"
            );
            AppSettingsData::default()
        }
    };
    req.resolved_umu_game_id =
        Some(umu_database::resolve_umu_game_id(req, loaded.umu_database_lookup, metadata).await);
}

pub(super) async fn validate_with<F>(
    req: LaunchRequest,
    validator: F,
) -> Result<(), LaunchValidationIssue>
where
    F: FnOnce(&LaunchRequest) -> Result<(), LaunchValidationIssue> + Send + 'static,
{
    tokio::task::spawn_blocking(move || validator(&req))
        .await
        .unwrap_or_else(|error| Err(join_error_to_validation_issue(error)))
}

impl LaunchService {
    /// Give Classic's editor a concrete method after profile/defaults loading.
    pub fn resolve_profile_method(&self, mut profile: GameProfile) -> GameProfile {
        profile.launch.method = resolve_launch_method(&profile).to_owned();
        profile
    }

    /// Build a phase-neutral request from a draft or a saved profile. A name
    /// accompanying a draft associates its launch session with that profile.
    ///
    /// # Errors
    /// Returns an error for an unsupported override or a missing/unreadable
    /// saved profile. An incomplete profile with no executable returns `None`.
    pub async fn build_launch_request(
        &self,
        profile_name: Option<String>,
        draft: Option<GameProfile>,
        method_override: Option<String>,
        steam_client_install_path: Option<String>,
        umu_default: Option<UmuPreference>,
    ) -> Result<Option<LaunchRequest>, AppError> {
        let name = profile_name.as_deref().unwrap_or_default();
        let profile = match draft {
            Some(profile) => profile,
            None => {
                let profiles = self.profiles.clone();
                let name = name.trim().to_owned();
                run_blocking(move || Ok(profiles.load(&name)?)).await?
            }
        };
        let method = method_override
            .as_deref()
            .unwrap_or_else(|| resolve_launch_method(&profile));
        let mut request = match LaunchRequest::from_profile(
            &profile,
            method,
            "",
            name,
            umu_default.unwrap_or_default(),
        ) {
            Ok(request) => request,
            Err(LaunchRequestError::MissingGamePath) => return Ok(None),
            Err(error) => return Err(AppError::validation("method_override", error.to_string())),
        };
        run_blocking(move || {
            let path = resolve_steam_client_install_path(
                &request.steam.compatdata_path,
                steam_client_install_path.as_deref().unwrap_or_default(),
            );
            request.steam.steam_client_install_path = path.to_string_lossy().into_owned();
            Ok(Some(request))
        })
        .await
    }

    /// Validates a launch request on Tokio's blocking pool (validation probes
    /// local paths and, under Flatpak, host paths), returning the first issue.
    ///
    /// # Errors
    /// [`LaunchValidationIssue`] describing the first failing rule, or a
    /// sanitized fatal issue if the blocking task panics or is cancelled.
    pub async fn validate(&self, req: LaunchRequest) -> Result<(), LaunchValidationIssue> {
        let command_probe = self.command_probe;
        validate_with(req, move |req| {
            launch::validate_with_command_probe(req, command_probe).map_err(|error| error.issue())
        })
        .await
    }

    /// Builds the dry-run preview: UMU enrichment first, then the core
    /// preview on Tokio's blocking pool, then **only** the mod-coexistence
    /// warnings appended to `preview.validation.issues` (I-16 — never
    /// low-disk, offline or trainer-hash warnings).
    ///
    /// # Errors
    /// [`AppError`] with the core preview builder's message verbatim.
    pub async fn preview(&self, mut req: LaunchRequest) -> Result<LaunchPreview, AppError> {
        enrich_umu_gameid(&self.settings, &self.umu_cache, &mut req).await;
        let (req, mut preview) = run_blocking(move || {
            let preview = build_launch_preview(&req).map_err(|error| {
                AppError::new(crate::AppErrorKind::Validation { field: "launch" }, error)
            })?;
            Ok((req, preview))
        })
        .await?;
        let mut coexistence =
            collect_mod_coexistence_warnings(&req, &self.profiles, &self.metadata).await;
        preview.validation.issues.append(&mut coexistence);
        Ok(preview)
    }

    /// Builds a Steam per-game "Launch Options" line from the optimization IDs
    /// plus profile custom env vars (custom wins on duplicate keys).
    ///
    /// When `gamescope` is enabled the compositor is inserted as a wrapper
    /// before `%command%`, except inside a gamescope session when nesting is
    /// not allowed (the `proton_run` rule); resolved command-argument tokens are appended after
    /// it when `enabled_argument_ids` or `custom_command_args` are non-empty.
    ///
    /// # Errors
    /// [`AppError`] when an option or argument ID fails to resolve.
    pub fn steam_launch_options_command(
        &self,
        enabled_option_ids: &[String],
        custom_env_vars: &BTreeMap<String, String>,
        gamescope: Option<&GamescopeConfig>,
        enabled_argument_ids: &[String],
        custom_command_args: &[String],
    ) -> Result<String, AppError> {
        let mut command = launch::build_steam_launch_options_command(
            enabled_option_ids,
            custom_env_vars,
            gamescope,
        )
        .map_err(|error| {
            AppError::new(
                crate::AppErrorKind::Validation { field: "launch" },
                error.to_string(),
            )
        })?;

        if enabled_argument_ids.is_empty() && custom_command_args.is_empty() {
            return Ok(command);
        }

        let resolved = resolve_command_arguments_for_method(
            enabled_argument_ids,
            custom_command_args,
            METHOD_STEAM_APPLAUNCH,
        )
        .map_err(|error| {
            AppError::new(
                crate::AppErrorKind::Validation {
                    field: "command_arguments",
                },
                ValidationError::from(error).message(),
            )
        })?;

        for token in resolved.tokens {
            command.push(' ');
            command.push_str(&escape_steam_token(&token));
        }

        Ok(command)
    }

    /// Recent launch rows for a profile (newest first), without diagnostic
    /// JSON. An unavailable metadata store yields an empty list.
    ///
    /// # Errors
    /// [`AppError`] validation when the trimmed `profile_name` is empty, or a
    /// store error mapped to its sanitized kind.
    pub async fn launch_history(
        &self,
        profile_name: String,
        limit: Option<u32>,
    ) -> Result<Vec<LaunchHistoryEntry>, AppError> {
        let profile_name = profile_name.trim().to_string();
        if profile_name.is_empty() {
            return Err(AppError::validation(
                "profile_name",
                "profile_name is required",
            ));
        }
        if !self.metadata.is_available() {
            return Ok(Vec::new());
        }
        let cap = limit
            .unwrap_or(DEFAULT_HISTORY_LIST_LIMIT)
            .min(MAX_HISTORY_LIST_LIMIT as u32) as usize;
        let metadata = self.metadata.clone();
        run_blocking(move || Ok(metadata.query_launch_history_for_profile(&profile_name, cap)?))
            .await
    }

    /// User-initiated launch reset: cancels every active session (game and
    /// trainer) registered for the profile. Returns the number of sessions
    /// signalled — 0 when nothing was registered.
    pub fn reset_sessions(&self, profile_name: &str) -> usize {
        let profile_key = session_profile_key_for_name(Some(profile_name));
        self.registry
            .cancel_sessions_for_profile(&profile_key, TeardownReason::UserRequest)
    }
}
