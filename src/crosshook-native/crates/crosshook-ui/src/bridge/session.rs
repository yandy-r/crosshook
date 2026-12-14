//! Cheap handle to the bootstrapped app for gpui callbacks.

use std::future::Future;
use std::sync::{Arc, Mutex, OnceLock};

use crosshook_app::bootstrap::BootstrappedApp;
use crosshook_app::jobs::JobId;
use crosshook_app::App;
use crosshook_view_model::{settings::ControllerChoice, ServiceError};

use super::controller_session::{self, ControllerSession};
use super::last_used_profile::LastUsedProfileWriter;
use super::layout_prefs::{LayoutWriter, WindowSize};
use super::pane_prefs::{PaneState, PaneWriter};
use super::renderer_policy::StartupUi;
use super::runtime;
use super::streams::JobStream;
use super::theme_prefs::{resolve_contrast, resolve_reduced_motion, PortalAppearance};
use crosshook_core::settings::{HighContrastPreference, ReducedMotionPreference};
use crosshook_widgets::theme::{Density, ThemeOptions};

/// Display preferences as currently chosen (startup values, then live
/// Settings edits). The portal listener and the Settings page resolve
/// the theme from this one state, so an OS appearance event can never
/// undo a live edit, and `auto` always follows the latest portal value.
#[derive(Debug, Clone, Copy)]
pub struct LivePrefs {
    /// High-contrast preference (raw, unresolved).
    pub contrast: HighContrastPreference,
    /// Reduced-motion preference (raw, unresolved).
    pub motion: ReducedMotionPreference,
    /// Spacing density.
    pub density: Density,
    /// UI scale factor.
    pub scale: f32,
    /// Resolved controller mode once Settings changes it; `None` keeps
    /// the startup resolution.
    pub controller: Option<ControllerChoice>,
}

use crate::platform::renderer::RendererPlan;
use crate::shell::LayoutPrefs;

/// What gpui callbacks may reach: the bootstrapped app, the renderer plan,
/// the startup display preferences, and the background settings writers. Every app call goes
/// through tokio, never the foreground thread.
#[derive(Clone)]
pub struct Session {
    app: BootstrappedApp,
    handle: tokio::runtime::Handle,
    plan: Arc<RendererPlan>,
    ui: StartupUi,
    layout_writer: LayoutWriter,
    pane_writer: PaneWriter,
    last_used_profile: LastUsedProfileWriter,
    /// The controller resolution, fixed by [`Session::resolve_controller`].
    controller: Arc<OnceLock<ControllerSession>>,
    /// Live display preferences (Settings edits land here).
    live: Arc<Mutex<LivePrefs>>,
    /// Latest portal appearance the listener reported.
    portal: Arc<Mutex<PortalAppearance>>,
    #[cfg(feature = "test-support")]
    wait_for_worker: bool,
}

impl Session {
    pub(super) fn new(
        app: BootstrappedApp,
        handle: tokio::runtime::Handle,
        plan: Arc<RendererPlan>,
        mut ui: StartupUi,
    ) -> Self {
        let layout_writer = LayoutWriter::spawn(app.services().settings.clone(), &handle);
        let last_used_profile =
            LastUsedProfileWriter::spawn(app.services().settings.clone(), &handle);
        let pane_writer = PaneWriter::spawn(
            app.services().settings.clone(),
            &handle,
            std::mem::take(&mut ui.panes),
        );
        let live = LivePrefs {
            contrast: ui.high_contrast,
            motion: ui.reduced_motion,
            density: ui.theme.density,
            scale: ui.theme.ui_scale,
            controller: None,
        };
        Self {
            app,
            handle,
            plan,
            ui,
            layout_writer,
            pane_writer,
            last_used_profile,
            controller: Arc::default(),
            live: Arc::new(Mutex::new(live)),
            portal: Arc::new(Mutex::new(PortalAppearance::default())),
            #[cfg(feature = "test-support")]
            wait_for_worker: false,
        }
    }

    /// Records live Settings choices (contrast/motion/density/scale and
    /// the resolved controller mode) for the portal listener.
    pub fn update_live(
        &self,
        contrast: HighContrastPreference,
        motion: ReducedMotionPreference,
        density: Density,
        scale: f32,
        controller: ControllerChoice,
    ) {
        *self
            .live
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = LivePrefs {
            contrast,
            motion,
            density,
            scale,
            controller: Some(controller),
        };
    }

    /// The current live preferences.
    pub fn live_prefs(&self) -> LivePrefs {
        *self
            .live
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Stores the portal appearance the listener just reported.
    pub fn store_portal(&self, portal: PortalAppearance) {
        *self
            .portal
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = portal;
    }

    /// The latest portal appearance (`default` until the listener runs).
    pub fn current_portal(&self) -> PortalAppearance {
        *self
            .portal
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Theme options from the live preferences and the latest portal
    /// appearance: the one resolution Settings edits and OS events share.
    pub fn theme_options_live(&self, cx: &gpui::App) -> ThemeOptions {
        let live = self.live_prefs();
        let portal = self.current_portal();
        ThemeOptions {
            contrast: resolve_contrast(live.contrast, portal.high_contrast),
            reduced_motion: resolve_reduced_motion(live.motion, portal.reduced_motion),
            controller_mode: self
                .resolve_live_controller(live, crate::input::gamepad::auto_engaged(cx)),
            density: live.density,
            ui_scale: live.scale,
        }
    }

    /// The theme options before the portal's initial appearance arrives.
    pub fn theme_options(&self) -> ThemeOptions {
        self.theme_options_with_portal(PortalAppearance::default())
    }

    /// The startup options with the persisted `auto` contrast and motion choices resolved
    /// against the OS; explicit choices are unaffected.
    pub fn theme_options_with_portal(&self, portal: PortalAppearance) -> ThemeOptions {
        let live = self.live_prefs();
        ThemeOptions {
            contrast: resolve_contrast(live.contrast, portal.high_contrast),
            reduced_motion: resolve_reduced_motion(live.motion, portal.reduced_motion),
            controller_mode: self.resolve_live_controller(live, false),
            density: live.density,
            ui_scale: live.scale,
        }
    }

    /// Fixes the session's controller mode and pad layout against the primary display's
    /// logical size (`None` when unknown), which only the Deck fallback reads. The first call
    /// wins; call it once the event loop runs, before the theme is installed.
    pub fn resolve_controller(&self, display_size: Option<(u32, u32)>) -> ControllerSession {
        *self.controller.get_or_init(|| {
            let session = controller_session::resolve(self.ui.controller, display_size);
            tracing::info!(
                controller_mode = session.enabled,
                steam_deck = session.steam_deck,
                ?display_size,
                "controller session resolved"
            );
            session
        })
    }

    /// The session's controller mode and pad layout: the resolved value, or Phase A's
    /// (no display known) before [`Session::resolve_controller`] runs.
    pub fn controller(&self) -> ControllerSession {
        self.controller
            .get()
            .copied()
            .unwrap_or_else(|| controller_session::resolve(self.ui.controller, None))
    }

    pub(crate) fn controller_choice(&self) -> ControllerChoice {
        use crosshook_core::settings::ControllerMode;
        match self.ui.controller.preference {
            ControllerMode::Auto => ControllerChoice::Auto,
            ControllerMode::On => ControllerChoice::On,
            ControllerMode::Off => ControllerChoice::Off,
        }
    }

    fn resolve_live_controller(&self, live: LivePrefs, engaged: bool) -> bool {
        match live.controller.unwrap_or_else(|| self.controller_choice()) {
            ControllerChoice::Auto => engaged,
            ControllerChoice::On => true,
            ControllerChoice::Off => false,
        }
    }

    /// The shell layout `settings.toml` held at startup.
    pub fn layout_prefs(&self) -> LayoutPrefs {
        self.ui.layout
    }

    /// The main window's size `settings.toml` held at startup; `None` uses the default.
    pub fn saved_window_size(&self) -> Option<WindowSize> {
        self.ui.window_size
    }

    /// Known command IDs in most-recent-first order.
    pub(crate) fn palette_recent(&self) -> Vec<String> {
        self.ui.palette_recent.clone()
    }

    /// Persists shell layout changes (coalesced, off the UI thread).
    pub fn layout_writer(&self) -> &LayoutWriter {
        &self.layout_writer
    }

    /// A resizable pane's newest saved size this session (`[ui.panes.<pane_id>]` at startup,
    /// then every [`PaneWriter::save`]); `None` uses the split's default.
    pub fn pane_prefs(&self, pane_id: &str) -> Option<PaneState> {
        self.pane_writer.get(pane_id)
    }

    /// Persists committed pane changes (coalesced, off the UI thread).
    pub fn pane_writer(&self) -> &PaneWriter {
        &self.pane_writer
    }

    pub(super) fn last_used_profile(&self) -> &LastUsedProfileWriter {
        &self.last_used_profile
    }

    /// The renderer Phase A selected.
    pub fn plan(&self) -> &RendererPlan {
        &self.plan
    }

    /// Whether neither single-instance guard protects this process (the
    /// startup report's `degraded.instance_unguarded`, fixed at bootstrap):
    /// the shell shows its warning while this is true (YAN-1939).
    pub fn instance_unguarded(&self) -> bool {
        self.app.instance().is_unguarded()
    }

    /// Hands the shared runtime to gpui (`gpui_tokio`). Call once inside
    /// `Application::run`.
    pub fn attach(&self, cx: &mut gpui::App) {
        super::gpui_tokio::init_from_handle(cx, self.handle.clone());
    }

    pub(super) fn app(&self) -> &BootstrappedApp {
        &self.app
    }

    pub(super) fn handle(&self) -> &tokio::runtime::Handle {
        &self.handle
    }

    /// Deliver fixture results without passing a GPUI scheduler waker to Tokio.
    /// Use only in headless tests with the deterministic scheduler.
    #[cfg(feature = "test-support")]
    pub fn with_synchronous_worker_results(mut self) -> Self {
        self.wait_for_worker = true;
        self
    }

    /// Runs `work` on the app runtime (`App::spawn`), after
    /// [`runtime::assert_off_ui_thread`], and returns a future that resolves
    /// to its output; await it from [`super::call`]. Build `work` as an
    /// `async` block so no app or core call runs before it is spawned. App
    /// shutdown resolves it to a `Cancelled` error.
    pub(super) fn run<T: Send + 'static>(
        &self,
        work: impl Future<Output = T> + Send + 'static,
    ) -> impl Future<Output = Result<T, ServiceError>> + 'static {
        let result = run_on(&self.app, work);
        #[cfg(feature = "test-support")]
        let result = {
            let runtime = self.wait_for_worker.then(|| self.handle.clone());
            async move {
                if let Some(runtime) = runtime {
                    // Pollster owns the waker. App work still runs on the fixture's Tokio runtime.
                    let _runtime = runtime.enter();
                    gpui::block_on(async {
                        tokio::time::timeout(std::time::Duration::from_secs(5), result)
                            .await
                            .expect("fixture worker did not return within 5 seconds")
                    })
                } else {
                    result.await
                }
            }
        };
        result
    }

    /// Re-attaches to a job by id: live events from now on, or the retained
    /// `Finished` once when it already ended. `NotFound` once it was reaped.
    pub fn job_stream(
        &self,
        job_id: String,
    ) -> impl Future<Output = Result<JobStream, ServiceError>> + 'static {
        let app = self.app.clone();
        let subscribed = self.run(async move { app.jobs().subscribe(&JobId::from_string(job_id)) });
        async move { Ok(JobStream::from(subscribed.await??)) }
    }
}

/// [`Session::run`] for a bare app handle (ports that tests build from a
/// fixture app without a full session).
pub(super) fn run_on<T: Send + 'static>(
    app: &BootstrappedApp,
    work: impl Future<Output = T> + Send + 'static,
) -> impl Future<Output = Result<T, ServiceError>> + 'static {
    let spawned = app.spawn(async move {
        runtime::assert_off_ui_thread();
        work.await
    });
    async move { spawned.await.map_err(ServiceError::from) }
}

/// Bounded app shutdown; must run on a tokio worker.
pub(super) async fn shutdown_app(app: &BootstrappedApp) -> bool {
    runtime::assert_off_ui_thread();
    app.instance().release_bus_name().await;
    let finished = app.shutdown(App::DEFAULT_SHUTDOWN_TIMEOUT).await;
    if !finished {
        tracing::warn!("some jobs were still running when the shutdown wait ended");
    }
    finished
}
