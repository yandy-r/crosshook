//! Nag board effects (YAN-904, M3-12): the readiness probe, the platform
//! facts, the persisted dismissals and the dismissal writes, over
//! `crosshook-app`'s onboarding and host-tools services.
//!
//! [`NagsEffects`] answers every `nags::Effect` through a [`NagsPort`];
//! [`AppNags`] is the production port, and tests inject their own. The
//! registry already treats a stale request id as dropped, so the runner
//! always answers, even a failed write (it comes back as
//! `nags::Intent::Dismissed(id, Err(..))` and the nag reappears).
//! [`nag_intent`] maps the app events the board reacts to.
//!
//! The pure mappings ([`readiness`], [`platform_facts`],
//! [`background_protection`]) are free functions, so they are unit-tested
//! without a probe. Catalog text is untrusted (a user override file): links
//! are kept only when they are `https://`, and a command only when it is a
//! single printable line (the rules of the onboarding wizard's `app.rs`).
//!
//! Order inside one probe: the readiness job first (it is the slow host
//! probe and the only place `unshare --net` is ever spawned), then the
//! platform facts, then the persisted dismissals. A settings or metadata
//! read that fails is logged and counted as empty; it never fails the load.

use std::collections::BTreeSet;
use std::rc::Rc;

use chrono::Local;
use crosshook_app::bootstrap::{BootstrappedApp, JobState};
use crosshook_app::services::background::BackgroundProtectionState;
use crosshook_app::services::onboarding::LegacyNag;
use crosshook_app::AppError;
use crosshook_core::launch::runtime_helpers::is_unshare_net_available;
use crosshook_core::onboarding::{
    HostToolCheckResult, ReadinessCheckResult, SteamDeckCaveats, UmuInstallGuidance,
};
use crosshook_core::platform::{is_flatpak, is_steam_deck};
use crosshook_core::profile::health::HealthIssueSeverity;
use crosshook_view_model::nags::{
    DeckCaveats, Effect, InstallGuidance, Intent, NagId, NagInputs, NagRegistry, PlatformFacts,
    PlatformLive, Readiness, ToolNag,
};
use crosshook_view_model::settings::runtime_services::BackgroundProtection;
use crosshook_view_model::ServiceError;

use super::call::LocalFuture;
use super::effects::EffectRunner;
use super::events::UiEvent;
use super::runtime_services::{format_time, protection};
use super::session::run_on;
use super::{Session, StartupJob};

/// The service calls the nag registry needs. Every future resolves off the
/// foreground thread's critical path (the production port runs the work on
/// the app runtime).
pub trait NagsPort: 'static {
    /// One readiness probe with the platform facts and the persisted
    /// dismissals (the `host-readiness` job).
    fn load(&self) -> LocalFuture<Result<NagInputs, ServiceError>>;
    /// The facts re-read between probes: the gamescope session flag and the
    /// background-protection state. No host command.
    fn platform(&self) -> LocalFuture<PlatformLive>;
    /// Persists one dismissal (settings and metadata).
    fn dismiss(&self, id: NagId) -> LocalFuture<Result<(), ServiceError>>;
    /// Clears every persisted dismissal.
    fn reset(&self) -> LocalFuture<Result<(), ServiceError>>;
}

/// Runs the registry's effects over a port. Every effect is answered; a
/// failed dismiss comes back as `Intent::Dismissed(id, Err(..))`, and stale
/// request ids are the registry's job.
pub struct NagsEffects {
    port: Rc<dyn NagsPort>,
}

impl NagsEffects {
    /// Wraps `port`, ready for [`super::dispatch`].
    pub fn new(port: Rc<dyn NagsPort>) -> Self {
        Self { port }
    }

    /// The port the effects run through.
    pub fn port(&self) -> &Rc<dyn NagsPort> {
        &self.port
    }
}

impl EffectRunner<NagRegistry> for NagsEffects {
    fn run(&self, effect: Effect) -> LocalFuture<Option<Intent>> {
        match effect {
            Effect::Load(id) => {
                let load = self.port.load();
                Box::pin(async move {
                    let result = load.await;
                    if let Err(error) = &result {
                        // Not toasted by the board: a probe failing at every
                        // start must not nag at every start. It stays readable
                        // through `NagRegistry::load_error`.
                        tracing::warn!(%error, request = id, "readiness probe failed; the previous nags stay");
                    }
                    Some(Intent::Loaded(id, result))
                })
            }
            Effect::RefreshPlatform(id) => {
                let platform = self.port.platform();
                Box::pin(async move { Some(Intent::PlatformLoaded(id, platform.await)) })
            }
            Effect::Dismiss(nag) => {
                let dismiss = self.port.dismiss(nag.clone());
                Box::pin(async move {
                    // Always answered, so a failed write brings the nag back.
                    Some(Intent::Dismissed(nag, dismiss.await))
                })
            }
            Effect::ResetDismissals => {
                let reset = self.port.reset();
                Box::pin(async move { Some(Intent::DismissalsReset(reset.await)) })
            }
        }
    }
}

/// The app events the board reacts to: a bus resync re-probes; the
/// background protection and the startup portal job refresh the live facts.
pub fn nag_intent(event: &UiEvent) -> Option<Intent> {
    match event {
        UiEvent::Resync => Some(Intent::Reload),
        UiEvent::BackgroundProtectionChanged
        | UiEvent::StartupJobFinished(StartupJob::BackgroundPortal) => {
            Some(Intent::RefreshPlatform)
        }
        _ => None,
    }
}

/// The production port over `crosshook-app`.
#[derive(Clone)]
pub struct AppNags {
    app: BootstrappedApp,
}

impl AppNags {
    /// A port over the session's app.
    pub fn new(session: &Session) -> Self {
        Self {
            app: session.app().clone(),
        }
    }

    /// A port over a test fixture's app.
    #[cfg(feature = "test-support")]
    pub fn for_fixture(fixture: &super::fixture::FixtureApp) -> Self {
        Self {
            app: fixture.app().clone(),
        }
    }

    fn run<T: Send + 'static>(
        &self,
        work: impl std::future::Future<Output = Result<T, AppError>> + Send + 'static,
    ) -> LocalFuture<Result<T, ServiceError>> {
        let spawned = run_on(&self.app, work);
        Box::pin(async move { Ok(spawned.await??) })
    }
}

impl NagsPort for AppNags {
    fn load(&self) -> LocalFuture<Result<NagInputs, ServiceError>> {
        let app = self.app.clone();
        self.run(async move { load(&app).await })
    }

    fn platform(&self) -> LocalFuture<PlatformLive> {
        let app = self.app.clone();
        let spawned = run_on(&self.app, async move { platform_live(&app) });
        Box::pin(async move {
            // The only error is shutdown, while the window closes: the
            // default changes nothing that is still shown.
            spawned.await.unwrap_or_default()
        })
    }

    fn dismiss(&self, id: NagId) -> LocalFuture<Result<(), ServiceError>> {
        // Session-only: nothing to persist, nothing to ask the runtime.
        if id == NagId::GamescopeSession {
            return Box::pin(async move { Ok(()) });
        }
        let service = self.app.services().onboarding.clone();
        self.run(async move {
            match id {
                NagId::UmuInstall => service.dismiss_legacy_nag(LegacyNag::UmuInstall).await,
                NagId::SteamDeckCaveats => {
                    service
                        .dismiss_legacy_nag(LegacyNag::SteamDeckCaveats)
                        .await
                }
                // Classic's 90-day default.
                NagId::Tool(tool_id) => service.dismiss_readiness_nag(tool_id, None).await,
                NagId::GamescopeSession => Ok(()),
            }
        })
    }

    fn reset(&self) -> LocalFuture<Result<(), ServiceError>> {
        let service = self.app.services().onboarding.clone();
        self.run(async move { service.reset_nag_dismissals().await })
    }
}

/// One probe, on the app runtime.
async fn load(app: &BootstrappedApp) -> Result<NagInputs, AppError> {
    let result = app
        .services()
        .onboarding
        .check_generalized_readiness()
        .await?;
    let readiness = readiness(&result, format_time(Local::now()));
    let (holder, _) = app.services().background.status();
    let portal = app.startup().jobs_snapshot().background_portal;
    // The one place `unshare --net` is spawned; never from the refresh.
    let platform = platform_facts(
        is_flatpak(),
        is_steam_deck(),
        app.services().host_tools.gamescope_session(),
        is_unshare_net_available(),
        holder,
        &portal,
    );
    let persisted_dismissals = persisted_dismissals(app).await;
    Ok(NagInputs {
        readiness,
        platform,
        persisted_dismissals,
    })
}

/// The keys with a persisted dismissal: the two settings timestamps and the
/// active SQLite rows. A store that cannot be read is logged and counted as
/// empty, so a failed read never fails the probe.
async fn persisted_dismissals(app: &BootstrappedApp) -> BTreeSet<String> {
    let mut keys = BTreeSet::new();
    match app.services().settings.load().await {
        Ok(snapshot) => {
            // The keys are `NagId::key`, which Classic reads too.
            if snapshot.data.install_nag_dismissed_at.is_some() {
                keys.insert("umu_run".to_owned());
            }
            if snapshot.data.steam_deck_caveats_dismissed_at.is_some() {
                keys.insert("steam_deck_caveats".to_owned());
            }
        }
        Err(error) => tracing::warn!(
            %error,
            "nag dismissals could not be read from settings; treating them as none"
        ),
    }
    let metadata = app.stores().metadata.clone();
    if metadata.is_available() {
        let rows =
            tokio::task::spawn_blocking(move || metadata.get_dismissed_readiness_nags()).await;
        match rows {
            Ok(Ok(rows)) => keys.extend(rows),
            Ok(Err(error)) => tracing::warn!(
                %error,
                "nag dismissals could not be read from the metadata store; treating them as none"
            ),
            Err(_) => {
                tracing::warn!("the nag dismissal read did not finish; treating them as none");
            }
        }
    }
    keys
}

/// The live facts, on the app runtime: two in-memory reads and one
/// environment read. No host command.
fn platform_live(app: &BootstrappedApp) -> PlatformLive {
    let (holder, _) = app.services().background.status();
    let portal = app.startup().jobs_snapshot().background_portal;
    PlatformLive {
        gamescope: app.services().host_tools.gamescope_session(),
        background: background_protection(holder, &portal),
    }
}

/// The registry's view of one probe result. `checked_at` is the display
/// label of when the probe ran. The service already removed dismissed
/// guidance; the missing tools are kept in catalog order.
pub(crate) fn readiness(result: &ReadinessCheckResult, checked_at: String) -> Readiness {
    Readiness {
        checked_at: Some(checked_at),
        umu: result.umu_install_guidance.as_ref().map(umu_guidance),
        deck_caveats: result.steam_deck_caveats.as_ref().map(deck_caveats),
        tools: result
            .tool_checks
            .iter()
            .filter(|tool| !tool.is_available)
            .map(tool_nag)
            .collect(),
        steam_client: probe_found(result, "steam_installed"),
        umu_available: probe_found(result, "umu_run_available"),
    }
}

/// Whether the probe reported `field` found (an `Info` row: `Error` or
/// `Warning` means missing).
fn probe_found(result: &ReadinessCheckResult, field: &str) -> bool {
    result
        .checks
        .iter()
        .any(|issue| issue.field == field && matches!(issue.severity, HealthIssueSeverity::Info))
}

/// The umu install guidance, with its untrusted text sanitized.
fn umu_guidance(guidance: &UmuInstallGuidance) -> InstallGuidance {
    InstallGuidance {
        description: plain_text(&guidance.description),
        install_command: plain_command(&guidance.install_command),
        docs_url: https_url(&guidance.docs_url),
    }
}

/// The Steam Deck caveats, with their link keep-listed.
fn deck_caveats(caveats: &SteamDeckCaveats) -> DeckCaveats {
    DeckCaveats {
        description: caveats.description.clone(),
        items: caveats.items.clone(),
        docs_url: https_url(&caveats.docs_url),
    }
}

/// One missing tool. The guidance carries the catalog's own text when it has
/// one, else the fixed sentence; the command must be a single printable
/// line and the link `https://`.
fn tool_nag(tool: &HostToolCheckResult) -> ToolNag {
    ToolNag {
        tool_id: tool.tool_id.clone(),
        display_name: tool.display_name.clone(),
        is_required: tool.is_required,
        guidance: tool
            .install_guidance
            .as_ref()
            .map(|guidance| InstallGuidance {
                description: non_blank(&guidance.alternatives)
                    .map(|text| plain_text(&text))
                    .unwrap_or_else(|| {
                        format!("Install {} on the host.", plain_text(&tool.display_name))
                    }),
                install_command: plain_command(&guidance.command),
                docs_url: https_url(&tool.docs_url),
            }),
    }
}

/// The platform facts as the registry reads them: the host flags plus the
/// background-protection rule of Advanced Settings.
pub(crate) fn platform_facts(
    flatpak: bool,
    steam_deck: bool,
    gamescope: bool,
    unshare_net: bool,
    holder: BackgroundProtectionState,
    portal: &JobState<BackgroundProtectionState>,
) -> PlatformFacts {
    PlatformFacts {
        flatpak,
        steam_deck,
        gamescope,
        unshare_net,
        background: background_protection(holder, portal),
    }
}

/// The background-protection state the banner shows. A holder still
/// `Pending` once the startup portal job failed or was skipped reports
/// `Unavailable` (the request never completes), as in Advanced Settings.
pub(crate) fn background_protection(
    holder: BackgroundProtectionState,
    portal: &JobState<BackgroundProtectionState>,
) -> BackgroundProtection {
    if holder == BackgroundProtectionState::Pending
        && matches!(portal, JobState::Failed { .. } | JobState::Skipped { .. })
    {
        BackgroundProtection::Unavailable
    } else {
        protection(holder)
    }
}

/// The scheme a documentation link must have to be kept.
const HTTPS_SCHEME: &str = "https://";

/// `Some(text)` unless the backend sent an empty or blank string for an
/// optional value.
fn non_blank(text: &str) -> Option<String> {
    (!text.trim().is_empty()).then(|| text.to_owned())
}

/// The catalog can come from a user override file, so its text is untrusted.
/// A documentation URL is kept only when it is a well-formed `https://` URL
/// (scheme in any case): every character is printable ASCII with no
/// whitespace or backslash, and the authority has a non-empty host and no
/// userinfo (`https://github.com@evil.example/` would really open
/// `evil.example`). A view therefore never offers a `file://`, `http://` or
/// disguised link.
fn https_url(url: &str) -> Option<String> {
    let url = url.trim();
    let rest = url
        .get(..HTTPS_SCHEME.len())
        .filter(|scheme| scheme.eq_ignore_ascii_case(HTTPS_SCHEME))
        .and_then(|_| url.get(HTTPS_SCHEME.len()..))?;
    let printable = url.chars().all(|c| c.is_ascii_graphic() && c != '\\');
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority
        .rsplit_once(':')
        .filter(|(_, port)| port.chars().all(|c| c.is_ascii_digit()))
        .map_or(authority, |(host, _)| host);
    (printable && !authority.contains('@') && !host.is_empty()).then(|| url.to_owned())
}

/// A character that must never reach a shell or a single-line label: a
/// control character, a line or paragraph separator, or an invisible bidi or
/// format character (zero-width, direction marks and overrides, isolates,
/// the byte-order mark) that can make a command read differently from what
/// it runs. The widgets sanitizer flattens the same set.
fn is_unsafe_char(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{200B}'..='\u{200F}'
                | '\u{2028}'..='\u{202E}'
                | '\u{2066}'..='\u{2069}'
                | '\u{FEFF}'
        )
}

/// A command is kept only when it is non-blank and has no unsafe character
/// ([`is_unsafe_char`]): a newline would run a second command when the text
/// is pasted into a shell, and a bidi override would hide what it runs.
fn plain_command(text: &str) -> Option<String> {
    non_blank(text).filter(|text| !text.chars().any(is_unsafe_char))
}

/// Prose shown on a row (a description built from catalog text): every
/// unsafe character becomes a space, so the text stays one paragraph.
fn plain_text(text: &str) -> String {
    text.chars()
        .map(|c| if is_unsafe_char(c) { ' ' } else { c })
        .collect()
}

#[cfg(test)]
mod tests;
