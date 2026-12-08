//! The nag board's platform banner and readiness nags on the Host Tools
//! page for the M3 pixel snapshots (YAN-3038): a Flatpak install on a Steam
//! Deck in Game Mode with background protection denied, umu-run missing, the
//! Steam Deck caveats, and a missing tool with install guidance, over the
//! Host Tools parity snapshot. Every port answers at once from fixed data;
//! nothing is read from a store, the host or the clock.

use std::future::ready;
use std::rc::Rc;

use crosshook_ui::bridge::host_tools::HostToolsPort;
use crosshook_ui::bridge::{LocalFuture, NagsPort};
use crosshook_ui::platform::clipboard::MemoryClipboard;
use crosshook_ui::platform::links::{ExternalLinks, LinkOpenError};
use crosshook_ui::screens::host_tools::HostToolsHost;
use crosshook_ui::screens::nag_board::NagBoardHost;
use crosshook_ui::shell::Route;
use crosshook_view_model::host_tools::{HostToolsSnapshot, ToolDetails};
use crosshook_view_model::nags::{
    DeckCaveats, InstallGuidance, NagId, NagInputs, PlatformFacts, PlatformLive, Readiness, ToolNag,
};
use crosshook_view_model::settings::runtime_services::BackgroundProtection;
use crosshook_view_model::testing::host_tools::snapshot;
use crosshook_view_model::ServiceError;
use gpui::{AnyWindowHandle, App, HeadlessAppContext};

use super::m3_shell;

/// Opens the shell on Host Tools with the platform strip and every nag.
pub(super) fn open(
    cx: &mut HeadlessAppContext,
    viewport: (u32, u32),
) -> anyhow::Result<AnyWindowHandle> {
    let links: Rc<dyn ExternalLinks> = Rc::new(NoLinks);
    let mut host = m3_shell::base_host();
    host.nags = Some(NagBoardHost {
        port: Rc::new(FixedNags),
        events: None,
        links: Some(links.clone()),
    });
    host.host_tools = Some(HostToolsHost {
        port: Rc::new(FixedHostTools),
        clipboard: Rc::new(MemoryClipboard::default()),
        links,
    });
    let (window, shell) = m3_shell::open(cx, viewport, host, |shell, window, cx| {
        shell.navigate(Route::HostTools, window, cx);
    })?;
    m3_shell::ensure_route(cx, &shell, Route::HostTools)?;
    m3_shell::settle(cx, window)?;
    Ok(window)
}

/// The background-protection state of the fixture: the desktop denied it.
const BACKGROUND: BackgroundProtection = BackgroundProtection::Denied;

/// The live facts, matching the probe so a refresh changes nothing.
fn live() -> PlatformLive {
    PlatformLive {
        gamescope: true,
        background: BACKGROUND,
    }
}

/// Install guidance for a host package on SteamOS (Arch).
fn guidance(description: &str, package: &str, docs: &str) -> InstallGuidance {
    InstallGuidance {
        description: description.to_owned(),
        install_command: Some(format!("sudo pacman -S {package}")),
        docs_url: Some(docs.to_owned()),
    }
}

/// A missing optional tool with install guidance.
fn tool(tool_id: &str, display_name: &str, description: &str, docs: &str) -> ToolNag {
    ToolNag {
        tool_id: tool_id.to_owned(),
        display_name: display_name.to_owned(),
        is_required: false,
        guidance: Some(guidance(description, tool_id, docs)),
        docs_url: Some(docs.to_owned()),
    }
}

/// One probe answer: a Flatpak on a Steam Deck in Game Mode, umu-run
/// missing, the Deck caveats, and MangoHud, missing in the snapshot.
fn inputs() -> NagInputs {
    NagInputs {
        readiness: Readiness {
            checked_at: Some("2026-12-02 10:00".to_owned()),
            umu: Some(guidance(
                "Install umu-launcher on the host to run non-Steam games through Proton.",
                "umu-launcher",
                "https://github.com/Open-Wine-Components/umu-launcher",
            )),
            deck_caveats: Some(DeckCaveats {
                description: "Some features behave differently in Steam Deck Game Mode.".to_owned(),
                items: vec![
                    "The game window may stay black until shader pre-caching finishes.".to_owned(),
                ],
                docs_url: Some("https://github.com/ValveSoftware/gamescope/issues".to_owned()),
            }),
            tools: vec![tool(
                "mangohud",
                "MangoHud",
                "Install MangoHud on the host to show the performance overlay.",
                "https://github.com/flightlessmango/MangoHud",
            )],
            steam_client: true,
            umu_available: false,
        },
        platform: PlatformFacts {
            flatpak: true,
            steam_deck: true,
            gamescope: true,
            unshare_net: false,
            background: BACKGROUND,
        },
        persisted_dismissals: Default::default(),
    }
}

/// The nag port: the fixed probe, the matching live facts, and writes that
/// succeed (none run in the snapshot).
struct FixedNags;

impl NagsPort for FixedNags {
    fn load(&self) -> LocalFuture<Result<NagInputs, ServiceError>> {
        Box::pin(ready(Ok(inputs())))
    }

    fn platform(&self) -> LocalFuture<PlatformLive> {
        Box::pin(ready(live()))
    }

    fn dismiss(&self, _: NagId) -> LocalFuture<Result<(), ServiceError>> {
        Box::pin(ready(Ok(())))
    }

    fn reset(&self) -> LocalFuture<Result<(), ServiceError>> {
        Box::pin(ready(Ok(())))
    }
}

/// The Host Tools port: the parity snapshot, cached and live alike, and
/// fixed tool details.
struct FixedHostTools;

impl HostToolsPort for FixedHostTools {
    fn cached(&self) -> LocalFuture<Result<Option<HostToolsSnapshot>, ServiceError>> {
        Box::pin(ready(Ok(Some(snapshot()))))
    }

    fn live(&self) -> LocalFuture<Result<HostToolsSnapshot, ServiceError>> {
        Box::pin(ready(Ok(snapshot())))
    }

    fn details(&self, _: String) -> LocalFuture<Result<ToolDetails, ServiceError>> {
        Box::pin(ready(Ok(ToolDetails {
            version: Some("3.16.4".to_owned()),
            path: Some("/usr/bin/gamescope".to_owned()),
            copy_path: Some("/usr/bin/gamescope".to_owned()),
        })))
    }
}

/// A link backend that opens nothing (no link is followed in a snapshot).
struct NoLinks;

impl ExternalLinks for NoLinks {
    fn open(&self, _: String, _: &mut App) -> LocalFuture<Result<(), LinkOpenError>> {
        Box::pin(ready(Ok(())))
    }
}
