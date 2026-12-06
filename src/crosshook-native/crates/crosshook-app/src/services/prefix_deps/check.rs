//! Tool detection and the read-only `list-installed` check. The check runs
//! as a supervised job (see `check_job`) but takes no prefix key: it never
//! mutates the prefix.

use std::path::Path;

use chrono::Utc;
use crosshook_core::launch::METHOD_STEAM_APPLAUNCH;
use crosshook_core::prefix_deps::runner::{normalize_prefix_path, resolve_proton_build};
use crosshook_core::prefix_deps::{BinaryDetectionResult, DependencyState, PrefixDependencyStatus};
use crosshook_core::profile::resolve_launch_method;
use crosshook_core::settings::AppSettingsData;

use super::messages::tool_error;
use super::tools::{
    profile_proton_path, profile_steam_app_id, resolve_tool, ResolvedTool, ToolContext,
    ToolSelection, SETTINGS_SOURCE,
};
use super::PrefixDepsService;
use crate::services::run_blocking;
use crate::AppError;

impl PrefixDepsService {
    /// Detects winetricks/protontricks, honouring the settings override path.
    ///
    /// # Errors
    /// The settings store's load error.
    pub async fn detect_binary(&self) -> Result<BinaryDetectionResult, AppError> {
        let service = self.clone();
        run_blocking(move || {
            let settings = service.settings.load()?;
            Ok(service.tools.detect(&settings.protontricks_binary_path))
        })
        .await
    }

    /// Checks which of `packages` are installed in `prefix_path` and persists
    /// each package's state (fail-soft).
    ///
    /// # Errors
    /// `Unavailable` [`MSG_NO_TOOL_CHECK`](super::MSG_NO_TOOL_CHECK) without a
    /// tool, `Validation { field: "steam_app_id" }` when only protontricks is
    /// available and the profile has no App ID, `Validation { field:
    /// "prefix_path" }` when it cannot target the prefix, `Validation { field:
    /// "proton_path" }` when winetricks has no usable Proton build of the
    /// profile, the check's own failure (missing prefix, tool failure,
    /// timeout), and `Cancelled` when app shutdown cancelled it. A timed-out
    /// or cancelled check ends every process it started (see `check_job`).
    pub async fn check(
        &self,
        profile_name: String,
        prefix_path: String,
        packages: Vec<String>,
    ) -> Result<Vec<PrefixDependencyStatus>, AppError> {
        let tool = self
            .select_tool(profile_name.clone(), prefix_path.clone())
            .await?;
        let installed = self.run_supervised_check(tool, prefix_path.clone()).await?;

        let metadata = self.metadata.clone();
        run_blocking(move || {
            let profile_id = metadata
                .lookup_profile_id(&profile_name)
                .ok()
                .flatten()
                .unwrap_or_else(|| profile_name.clone());
            let statuses = packages
                .iter()
                .map(|package| {
                    let is_installed = installed.contains(package);
                    let state = if is_installed { "installed" } else { "missing" };
                    if let Err(error) = metadata.upsert_prefix_dep_state(
                        &profile_id,
                        package,
                        &prefix_path,
                        state,
                        None,
                    ) {
                        tracing::warn!(%error, package, "failed to persist prefix dep state");
                    }
                    let now = Utc::now().to_rfc3339();
                    PrefixDependencyStatus {
                        package_name: package.clone(),
                        state: if is_installed {
                            DependencyState::Installed
                        } else {
                            DependencyState::Missing
                        },
                        checked_at: Some(now.clone()),
                        installed_at: is_installed.then_some(now),
                        last_error: None,
                    }
                })
                .collect();
            Ok(statuses)
        })
        .await
    }

    /// Selects the check-time tool for `profile_name`.
    async fn select_tool(
        &self,
        profile_name: String,
        prefix_path: String,
    ) -> Result<ResolvedTool, AppError> {
        let service = self.clone();
        run_blocking(move || {
            let settings = service.settings.load()?;
            service.resolve_profile_tool(&settings, &profile_name, &prefix_path, true)
        })
        .await
    }

    /// Selects the tool for `profile_name` on `prefix_path` (see
    /// [`Self::select_profile_tool`]); `check` picks the check-time text.
    /// A fallback is logged; the panels report it from the repair status.
    /// Blocking.
    pub(super) fn resolve_profile_tool(
        &self,
        settings: &AppSettingsData,
        profile_name: &str,
        prefix_path: &str,
        check: bool,
    ) -> Result<ResolvedTool, AppError> {
        let selection = self.select_profile_tool(settings, profile_name, prefix_path);
        if let Some(fallback) = selection.fallback() {
            tracing::info!(?fallback, "prefix dependency tool fell back");
        }
        selection.result.map_err(|error| tool_error(error, check))
    }

    /// The one tool selection a check, an install and the panels share:
    /// detection with the settings override, the profile's Steam App ID and
    /// Proton build (a profile that fails to load has neither), and the PATH
    /// lookups. Blocking.
    pub(super) fn select_profile_tool(
        &self,
        settings: &AppSettingsData,
        profile_name: &str,
        prefix_path: &str,
    ) -> ToolSelection {
        let detection = self.tools.detect(&settings.protontricks_binary_path);
        let effective = self
            .profiles
            .load(profile_name)
            .ok()
            .map(|profile| profile.effective_profile());
        let steam_app_id = effective.as_ref().and_then(profile_steam_app_id);
        let canonical_prefix_path = normalize_prefix_path(prefix_path).ok();
        // The prefix's own build first: the profile's Proton may be a
        // different build, whose Wine would "update" the prefix. An unusable
        // profile build is kept so the command fails with its specific text.
        let proton_path = resolve_proton_build(
            Path::new(canonical_prefix_path.as_deref().unwrap_or(prefix_path)),
            &|| effective.as_ref().and_then(profile_proton_path),
            None,
        )
        .map(|build| build.path);
        let context = ToolContext {
            steam_app_id: steam_app_id.as_deref(),
            proton_path: proton_path.as_deref(),
            prefix_path,
            canonical_prefix_path: canonical_prefix_path.as_deref(),
            steam_launch: effective
                .as_ref()
                .is_some_and(|profile| resolve_launch_method(profile) == METHOD_STEAM_APPLAUNCH),
        };
        let from_settings = detection.source == SETTINGS_SOURCE;
        ToolSelection {
            from_settings,
            settings_path_unusable: !settings.protontricks_binary_path.trim().is_empty()
                && !from_settings,
            result: resolve_tool(
                &detection,
                &context,
                || self.tools.winetricks_on_path(),
                || self.tools.protontricks_on_path(),
            ),
        }
    }
}
