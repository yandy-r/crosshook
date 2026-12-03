//! A scripted [`NagsPort`] for the tests of every surface that renders from
//! the board: the answer is fixed in a [`Script`] the test holds, and every
//! call is recorded in order.

use std::cell::RefCell;
use std::future::ready;
use std::rc::Rc;

use crosshook_view_model::nags::{
    DeckCaveats, InstallGuidance, NagId, NagInputs, PlatformLive, Readiness, ToolNag,
};
use crosshook_view_model::{ServiceError, ServiceErrorKind};

use crate::bridge::{LocalFuture, NagsPort};

/// Fixed, path-free reason a scripted write fails.
pub(crate) const READ_ONLY: &str = "settings.toml is read-only";
/// Fixed reason a scripted probe fails.
pub(crate) const PROBE_FAILED: &str = "readiness probe failed";

/// What the fake port answers, and the calls it saw.
#[derive(Default)]
pub(crate) struct Script {
    /// Every call, in order: `"load"`, `"platform"`, `"dismiss"`, `"reset"`.
    pub calls: Vec<&'static str>,
    /// The nags whose dismissal was asked for.
    pub dismissed: Vec<NagId>,
    /// Whether `dismiss` and `reset` fail.
    pub fail_writes: bool,
    /// Whether `load` fails ([`PROBE_FAILED`]).
    pub fail_load: bool,
    /// What `platform` answers.
    pub live: PlatformLive,
    /// What `load` answers.
    pub inputs: NagInputs,
}

/// A port answering from a script at once.
pub(crate) struct FakePort(pub Rc<RefCell<Script>>);

impl NagsPort for FakePort {
    fn load(&self) -> LocalFuture<Result<NagInputs, ServiceError>> {
        let mut script = self.0.borrow_mut();
        script.calls.push("load");
        if script.fail_load {
            return Box::pin(ready(Err(ServiceError::new(
                ServiceErrorKind::Io,
                PROBE_FAILED,
            ))));
        }
        Box::pin(ready(Ok(script.inputs.clone())))
    }

    fn platform(&self) -> LocalFuture<PlatformLive> {
        let mut script = self.0.borrow_mut();
        script.calls.push("platform");
        Box::pin(ready(script.live))
    }

    fn dismiss(&self, id: NagId) -> LocalFuture<Result<(), ServiceError>> {
        let mut script = self.0.borrow_mut();
        script.calls.push("dismiss");
        script.dismissed.push(id);
        Box::pin(ready(written(script.fail_writes)))
    }

    fn reset(&self) -> LocalFuture<Result<(), ServiceError>> {
        let mut script = self.0.borrow_mut();
        script.calls.push("reset");
        Box::pin(ready(written(script.fail_writes)))
    }
}

/// The scripted failure.
pub(crate) fn read_only() -> ServiceError {
    ServiceError::new(ServiceErrorKind::Unavailable, READ_ONLY)
}

/// What a scripted write answers: the failure when `failing` is set, else Ok.
fn written(failing: bool) -> Result<(), ServiceError> {
    if failing {
        Err(read_only())
    } else {
        Ok(())
    }
}

/// The missing tool's documentation link in [`inputs`].
pub(crate) const TOOL_DOCS: &str = "https://wiki.winehq.org/Winetricks";

/// Install guidance with a command and a link.
pub(crate) fn guidance(command: &str) -> InstallGuidance {
    InstallGuidance {
        description: format!("Install {command} on the host."),
        install_command: Some(format!("sudo pacman -S {command}")),
        docs_url: Some("https://example.test/docs".to_owned()),
    }
}

/// A probe answer with something on every surface: the umu nag, the Steam
/// Deck caveats and one optional missing tool without guidance but with a docs link.
pub(crate) fn inputs() -> NagInputs {
    NagInputs {
        readiness: Readiness {
            checked_at: Some("2026-12-02 10:00".to_owned()),
            umu: Some(guidance("umu-launcher")),
            deck_caveats: Some(DeckCaveats {
                description: "Desktop mode today.".to_owned(),
                items: vec!["Black screen until shaders finish".to_owned()],
                docs_url: Some("https://github.com/ValveSoftware/gamescope/issues".to_owned()),
            }),
            tools: vec![ToolNag {
                tool_id: "winetricks".to_owned(),
                display_name: "Winetricks".to_owned(),
                is_required: false,
                guidance: None,
                docs_url: Some(TOOL_DOCS.to_owned()),
            }],
            steam_client: true,
            umu_available: false,
        },
        platform: Default::default(),
        persisted_dismissals: Default::default(),
    }
}
