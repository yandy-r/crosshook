//! Settings page effects: typed partial saves, the SteamGridDB key,
//! recent files and layout reset, all on the app runtime.
//!
//! [`SettingsEffects`] answers every `PageEffect` through a
//! [`SettingsPort`]; [`AppSettings`] is the production port over
//! `crosshook-app`. Section saves are coalesced by [`SettingsWriter`]:
//! one task debounces each section for [`SAVE_DEBOUNCE`], merges patches
//! (the newest value of each field wins), writes once through
//! `SettingsService::update` — so layout keys, the key and unknown keys
//! survive — then reloads the snapshot the view-model rebaselines from.
//! Picker, link and restart effects need gpui or the process image, so
//! the runner declines them (`None`); the screen wires those buttons
//! through its host instead.

use std::rc::Rc;
use std::time::Duration;

use crosshook_core::settings::{
    ControllerMode, HighContrastPreference, ReducedMotionPreference, UmuDatabaseLookupPreference,
    UmuPreference, UI_CONSOLE_DRAWER_HEIGHT_DEFAULT, UI_INSPECTOR_WIDTH_DEFAULT,
};
use crosshook_view_model::settings::live_lists::LiveData;
use crosshook_view_model::settings::{
    ContrastChoice, ControllerChoice, DensityChoice, LogFilter, MotionChoice, PageEffect,
    PageIntent, RecentFiles, RendererChoice, RendererInfo, RendererSource, RunnerChoice, SaveId,
    SettingsPageModel, SettingsPatch, SettingsSection, SettingsSnapshot,
};
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use tokio::sync::oneshot;

use super::call::LocalFuture;
use super::effects::EffectRunner;
use super::runtime;
use super::Session;
use crate::platform::renderer::{Renderer, RequestSource};

mod diagnostics;
mod host;
mod launchers;
mod live;
mod storage;
mod writer;

pub use diagnostics::diagnostics_host;
pub use host::{restart_app, settings_host};
pub(crate) use launchers::kept_files;
pub use launchers::LauncherEffects;
pub use storage::StorageEffects;
pub use writer::SettingsWriter;

/// How long a section save waits for further edits before writing.
pub const SAVE_DEBOUNCE: Duration = Duration::from_millis(300);

/// The service calls the Settings page needs. Every future resolves off
/// the foreground thread (the production port runs on the app runtime).
pub trait SettingsPort: 'static {
    /// Full snapshot: settings, resolved paths, recent files, renderer.
    fn load(&self) -> LocalFuture<Result<SettingsSnapshot, ServiceError>>;
    /// Applies one section patch and reloads the snapshot.
    fn save_patch(
        &self,
        patch: SettingsPatch,
    ) -> LocalFuture<Result<SettingsSnapshot, ServiceError>>;
    /// Sets (`Some`, trimmed by the service) or clears the key.
    fn save_steam_key(&self, key: Option<String>) -> LocalFuture<Result<(), ServiceError>>;
    /// Clears every recent-files list.
    fn clear_recent(&self) -> LocalFuture<Result<(), ServiceError>>;
    /// Clears only the `[ui]` layout keys.
    fn reset_layout(&self) -> LocalFuture<Result<(), ServiceError>>;
    /// Runtime-only lists: Proton providers, install roots, detection.
    fn live_data(&self) -> LocalFuture<LiveData>;
    /// The recent-files lists alone (missing paths dropped, capped).
    fn recent_files(&self) -> LocalFuture<Result<RecentFiles, ServiceError>>;
}

/// Production [`SettingsPort`] over the bootstrapped app.
pub struct AppSettings {
    session: Session,
}

impl AppSettings {
    /// Wraps `session`.
    pub fn new(session: Session) -> Self {
        Self { session }
    }
}

impl SettingsPort for AppSettings {
    fn live_data(&self) -> LocalFuture<LiveData> {
        let work = self.session.run(live::load_live_data(self.session.clone()));
        // A shut-down runtime answers with every list unknown.
        Box::pin(async move { work.await.unwrap_or_default() })
    }

    fn recent_files(&self) -> LocalFuture<Result<RecentFiles, ServiceError>> {
        let recent = self.session.app().services().recent_files.clone();
        let work = self.session.run(async move {
            let loaded = recent.load().await.map_err(ServiceError::from)?;
            Ok(RecentFiles {
                game_paths: loaded.game_paths,
                trainer_paths: loaded.trainer_paths,
                dll_paths: loaded.dll_paths,
            })
        });
        Box::pin(async move { work.await? })
    }

    fn load(&self) -> LocalFuture<Result<SettingsSnapshot, ServiceError>> {
        let work = self.session.run(load_snapshot(self.session.clone()));
        Box::pin(async move { work.await? })
    }

    fn save_patch(
        &self,
        patch: SettingsPatch,
    ) -> LocalFuture<Result<SettingsSnapshot, ServiceError>> {
        let settings = self.session.app().services().settings.clone();
        let load_session = self.session.clone();
        let work = self.session.run(async move {
            settings
                .update(move |data| apply_patch(data, &patch))
                .await
                .map_err(ServiceError::from)?;
            load_snapshot(load_session).await
        });
        Box::pin(async move { work.await? })
    }

    fn save_steam_key(&self, key: Option<String>) -> LocalFuture<Result<(), ServiceError>> {
        let settings = self.session.app().services().settings.clone();
        let work = self.session.run(async move {
            settings
                .save_steamgriddb_key(key)
                .await
                .map_err(ServiceError::from)
        });
        Box::pin(async move { work.await? })
    }

    fn clear_recent(&self) -> LocalFuture<Result<(), ServiceError>> {
        let recent = self.session.app().services().recent_files.clone();
        let work = self.session.run(async move {
            recent
                .save(Default::default())
                .await
                .map_err(ServiceError::from)
        });
        Box::pin(async move { work.await? })
    }

    fn reset_layout(&self) -> LocalFuture<Result<(), ServiceError>> {
        let settings = self.session.app().services().settings.clone();
        let work = self.session.run(async move {
            settings
                .update(move |data| {
                    data.ui.inspector_width = UI_INSPECTOR_WIDTH_DEFAULT;
                    data.ui.console_drawer_height = UI_CONSOLE_DRAWER_HEIGHT_DEFAULT;
                    data.ui.sidebar_collapsed = false;
                    data.ui.palette_recent.clear();
                    data.ui.panes.clear();
                })
                .await
                .map(|_| ())
                .map_err(ServiceError::from)
        });
        Box::pin(async move { work.await? })
    }
}

/// Loads the page snapshot from the app's services. Runs on tokio.
async fn load_snapshot(session: Session) -> Result<SettingsSnapshot, ServiceError> {
    runtime::assert_off_ui_thread();
    let services = session.app().services();
    let loaded = services.settings.load().await.map_err(ServiceError::from)?;
    let recent = services
        .recent_files
        .load()
        .await
        .map_err(ServiceError::from)?;
    let steam_path = services.steam.default_client_install_path().await;
    let plan = session.plan();
    Ok(snapshot_from(
        &loaded.data,
        loaded.resolved_profiles_directory.display().to_string(),
        loaded.active_profiles_directory.display().to_string(),
        loaded.profiles_directory_requires_restart,
        RecentFiles {
            game_paths: recent.game_paths,
            trainer_paths: recent.trainer_paths,
            dll_paths: recent.dll_paths,
        },
        steam_path,
        plan,
    ))
}

/// Maps stored settings into the page snapshot.
fn snapshot_from(
    data: &crosshook_core::settings::AppSettingsData,
    resolved: String,
    active: String,
    requires_restart: bool,
    recent_files: RecentFiles,
    steam_client_path: String,
    plan: &crate::platform::renderer::RendererPlan,
) -> SettingsSnapshot {
    SettingsSnapshot {
        auto_load_last_profile: data.auto_load_last_profile,
        last_used_profile: data.last_used_profile.clone(),
        default_proton_path: data.default_proton_path.clone(),
        default_launch_method: data.default_launch_method.clone(),
        default_bundled_preset_id: data.default_bundled_optimization_preset_id.clone(),
        default_trainer_loading_mode: data.default_trainer_loading_mode.clone(),
        runner: runner_from(data.umu_preference),
        umu_lookup_enabled: data.umu_database_lookup.is_enabled(),
        steam_client_path,
        proton_provider: data.protonup_default_provider.clone(),
        proton_install_root: data.protonup_default_install_root.clone(),
        proton_include_prereleases: data.protonup_include_prereleases,
        proton_auto_suggest: data.protonup_auto_suggest,
        proton_binary_path: data.protonup_binary_path.clone(),
        ui_scale: data.ui.ui_scale,
        density: density_from(data.ui.density),
        log_filter: LogFilter::parse(&data.log_filter).unwrap_or(LogFilter::Info),
        console_collapsed_default: data.console_drawer_collapsed_default,
        recent_files_limit: data.recent_files_limit,
        recent_files,
        contrast: contrast_from(data.high_contrast),
        motion: motion_from(data.reduced_motion),
        controller: controller_from(data.ui.controller_mode),
        protontricks_path: data.protontricks_binary_path.clone(),
        auto_install_prefix_deps: data.auto_install_prefix_deps,
        profiles_directory: data.profiles_directory.clone(),
        resolved_profiles_directory: resolved,
        active_profiles_directory: active,
        profiles_requires_restart: requires_restart,
        config_history_max: data.config_history.max_revisions,
        has_steamgriddb_key: data
            .steamgriddb_api_key
            .as_deref()
            .is_some_and(|k| !k.is_empty()),
        renderer: RendererInfo {
            persisted: renderer_from_core(data.ui.renderer),
            effective: renderer_from_plan(plan.renderer),
            requested: renderer_from_plan(plan.requested),
            source: source_from(plan.request_source),
            reason: plan.reason.describe(),
        },
    }
}

/// Applies a partial patch to stored settings. Only named fields change.
pub fn apply_patch(data: &mut crosshook_core::settings::AppSettingsData, patch: &SettingsPatch) {
    if let Some(v) = patch.auto_load_last_profile {
        data.auto_load_last_profile = v;
    }
    if let Some(v) = &patch.default_proton_path {
        data.default_proton_path = v.clone();
    }
    if let Some(v) = &patch.default_launch_method {
        data.default_launch_method = v.clone();
    }
    if let Some(v) = &patch.default_bundled_preset_id {
        data.default_bundled_optimization_preset_id = v.clone();
    }
    if let Some(v) = &patch.default_trainer_loading_mode {
        data.default_trainer_loading_mode = v.clone();
    }
    if let Some(v) = patch.runner {
        data.umu_preference = runner_to(v);
    }
    if let Some(v) = patch.umu_lookup_enabled {
        data.umu_database_lookup = if v {
            UmuDatabaseLookupPreference::Enabled
        } else {
            UmuDatabaseLookupPreference::Disabled
        };
    }
    if let Some(v) = &patch.proton_provider {
        data.protonup_default_provider = v.clone();
    }
    if let Some(v) = &patch.proton_install_root {
        data.protonup_default_install_root = v.clone();
    }
    if let Some(v) = patch.proton_include_prereleases {
        data.protonup_include_prereleases = v;
    }
    if let Some(v) = patch.proton_auto_suggest {
        data.protonup_auto_suggest = v;
    }
    if let Some(v) = &patch.proton_binary_path {
        data.protonup_binary_path = v.clone();
    }
    if let Some(v) = patch.ui_scale {
        data.ui.ui_scale = v;
    }
    if let Some(v) = patch.density {
        data.ui.density = density_to(v);
    }
    if let Some(v) = patch.renderer {
        data.ui.renderer = renderer_to_core(v);
    }
    if let Some(v) = patch.log_filter {
        data.log_filter = v.as_str().to_owned();
    }
    if let Some(v) = patch.console_collapsed_default {
        data.console_drawer_collapsed_default = v;
    }
    if let Some(v) = patch.recent_files_limit {
        data.recent_files_limit = v;
    }
    if let Some(v) = patch.contrast {
        data.high_contrast = contrast_to(v);
    }
    if let Some(v) = patch.motion {
        data.reduced_motion = motion_to(v);
    }
    if let Some(v) = patch.controller {
        data.ui.controller_mode = controller_to(v);
    }
    if let Some(v) = &patch.protontricks_path {
        data.protontricks_binary_path = v.clone();
    }
    if let Some(v) = patch.auto_install_prefix_deps {
        data.auto_install_prefix_deps = v;
    }
    if let Some(v) = &patch.profiles_directory {
        data.profiles_directory = v.clone();
    }
    if let Some(v) = patch.config_history_max {
        data.config_history.max_revisions = v;
    }
}

/// Merges `newer` into `patch`; fields set in `newer` win.
pub fn merge_patch(patch: &mut SettingsPatch, newer: SettingsPatch) {
    macro_rules! take {
        ($field:ident) => {
            if newer.$field.is_some() {
                patch.$field = newer.$field;
            }
        };
    }
    take!(auto_load_last_profile);
    take!(default_proton_path);
    take!(default_launch_method);
    take!(default_bundled_preset_id);
    take!(default_trainer_loading_mode);
    take!(runner);
    take!(umu_lookup_enabled);
    take!(proton_provider);
    take!(proton_install_root);
    take!(proton_include_prereleases);
    take!(proton_auto_suggest);
    take!(proton_binary_path);
    take!(ui_scale);
    take!(density);
    take!(renderer);
    take!(log_filter);
    take!(console_collapsed_default);
    take!(recent_files_limit);
    take!(contrast);
    take!(motion);
    take!(controller);
    take!(protontricks_path);
    take!(auto_install_prefix_deps);
    take!(profiles_directory);
    take!(config_history_max);
}

fn density_from(d: crosshook_core::settings::UiDensity) -> DensityChoice {
    use crosshook_core::settings::UiDensity as D;
    match d {
        D::Compact => DensityChoice::Compact,
        D::Comfortable => DensityChoice::Comfortable,
        D::Spacious => DensityChoice::Spacious,
    }
}

fn density_to(c: DensityChoice) -> crosshook_core::settings::UiDensity {
    use crosshook_core::settings::UiDensity as D;
    match c {
        DensityChoice::Compact => D::Compact,
        DensityChoice::Comfortable => D::Comfortable,
        DensityChoice::Spacious => D::Spacious,
    }
}

fn renderer_from_core(r: crosshook_core::settings::UiRenderer) -> RendererChoice {
    use crosshook_core::settings::UiRenderer as R;
    match r {
        R::Auto => RendererChoice::Auto,
        R::Vulkan => RendererChoice::Vulkan,
        R::Gl => RendererChoice::Gl,
        R::Lavapipe => RendererChoice::Lavapipe,
        R::LlvmpipeGl => RendererChoice::LlvmpipeGl,
    }
}

fn renderer_to_core(c: RendererChoice) -> crosshook_core::settings::UiRenderer {
    use crosshook_core::settings::UiRenderer as R;
    match c {
        RendererChoice::Auto => R::Auto,
        RendererChoice::Vulkan => R::Vulkan,
        RendererChoice::Gl => R::Gl,
        RendererChoice::Lavapipe => R::Lavapipe,
        RendererChoice::LlvmpipeGl => R::LlvmpipeGl,
    }
}

fn renderer_from_plan(r: Renderer) -> RendererChoice {
    match r {
        Renderer::Auto => RendererChoice::Auto,
        Renderer::Vulkan => RendererChoice::Vulkan,
        Renderer::Gl => RendererChoice::Gl,
        Renderer::Lavapipe => RendererChoice::Lavapipe,
        Renderer::LlvmpipeGl => RendererChoice::LlvmpipeGl,
    }
}

fn source_from(s: RequestSource) -> RendererSource {
    match s {
        RequestSource::Fallback => RendererSource::Fallback,
        RequestSource::Flag => RendererSource::Flag,
        RequestSource::Env => RendererSource::Env,
        RequestSource::Settings => RendererSource::Settings,
        RequestSource::Default => RendererSource::Default,
    }
}

fn controller_from(m: ControllerMode) -> ControllerChoice {
    match m {
        ControllerMode::Auto => ControllerChoice::Auto,
        ControllerMode::On => ControllerChoice::On,
        ControllerMode::Off => ControllerChoice::Off,
    }
}

fn controller_to(c: ControllerChoice) -> ControllerMode {
    match c {
        ControllerChoice::Auto => ControllerMode::Auto,
        ControllerChoice::On => ControllerMode::On,
        ControllerChoice::Off => ControllerMode::Off,
    }
}

fn contrast_from(p: HighContrastPreference) -> ContrastChoice {
    match p {
        HighContrastPreference::Auto => ContrastChoice::Auto,
        HighContrastPreference::On => ContrastChoice::On,
        HighContrastPreference::Off => ContrastChoice::Off,
    }
}

fn contrast_to(c: ContrastChoice) -> HighContrastPreference {
    match c {
        ContrastChoice::Auto => HighContrastPreference::Auto,
        ContrastChoice::On => HighContrastPreference::On,
        ContrastChoice::Off => HighContrastPreference::Off,
    }
}

fn motion_from(p: ReducedMotionPreference) -> MotionChoice {
    match p {
        ReducedMotionPreference::Auto => MotionChoice::Auto,
        ReducedMotionPreference::Reduced => MotionChoice::Reduced,
        ReducedMotionPreference::Full => MotionChoice::Full,
    }
}

fn motion_to(c: MotionChoice) -> ReducedMotionPreference {
    match c {
        MotionChoice::Auto => ReducedMotionPreference::Auto,
        MotionChoice::Reduced => ReducedMotionPreference::Reduced,
        MotionChoice::Full => ReducedMotionPreference::Full,
    }
}

fn runner_from(p: UmuPreference) -> RunnerChoice {
    match p {
        UmuPreference::Auto => RunnerChoice::Auto,
        UmuPreference::Umu => RunnerChoice::Umu,
        UmuPreference::Proton => RunnerChoice::Proton,
    }
}

fn runner_to(c: RunnerChoice) -> UmuPreference {
    match c {
        RunnerChoice::Auto => UmuPreference::Auto,
        RunnerChoice::Umu => UmuPreference::Umu,
        RunnerChoice::Proton => UmuPreference::Proton,
    }
}

fn shutting_down() -> ServiceError {
    ServiceError::new(ServiceErrorKind::Cancelled, "CrossHook is shutting down")
}

/// Runs Settings effects through a port, with debounced section saves.
pub struct SettingsEffects<P> {
    port: Rc<P>,
    writer: SettingsWriter,
}

impl<P: SettingsPort> SettingsEffects<P> {
    /// Wraps `port`; `writer` coalesces section saves.
    pub fn runner(port: P, writer: SettingsWriter) -> Rc<dyn EffectRunner<SettingsPageModel>> {
        Rc::new(Self {
            port: Rc::new(port),
            writer,
        })
    }
}

impl<P: SettingsPort> EffectRunner<SettingsPageModel> for SettingsEffects<P> {
    fn run(&self, effect: PageEffect) -> LocalFuture<Option<PageIntent>> {
        match effect {
            PageEffect::Load => {
                let load = self.port.load();
                Box::pin(async move {
                    Some(match load.await {
                        Ok(snapshot) => PageIntent::Loaded(snapshot),
                        Err(error) => PageIntent::LoadFailed(error),
                    })
                })
            }
            PageEffect::SaveSection { section, id, patch } => {
                let save = self.writer.save(section, id, *patch);
                Box::pin(async move {
                    let result = save.await;
                    Some(PageIntent::SaveFinished {
                        section,
                        id,
                        result,
                    })
                })
            }
            PageEffect::SaveSteamKey { key } => {
                let submitted = key
                    .clone()
                    .unwrap_or_else(|| crosshook_view_model::Secret::new(""));
                let has_key = key.as_ref().is_some_and(|k| !k.expose().trim().is_empty());
                let raw = key.map(|k| k.expose().to_owned());
                let save = self.port.save_steam_key(raw);
                Box::pin(async move {
                    Some(PageIntent::SteamKeyFinished(
                        save.await.map(|()| has_key),
                        submitted,
                    ))
                })
            }
            PageEffect::ClearRecentFiles => {
                let clear = self.port.clear_recent();
                Box::pin(async move { Some(PageIntent::RecentCleared(clear.await)) })
            }
            PageEffect::LoadLiveData { seq } => {
                let live = self.port.live_data();
                Box::pin(async move {
                    Some(PageIntent::LiveDataLoaded {
                        seq,
                        data: live.await,
                    })
                })
            }
            PageEffect::LoadRecentFiles => {
                let recent = self.port.recent_files();
                Box::pin(async move { Some(PageIntent::RecentRefreshed(recent.await)) })
            }
            PageEffect::ResetLayout => {
                let reset = self.port.reset_layout();
                Box::pin(async move { Some(PageIntent::LayoutReset(reset.await)) })
            }
            // Need gpui (picker parent, link toast) or the process image
            // (restart): the screen handles these through its host.
            PageEffect::PickProfilesDirectory
            | PageEffect::PickProtontricksBinary
            | PageEffect::OpenKeyPage
            | PageEffect::Restart => Box::pin(async move { None }),
        }
    }
}

/// One queued section save.
pub(super) struct QueuedSave {
    /// Section being saved.
    pub section: SettingsSection,
    /// Latest attempt id for the section.
    pub id: SaveId,
    /// Merged patch.
    pub patch: SettingsPatch,
    /// Repliers waiting on this write (stale ids included; the model
    /// ignores them).
    pub replies: Vec<oneshot::Sender<Result<SettingsSnapshot, ServiceError>>>,
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)] // drives the async services from a plain test thread
mod roundtrip_tests;
#[cfg(test)]
mod tests;
