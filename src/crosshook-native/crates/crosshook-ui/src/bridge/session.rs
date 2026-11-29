//! Cheap handle to the bootstrapped app for gpui callbacks.

use std::sync::Arc;

use crosshook_app::bootstrap::BootstrappedApp;
use crosshook_app::App;

use super::runtime;
use crate::platform::renderer::RendererPlan;

/// What gpui callbacks may reach: the bootstrapped app and the renderer
/// plan. Every app call goes through tokio, never the foreground thread.
#[derive(Clone)]
pub struct Session {
    app: BootstrappedApp,
    handle: tokio::runtime::Handle,
    plan: Arc<RendererPlan>,
}

impl Session {
    pub(super) fn new(
        app: BootstrappedApp,
        handle: tokio::runtime::Handle,
        plan: Arc<RendererPlan>,
    ) -> Self {
        Self { app, handle, plan }
    }

    /// The renderer Phase A selected.
    pub fn plan(&self) -> &RendererPlan {
        &self.plan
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
