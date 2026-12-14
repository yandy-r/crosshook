//! The only module that calls `crosshook-app` or `crosshook-core`, and the
//! only place blocking I/O runs (AGENTS.md § Native UI rules).
//!
//! Core and app work runs on the tokio runtime built after Phase A, never on
//! gpui's foreground thread: [`runtime::assert_off_ui_thread`] enforces that
//! at runtime, and the `core_calls_stay_in_bridge` test,
//! `scripts/check-ui-layering.sh` and the crate `clippy.toml` enforce the
//! module boundary.
//!
//! Views use the UI-owned API below and never name an app or core type:
//! [`call`] (work off the foreground thread, result applied to a view),
//! [`job_subscription`] / [`session_subscription`] kept in a [`Keyed`] under
//! their stable id, one [`app_events`] subscription ([`UiEvent::Resync`]
//! means refetch), [`Session::startup_snapshot`], and [`dispatch`] for
//! view-model effects (the Library runs through [`LibraryEffects`], the
//! profile editor through [`ProfileEditorEffects`]), the profile autosave
//! and lifecycle ports ([`ProfileAutosavePort`], [`ProfileActionsPort`]), and
//! [`AppCoverArt`], the cover-art loader `media::CoverArt` runs on. Every
//! subscription is event-driven: no tick or interval.

mod activation;
mod appearance;
pub(crate) mod bench;
mod call;
pub(crate) mod clipboard;
mod collection_defaults;
mod collection_import;
mod collections;
pub mod community;
mod controller_session;
mod cover_art;
mod crash;
mod dialogs;
mod discovery;
mod effects;
mod events;
mod file_chooser;
#[cfg(feature = "test-support")]
// Test harness: builds fixture stores and drives the app from test threads, never a UI thread.
#[allow(clippy::disallowed_methods)]
pub(crate) mod fixture;
pub mod gamepad;
mod gpui_tokio;
mod health;
mod hero;
pub mod hero_mods;
mod hero_trainer;
pub mod host_tools;
mod install;
mod keyed;
mod last_used_profile;
mod launch;
mod launch_draft;
pub mod launch_options;
mod launcher_export;
pub mod layout_prefs;
mod library;
mod nags;
mod onboarding;
mod pane_prefs;
mod portal_parent;
mod portals;
mod prefix_deps;
mod profile_actions;
mod profile_autosave;
mod profile_editor;
mod profile_exchange;
pub(crate) mod profile_history;
mod profile_write;
mod proton_manager;
mod relaunch;
mod renderer_breaker;
mod renderer_policy;
pub mod runtime;
pub(crate) mod runtime_services;
mod session;
mod settings;
mod signals;
pub mod stall;
pub mod startup;
mod startup_report;
mod streams;
mod theme_prefs;
mod ui_flush;
mod version;

pub(crate) use crosshook_app::instance_lock::APP_ID;

pub use activation::install as install_activation;
pub use appearance::follow_system_appearance;
pub use call::{call, stream, EventSource, LocalFuture};
pub use collections::{AppCollections, CollectionsPort};
pub use controller_session::ControllerSession;
pub use cover_art::AppCoverArt;
pub use crash::{acknowledge_crash, export_diagnostics, install_crash_reporting, ExportedBundle};
pub(crate) use crosshook_core::settings::PALETTE_RECENT_MAX;
pub use dialogs::{external_links, file_dialogs, PickedFile};
pub use discovery::{
    discovery_host, AppDiscovery, DiscoveryEffects, DiscoveryPort, DiscoverySettings,
};
pub use effects::{dispatch, dispatch_observed, EffectRunner};
pub use events::{app_events, ui_event, AppEvents, UiEvent};
#[cfg(feature = "test-support")]
pub use file_chooser::UnavailableChooser;
pub use file_chooser::{FileChooser, PortalFileChooser, CHOOSER_UNAVAILABLE};
pub use health::{health_host, health_intent, AppHealth, HealthEffects, HealthPort};
pub use hero::{hero_host, hero_intents, AppHero, HeroEffects, HeroPort};
pub(crate) use hero::{LaunchRow, RecentLaunches};
pub use hero_trainer::{
    apply_trainer_draft, trainer_draft_of, trainer_draft_revision, trainer_loaded_revision,
    trainer_test_load, AppTrainer, TrainerLoad, TrainerPort, TrainerSaveJob, TrainerSaveOutcome,
};
#[cfg(feature = "test-support")]
pub(crate) use install::seeded_review_editor;
pub use install::{
    apply_review_draft, install_host, review_base, review_editor_factory, review_with_edits,
    AppInstall, AppInstallReview, AppLutris, GeneratedProfile, InstallPort, InstallReviewPort,
    InstalledGame, InstallerFeed, InstallerUpdate, LutrisImportFeed, LutrisImportPort,
    LutrisImportUpdate, PreparedLutris, ReviewEditorFactory, ReviewProfile, RunExecutablePort,
    RunFeed, RunUpdate, StartedInstaller, StartedLutrisImport, StartedRun, StartedUpdater,
    UpdatePort, UpdaterFeed, UpdaterUpdate,
};
pub use keyed::Keyed;
pub use launch::{
    install_refusal, launch_host, AppLaunch, DepGatePort, DryRun, InstallFeed, InstallRefusal,
    InstallUpdate, LaunchPort, LaunchTarget, SessionFeed, StartedLaunch,
};
pub use launch_options::{
    apply_command_args, apply_env_vars, command_args_revision, enabled_option_ids,
    environment_revision, gamescope_revision, mangohud_revision, optimizations_revision,
    restore_missing_env, AppLaunchOptions, AppProtonDb, CommandArgsLoad, CommandArgsSaveJob,
    CommandArgsSaveOutcome, EnvironmentLoad, EnvironmentSaveJob, EnvironmentSaveOutcome,
    GamescopeLoad, GamescopeSaveJob, GamescopeSaveOutcome, LaunchOptionsPort, MangoHudLoad,
    MangoHudSaveJob, MangoHudSaveOutcome, OptimizationPresetAction, OptimizationsLoad,
    OptimizationsSaveJob, OptimizationsSaveOutcome, ProtonDbPort, RecordLoad, RecordSaveJob,
    RecordSaveOutcome, SteamPreviewRequest,
};
#[cfg(any(test, feature = "test-support"))]
pub use launch_options::{
    command_args_test_load, environment_test_load, gamescope_test_load, mangohud_test_load,
    optimizations_test_load,
};
pub use launcher_export::AppLauncherExport;
pub use layout_prefs::{layout_limits, LayoutWriter, WindowSize};
pub use library::{
    library_host, library_intents, AppLibrary, AppSteamImport, LibraryEffects, LibraryPort,
    SteamImportPort,
};
pub use nags::{nag_intent, AppNags, NagsEffects, NagsPort};
pub use onboarding::{onboarding_host, AppOnboarding, OnboardingEffects, OnboardingPort};
pub use pane_prefs::{PaneState, PaneWriter};
pub use prefix_deps::{PrefixActivityFeed, PrefixDepsPort, TOOL_INSTALL_COMMAND};
pub use profile_actions::{
    validate_profile_name, AppProfileActions, ProfileActionsPort, INVALID_NAME,
};
pub use profile_autosave::{
    changed_fields, draft_revision, loaded_revision, AppProfileAutosave, ProfileAutosavePort,
    ProfileChanges, SaveJob, SaveOutcome,
};
#[cfg(feature = "test-support")]
pub use profile_editor::ProfileEditorTestProfile;
pub use profile_editor::{
    trainer_gamescope_display, AppProfileEditor, ProfileBase, ProfileEditorArtHost,
    ProfileEditorEffects, ProfileEditorIntent, ProfileEditorModel, ProfileEditorPort,
    ProfileEditorRuntime,
};
pub use profile_exchange::{AppProfileExchange, ProfileExchangePort};
pub use proton_manager::{
    progress_subscription, proton_manager_host, AppProtonManager, ProgressFeed, ProgressFeeds,
    ProtonDefaults, ProtonManagerEffects, ProtonManagerPort, ProtonVersionsEffects,
};
pub(crate) use startup_report::{MigrationCounts, StartupNotices};
pub use startup_report::{OnboardingPrompt, StartupJob, StartupPhase, StartupSnapshot};
pub use streams::{
    job_subscription, session_subscription, InjectionSeverity, JobOutcome, JobStream, JobUpdate,
    LogUpdate, SessionStream, SessionUpdate,
};

pub(crate) use relaunch::after_egl_startup_panic;
pub use relaunch::{after_window_failure, exit_without_display};
pub use renderer_breaker::{arm_crash_simulation, arm_health_timer, remember_renderer_notice};
pub use session::Session;
pub use settings::{restart_app, settings_host, AppSettings, SettingsEffects, SettingsPort};
#[cfg(all(test, feature = "test-support"))]
pub(crate) use signals::run_termination_flushes;
pub use signals::{flush_on_termination, quit_on_termination};
pub use startup::{
    activate_running_instance, start, StartError, StartOptions, Started, BOOTSTRAP_DONE_MARK,
    PLATFORM_DONE_MARK,
};
pub use version::{AppVersion, VersionEffects, VersionPort};

/// Trace mark recorded as gpui's event loop starts (ordering test).
pub const EVENT_LOOP_MARK: &str = "ui:event_loop:begin";

/// Records [`EVENT_LOOP_MARK`]; the first call inside `Application::run`.
pub fn mark_event_loop_begin() {
    crosshook_core::platform::trace::mark(EVENT_LOOP_MARK);
}

#[cfg(test)]
mod stream_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod toml_parity;
