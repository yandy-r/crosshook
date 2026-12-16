//! GameMode portal registration for launches.

use std::future::Future;
use std::pin::Pin;

use crosshook_core::launch::{should_register_gamemode_portal, LaunchRequest};
use crosshook_core::platform::portals::gamemode::{self as gamemode_portal, GameModeRegistration};

/// Future returned by [`PortalRegistrar::register`].
pub(crate) type RegistrationFuture<'a> =
    Pin<Box<dyn Future<Output = Option<GameModeRegistration>> + Send + 'a>>;

/// Registers a launch with the GameMode portal (test seam).
///
/// The launch service calls it only after the child process has spawned, so
/// a start that fails earlier never leaves a registration behind.
pub(crate) trait PortalRegistrar: Send + Sync + 'static {
    /// Returns the registration, or `None` when none was made.
    fn register<'a>(
        &'a self,
        request: &'a LaunchRequest,
        effective_method: &'static str,
    ) -> RegistrationFuture<'a>;
}

/// Production registrar: [`try_register_gamemode_portal_for_launch`].
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct GameModePortal;

impl PortalRegistrar for GameModePortal {
    fn register<'a>(
        &'a self,
        request: &'a LaunchRequest,
        effective_method: &'static str,
    ) -> RegistrationFuture<'a> {
        Box::pin(try_register_gamemode_portal_for_launch(
            request,
            effective_method,
        ))
    }
}

/// Attempts to register CrossHook's own sandbox-side PID with the GameMode
/// portal, if the request and environment warrant it.
///
/// `effective_method` is the method under which the child process will
/// actually run. For direct Proton game launches this equals
/// `request.resolved_method()`; for Steam trainer launches it is
/// `METHOD_PROTON_RUN` because the trainer runs through Proton directly.
async fn try_register_gamemode_portal_for_launch(
    request: &LaunchRequest,
    effective_method: &str,
) -> Option<GameModeRegistration> {
    if !should_register_gamemode_portal(request, effective_method) {
        return None;
    }

    match gamemode_portal::probe_and_register_via_portal().await {
        Ok(Some(guard)) => {
            tracing::info!(
                registered_pid = guard.registered_pid(),
                "gamemode portal registration: backend=Portal"
            );
            Some(guard)
        }
        Ok(None) => {
            tracing::info!(
                "gamemode portal registration skipped: org.freedesktop.portal.GameMode not reachable"
            );
            None
        }
        Err(error) => {
            tracing::warn!(%error, "gamemode portal: RegisterGame failed; falling back to host gamemoderun wrapper only");
            None
        }
    }
}
