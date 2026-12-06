//! `org.freedesktop.portal.Background.RequestBackground` integration.
//!
//! See `docs/architecture/adr-0002-flatpak-portal-contracts.md` § Background
//! portal contract for the full contract.
//!
//! **Scope**: this module keeps **CrossHook's own** sandbox process (and the
//! sandbox-side `gamescope_watchdog` Tokio task that supervises host
//! gameplay) alive when the Tauri window is minimized. Host games are not
//! sandbox processes — they are not passed to this API.
//!
//! Native (non-Flatpak) builds call this module only through
//! [`background_supported`], which returns `false` immediately and performs
//! zero D-Bus traffic.

use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

use futures_util::StreamExt as _;
use zbus::{OwnedObjectPath, OwnedVariant, Variant};

use crate::platform::is_flatpak;

/// D-Bus destination for xdg-desktop-portal.
const PORTAL_DESKTOP_BUS: &str = "org.freedesktop.portal.Desktop";
/// Object path for the portal.
const PORTAL_DESKTOP_PATH: &str = "/org/freedesktop/portal/desktop";
/// Background portal interface name.
const PORTAL_BACKGROUND_INTERFACE: &str = "org.freedesktop.portal.Background";
/// D-Bus interface name for an in-flight portal request handle.
const PORTAL_REQUEST_INTERFACE: &str = "org.freedesktop.portal.Request";

/// How long to wait for the `Response` signal before treating the request as
/// denied. 60 s matches typical portal timeout documentation; the user dialog
/// is modal so a minute is generous.
const PORTAL_RESPONSE_TIMEOUT: Duration = Duration::from_secs(60);

// ---------------------------------------------------------------------------
// One-call-per-process debounce (ADR-0002 § Background portal contract)
// ---------------------------------------------------------------------------
//
// State machine for REQUEST_STATE:
//
//   IDLE ──(attempt)──► IN_FLIGHT ──(success)──► SUCCEEDED
//                            │
//                            └──(failure)──► IDLE    (one retry allowed)
//
// A second call after SUCCEEDED returns `BackgroundError::AlreadyRequested`.
// A failure leaves the state IDLE so the caller (or the one retry the ADR
// permits) can try again. Concurrent calls are sequenced by the compare-exchange:
// only one reaches IN_FLIGHT; the other sees IN_FLIGHT and is rejected.
const STATE_IDLE: u8 = 0;
const STATE_IN_FLIGHT: u8 = 1;
const STATE_SUCCEEDED: u8 = 2;

static REQUEST_STATE: AtomicU8 = AtomicU8::new(STATE_IDLE);

/// Returns `true` iff CrossHook is running under Flatpak and should attempt
/// a Background portal request. On native builds this is `false` and
/// callers must not call [`request_background`].
pub fn background_supported() -> bool {
    is_flatpak()
}

/// Requests `org.freedesktop.portal.Background.RequestBackground` to keep
/// CrossHook running (with its window possibly minimized) so the
/// sandbox-side watchdog can continue supervising host games.
///
/// `reason` is the user-facing string the portal may surface (e.g. GNOME
/// Shell's "Background Apps" list).
/// `autostart` is passed through — CrossHook always passes `false`.
///
/// Awaits the `Response` signal on the returned `org.freedesktop.portal.Request`
/// object path before returning, so the caller receives a confirmed grant (or
/// a concrete denial) rather than an optimistic object path.
///
/// # One-call-per-process contract
///
/// This function **must be called at most once per successful grant** per
/// process lifetime (ADR-0002 § Background portal contract). A second call
/// after a successful grant returns [`BackgroundError::AlreadyRequested`].
/// A failed attempt leaves the guard idle so a single retry is permitted,
/// matching the ADR's "retried at most once after initial failure" note.
/// Concurrent calls are serialised by an atomic guard: only one proceeds to
/// IN_FLIGHT; the other is rejected with [`BackgroundError::AlreadyRequested`].
///
/// # Errors
///
/// - [`BackgroundError::NotSandboxed`] — native build; caller should skip.
/// - [`BackgroundError::AlreadyRequested`] — a successful grant already exists
///   for this process, or another call is already in-flight.
/// - [`BackgroundError::PortalDenied`] — portal returned a non-success
///   response (user declined, policy denied, etc.), or the `Response` signal
///   did not arrive within [`PORTAL_RESPONSE_TIMEOUT`]. Caller should degrade
///   gracefully (capability becomes `Degraded`; watchdog still runs).
/// - [`BackgroundError::DBusProtocol`] — transport-level failure.
pub async fn request_background(
    reason: &str,
    autostart: bool,
) -> Result<BackgroundGrant, BackgroundError> {
    if !background_supported() {
        return Err(BackgroundError::NotSandboxed);
    }

    // Enforce the one-call-per-successful-grant contract. See the state
    // machine in the module-level comment above REQUEST_STATE.
    if REQUEST_STATE
        .compare_exchange(
            STATE_IDLE,
            STATE_IN_FLIGHT,
            Ordering::AcqRel,
            Ordering::Acquire,
        )
        .is_err()
    {
        // State is either IN_FLIGHT (concurrent call) or SUCCEEDED (grant
        // already confirmed). Both cases are rejected.
        return Err(BackgroundError::AlreadyRequested);
    }

    // Run the actual D-Bus exchange in an inner block so we can uniformly
    // reset the state to IDLE on any failure path (the `?` operator would
    // otherwise short-circuit past the state reset).
    let result = request_background_inner(reason, autostart).await;

    match &result {
        Ok(_) => {
            REQUEST_STATE.store(STATE_SUCCEEDED, Ordering::Release);
        }
        Err(_) => {
            // Reset to IDLE so the caller can retry once, matching the ADR's
            // "retried at most once after initial failure" note.
            REQUEST_STATE.store(STATE_IDLE, Ordering::Release);
        }
    }

    result
}

/// Inner implementation of `request_background`. Called only when the debounce
/// gate has transitioned state to IN_FLIGHT. Uses `?` freely; the caller
/// resets state on error.
async fn request_background_inner(
    reason: &str,
    autostart: bool,
) -> Result<BackgroundGrant, BackgroundError> {
    let connection = zbus::Connection::session().await?;
    request_background_on(&connection, PORTAL_DESKTOP_BUS, reason, autostart).await?;
    Ok(BackgroundGrant {
        _connection: connection,
    })
}

async fn request_background_on(
    connection: &zbus::Connection,
    portal_name: &str,
    reason: &str,
    autostart: bool,
) -> Result<(), BackgroundError> {
    let proxy = zbus::Proxy::new(
        connection,
        portal_name,
        PORTAL_DESKTOP_PATH,
        PORTAL_BACKGROUND_INTERFACE,
    )
    .await?;

    // RequestBackground(parent_window: &str, options: a{sv}) -> o
    // parent_window is "" because CrossHook's Tauri window is not yet
    // re-parentable via xdp-gtk/xdp-wayland handle at setup time; leaving
    // it blank is the documented default.
    let mut options: HashMap<&str, Variant<'_>> = HashMap::new();
    options.insert("reason", Variant::from(reason));
    options.insert("autostart", Variant::from(autostart));
    let token = format!("crosshook_background_{}", uuid::Uuid::new_v4().simple());
    options.insert("handle_token", Variant::from(token.as_str()));
    // Do not pass a commandline — the portal infers CrossHook's from its
    // .desktop entry. Do not request dbus-activatable (false default).

    // Subscribe to the predicted request path before calling the portal. A
    // stored grant can produce a Response before the method reply arrives.
    let sender = connection
        .unique_name()
        .ok_or_else(|| zbus::Error::Failure("session bus did not assign a unique name".into()))?;
    let sender_segment = sender.as_str().trim_start_matches(':').replace('.', "_");
    let expected_path = format!("{PORTAL_DESKTOP_PATH}/request/{sender_segment}/{token}");
    let mut stream = background_responses(connection, portal_name, &expected_path).await?;
    let request_path: OwnedObjectPath = proxy.call("RequestBackground", &("", &options)).await?;
    // Older portals can ignore handle_token. Follow the returned handle.
    if request_path.as_str() != expected_path {
        stream = background_responses(connection, portal_name, request_path.as_str()).await?;
    }

    tracing::debug!(
        reason,
        autostart,
        request_path = %request_path.as_str(),
        "background portal: RequestBackground submitted; awaiting Response signal"
    );

    // Await the Response signal with a bounded timeout.
    // On timeout we treat the request as denied — the user dismissed the
    // dialog without answering, or the portal is unresponsive.
    let msg = tokio::time::timeout(PORTAL_RESPONSE_TIMEOUT, stream.next())
        .await
        // timeout elapsed → treat as denied
        .map_err(|_| BackgroundError::PortalDenied)?
        // stream closed without a message → portal gone
        .ok_or(BackgroundError::PortalDenied)?;

    let (code, results): (u32, HashMap<String, OwnedVariant>) = msg.body().deserialize()?;
    parse_response_payload(code, &results)?;

    tracing::info!(
        reason,
        autostart,
        "background portal: grant confirmed; watchdog protection active"
    );

    Ok(())
}

async fn background_responses(
    connection: &zbus::Connection,
    portal_name: &str,
    path: &str,
) -> Result<zbus::proxy::SignalStream<'static>, zbus::Error> {
    zbus::Proxy::new(connection, portal_name, path, PORTAL_REQUEST_INTERFACE)
        .await?
        .receive_signal("Response")
        .await
}

/// RAII handle to an outstanding `RequestBackground` grant. Dropping the
/// value closes the underlying `zbus::Connection`; the portal retains the
/// session-scoped grant until the sandbox process exits or the user
/// revokes it via their desktop environment.
#[derive(Debug)]
pub struct BackgroundGrant {
    _connection: zbus::Connection,
}

/// Errors from Background portal interactions.
#[derive(Debug)]
pub enum BackgroundError {
    /// The process is not running under Flatpak. Caller should skip.
    NotSandboxed,
    /// `request_background` was called after a successful grant already exists
    /// for this process lifetime. The Background portal contract (ADR-0002)
    /// allows at most one successful request per process.
    AlreadyRequested,
    /// The portal returned a "denied" response (user declined or policy
    /// blocks background apps), or the `Response` signal did not arrive
    /// within the timeout.
    PortalDenied,
    /// Transport-level D-Bus failure.
    DBusProtocol(zbus::Error),
}

impl fmt::Display for BackgroundError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotSandboxed => {
                f.write_str("not running under Flatpak; RequestBackground is a no-op")
            }
            Self::AlreadyRequested => f.write_str(
                "RequestBackground already succeeded for this process; \
                 must not be called again",
            ),
            Self::PortalDenied => f.write_str("xdg-desktop-portal denied the background request"),
            Self::DBusProtocol(inner) => write!(f, "D-Bus transport error: {inner}"),
        }
    }
}

impl std::error::Error for BackgroundError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::DBusProtocol(inner) => Some(inner),
            _ => None,
        }
    }
}

impl From<zbus::Error> for BackgroundError {
    fn from(value: zbus::Error) -> Self {
        Self::DBusProtocol(value)
    }
}

impl From<zbus::fdo::Error> for BackgroundError {
    fn from(value: zbus::fdo::Error) -> Self {
        Self::DBusProtocol(value.into())
    }
}

/// Parses the `Response` signal payload the portal emits after
/// `RequestBackground` completes. Extracted for unit-testability via
/// recorded fixtures — `zbus` does not synthesize the signal for us.
///
/// The portal response body is:
/// - `u` response code (0 = success, 1 = user cancelled, 2 = other error)
/// - `a{sv}` results dictionary (contains `background: b` and `autostart: b`)
///
/// Returns `Ok(())` on a success response, [`BackgroundError::PortalDenied`]
/// on cancel/other, and propagates parse failures as
/// [`BackgroundError::DBusProtocol`].
pub fn parse_response_payload(
    response_code: u32,
    results: &HashMap<String, OwnedVariant>,
) -> Result<(), BackgroundError> {
    if response_code != 0 {
        return Err(BackgroundError::PortalDenied);
    }
    // We only check the `background` flag here; downstream code consumes
    // the capability state from `background_supported()` + grant presence.
    if let Some(background_flag) = results.get("background") {
        if let Ok(granted) = bool::try_from(background_flag.clone()) {
            if !granted {
                return Err(BackgroundError::PortalDenied);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct ImmediatePortal;

    #[zbus::interface(name = "org.freedesktop.portal.Background")]
    impl ImmediatePortal {
        async fn request_background(
            &self,
            _parent: &str,
            options: HashMap<String, OwnedVariant>,
            #[zbus(header)] header: zbus::message::Header<'_>,
            #[zbus(connection)] connection: &zbus::Connection,
        ) -> OwnedObjectPath {
            let sender = header.sender().unwrap();
            let sender_segment = sender.as_str().trim_start_matches(':').replace('.', "_");
            let token = options
                .get("handle_token")
                .and_then(|token| String::try_from(token.clone()).ok())
                .unwrap_or_else(|| "t".to_owned());
            let path = OwnedObjectPath::try_from(format!(
                "/org/freedesktop/portal/desktop/request/{sender_segment}/{token}"
            ))
            .unwrap();
            let results = HashMap::from([("background", Variant::from(true))]);
            // Send the directed signal before returning the request handle.
            connection
                .emit_signal(
                    Some(sender.as_str()),
                    path.as_str(),
                    PORTAL_REQUEST_INTERFACE,
                    "Response",
                    &(0u32, results),
                )
                .await
                .unwrap();
            path
        }
    }

    /// Run under `dbus-run-session` when a test environment has no session bus.
    #[tokio::test]
    async fn receives_grant_emitted_before_request_reply() {
        let Ok(server) = zbus::Connection::session().await else {
            eprintln!("skip: no session bus");
            return;
        };
        server
            .object_server()
            .at(PORTAL_DESKTOP_PATH, ImmediatePortal)
            .await
            .unwrap();
        let client = zbus::Connection::session().await.unwrap();
        let portal = server.unique_name().unwrap().as_str();
        tokio::time::timeout(
            Duration::from_secs(2),
            request_background_on(&client, portal, "integration test", false),
        )
        .await
        .expect("the Background portal replied before returning the handle")
        .expect("Background grant should succeed");
    }

    #[test]
    fn background_supported_matches_is_flatpak() {
        assert_eq!(background_supported(), is_flatpak());
    }

    #[tokio::test]
    async fn request_background_on_native_returns_not_sandboxed() {
        if is_flatpak() {
            // CI runs native; this branch is a placeholder for hypothetical
            // Flatpak test runners. We only assert when native.
            return;
        }
        let err = request_background("test", false)
            .await
            .expect_err("native build must refuse RequestBackground before touching D-Bus");
        assert!(matches!(err, BackgroundError::NotSandboxed));
    }

    #[test]
    fn parse_response_payload_success_returns_ok() {
        let mut results: HashMap<String, OwnedVariant> = HashMap::new();
        results.insert(
            "background".to_string(),
            Variant::from(true).try_into().unwrap(),
        );
        results.insert(
            "autostart".to_string(),
            Variant::from(false).try_into().unwrap(),
        );
        parse_response_payload(0, &results).expect("success response must parse to Ok");
    }

    #[test]
    fn parse_response_payload_non_zero_code_is_denied() {
        let results: HashMap<String, OwnedVariant> = HashMap::new();
        let err =
            parse_response_payload(1, &results).expect_err("non-zero response code must be Denied");
        assert!(matches!(err, BackgroundError::PortalDenied));
    }

    #[test]
    fn parse_response_payload_background_false_is_denied() {
        let mut results: HashMap<String, OwnedVariant> = HashMap::new();
        results.insert(
            "background".to_string(),
            Variant::from(false).try_into().unwrap(),
        );
        let err = parse_response_payload(0, &results)
            .expect_err("background=false must be treated as Denied");
        assert!(matches!(err, BackgroundError::PortalDenied));
    }

    #[test]
    fn parse_response_payload_missing_background_key_is_ok() {
        // If the portal omits the `background` key but the response code
        // is 0 we accept the grant — the portal variant documented in
        // `01/01 desktop-portal` spec.
        let results: HashMap<String, OwnedVariant> = HashMap::new();
        parse_response_payload(0, &results)
            .expect("missing background key + code 0 must be accepted");
    }

    #[test]
    fn background_error_display_is_stable() {
        assert!(BackgroundError::NotSandboxed
            .to_string()
            .contains("not running under Flatpak"));
        assert!(BackgroundError::PortalDenied.to_string().contains("denied"));
        assert!(BackgroundError::AlreadyRequested
            .to_string()
            .contains("already succeeded"));
    }
}
