//! Cheap handle to the bootstrapped app for gpui callbacks.

use std::future::Future;
use std::sync::{Arc, OnceLock};

use crosshook_app::bootstrap::BootstrappedApp;
use crosshook_app::jobs::JobId;
use crosshook_app::App;
use crosshook_view_model::ServiceError;

use super::controller_session::{self, ControllerSession};
use super::layout_prefs::LayoutWriter;
use super::pane_prefs::{PaneState, PaneWriter};
use super::renderer_policy::StartupUi;
use super::runtime;
use super::streams::JobStream;
use super::theme_prefs::{resolve_contrast, resolve_reduced_motion, PortalAppearance};
use crosshook_widgets::theme::ThemeOptions;

use crate::platform::renderer::RendererPlan;
use crate::shell::LayoutPrefs;

/// What gpui callbacks may reach: the bootstrapped app, the renderer plan,
/// the startup display preferences, the layout writer and the pane writer. Every app call goes
/// through tokio, never the foreground thread.
#[derive(Clone)]
pub struct Session {
    app: BootstrappedApp,
    handle: tokio::runtime::Handle,
    plan: Arc<RendererPlan>,
    ui: StartupUi,
    layout_writer: LayoutWriter,
    pane_writer: PaneWriter,
    /// The controller resolution, fixed by [`Session::resolve_controller`].
    controller: Arc<OnceLock<ControllerSession>>,
}

impl Session {
    pub(super) fn new(
        app: BootstrappedApp,
        handle: tokio::runtime::Handle,
        plan: Arc<RendererPlan>,
        mut ui: StartupUi,
    ) -> Self {
        let layout_writer = LayoutWriter::spawn(app.services().settings.clone(), &handle);
        let pane_writer = PaneWriter::spawn(
            app.services().settings.clone(),
            &handle,
            std::mem::take(&mut ui.panes),
        );
        Self {
            app,
            handle,
            plan,
            ui,
            layout_writer,
            pane_writer,
            controller: Arc::default(),
        }
    }

    /// The theme options before the portal's initial appearance arrives.
    pub fn theme_options(&self) -> ThemeOptions {
        self.theme_options_with_portal(PortalAppearance::default())
    }

    /// The startup options with the persisted `auto` contrast and motion choices resolved
    /// against the OS; explicit choices are unaffected.
    pub fn theme_options_with_portal(&self, portal: PortalAppearance) -> ThemeOptions {
        ThemeOptions {
            contrast: resolve_contrast(self.ui.high_contrast, portal.high_contrast),
            reduced_motion: resolve_reduced_motion(self.ui.reduced_motion, portal.reduced_motion),
            controller_mode: self.controller().enabled,
            ..self.ui.theme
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

    /// The shell layout `settings.toml` held at startup.
    pub fn layout_prefs(&self) -> LayoutPrefs {
        self.ui.layout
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

    /// Runs `work` on the app runtime (`App::spawn`), after
    /// [`runtime::assert_off_ui_thread`], and returns a future that resolves
    /// to its output; await it from [`super::call`]. Build `work` as an
    /// `async` block so no app or core call runs before it is spawned. App
    /// shutdown resolves it to a `Cancelled` error.
    pub(super) fn run<T: Send + 'static>(
        &self,
        work: impl Future<Output = T> + Send + 'static,
    ) -> impl Future<Output = Result<T, ServiceError>> + 'static {
        run_on(&self.app, work)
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
