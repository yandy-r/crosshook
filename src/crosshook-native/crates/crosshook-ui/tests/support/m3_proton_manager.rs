//! The Proton Manager page over deterministic data for the M3 pixel
//! snapshots (YAN-3038): GE-Proton selected as the stored default provider,
//! one writable native Steam root, three installed GE-Proton builds and a
//! catalog of recent releases (some of them installed). No install runs and
//! no migration review is open. The card is scrolled past the pickers
//! so the installed tools and the catalog both show. Nothing is read from a store or the host.

use std::future::ready;
use std::rc::Rc;

use crosshook_ui::bridge::{
    LocalFuture, ProgressFeed, ProgressFeeds, ProtonDefaults, ProtonManagerEffects,
    ProtonManagerPort,
};
use crosshook_ui::screens::proton_manager::ProtonManagerHost;
use crosshook_ui::shell::Route;
use crosshook_view_model::proton_manager::migration::{
    BatchSummary, MigrationRequest, MigrationScan, RowOutcome,
};
use crosshook_view_model::proton_manager::{
    CatalogPage, CatalogVersion, ChecksumKind, InstallRoot, InstalledTool, ProviderInfo, RootKind,
    UninstallPlan, VersionKey,
};
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use gpui::{
    point, px, AnyWindowHandle, HeadlessAppContext, PlatformInput, ScrollDelta, ScrollEvent,
};

use super::m3_shell;

const GE: &str = "ge-proton";
const ROOT: &str = "/home/gamer/.steam/root/compatibilitytools.d";
const ROOT_DISPLAY: &str = "~/.steam/root/compatibilitytools.d";

/// GE-Proton releases, newest first: (tag, published at, archive MiB).
const GE_RELEASES: [(&str, &str, u64); 8] = [
    ("GE-Proton10-10", "2025-07-18T16:42:10Z", 486),
    ("GE-Proton10-9", "2025-07-08T19:05:33Z", 484),
    ("GE-Proton10-8", "2025-06-27T14:21:57Z", 483),
    ("GE-Proton10-4", "2025-05-30T21:13:02Z", 479),
    ("GE-Proton10-3", "2025-05-17T11:48:40Z", 478),
    ("GE-Proton9-27", "2025-03-29T09:30:15Z", 452),
    ("GE-Proton9-26", "2025-03-12T18:02:44Z", 451),
    ("GE-Proton9-20", "2024-11-16T13:37:21Z", 447),
];

/// The installed tool directories under the Steam root.
const INSTALLED: [&str; 3] = ["GE-Proton10-4", "GE-Proton9-27", "GE-Proton9-20"];

/// Opens the shell on the Proton Manager with the catalog loaded.
pub(super) fn open(
    cx: &mut HeadlessAppContext,
    viewport: (u32, u32),
) -> anyhow::Result<AnyWindowHandle> {
    let feeds = ProgressFeeds::default();
    let mut host = m3_shell::base_host();
    host.proton_manager = Some(ProtonManagerHost {
        runner: Rc::new(ProtonManagerEffects::new(FixedPort, feeds.clone())),
        feeds,
    });
    let (window, shell) = m3_shell::open(cx, viewport, host, |shell, window, cx| {
        shell.navigate(Route::ProtonManager, window, cx);
    })?;
    m3_shell::ensure_route(cx, &shell, Route::ProtonManager)?;
    scroll_card(cx, window, viewport)?;
    m3_shell::settle(cx, window)?;
    Ok(window)
}

/// How far the card's own scroller is wheeled, in logical pixels: past the
/// provider and root pickers so the installed tools sit at the top of the
/// card with the catalog under them at 1280x800; larger viewports clamp to
/// the end, which shows every catalog row.
const CARD_SCROLL: f32 = 232.;

/// Wheels the page card's own scroller by [`CARD_SCROLL`]. The wheel lands
/// on the provider picker, inside the card but outside the virtual list.
fn scroll_card(
    cx: &mut HeadlessAppContext,
    window: AnyWindowHandle,
    (width, _): (u32, u32),
) -> anyhow::Result<()> {
    let wheel = ScrollEvent {
        position: point(px(width as f32 / 2.), px(300.)),
        delta: ScrollDelta::Pixels(point(px(0.), px(-CARD_SCROLL))),
        ..Default::default()
    };
    cx.update_window(window, |_, window, cx| {
        window.dispatch_event(PlatformInput::Scroll(wheel), cx);
    })?;
    Ok(())
}

/// A port answering every call at once with the fixed data above; installs,
/// uninstalls and migrations are refused (the snapshot never starts one).
struct FixedPort;

fn refused<T: 'static>() -> LocalFuture<Result<T, ServiceError>> {
    Box::pin(ready(Err(ServiceError::new(
        ServiceErrorKind::Unavailable,
        "not available in the snapshot",
    ))))
}

impl ProtonManagerPort for FixedPort {
    fn defaults(&self) -> LocalFuture<Result<ProtonDefaults, ServiceError>> {
        Box::pin(ready(Ok(ProtonDefaults {
            provider: GE.into(),
            root: ROOT.into(),
        })))
    }

    fn providers(&self) -> LocalFuture<Vec<ProviderInfo>> {
        Box::pin(ready(vec![
            ProviderInfo {
                id: GE.into(),
                display_name: "GE-Proton".into(),
                supports_install: true,
                checksum: ChecksumKind::Sha512Sidecar,
            },
            ProviderInfo {
                id: "proton-cachyos".into(),
                display_name: "Proton-CachyOS".into(),
                supports_install: true,
                checksum: ChecksumKind::Sha256Manifest,
            },
        ]))
    }

    fn roots(&self) -> LocalFuture<Result<Vec<InstallRoot>, ServiceError>> {
        Box::pin(ready(Ok(vec![InstallRoot {
            kind: RootKind::NativeSteam,
            path: ROOT.into(),
            display: ROOT_DISPLAY.into(),
            writable: true,
        }])))
    }

    fn installs(&self) -> LocalFuture<Result<Vec<InstalledTool>, ServiceError>> {
        let tools = INSTALLED
            .iter()
            .map(|name| InstalledTool {
                name: (*name).into(),
                path: format!("{ROOT}/{name}"),
                display: format!("{ROOT_DISPLAY}/{name}"),
                is_official: false,
            })
            .collect();
        Box::pin(ready(Ok(tools)))
    }

    fn catalog(
        &self,
        provider: String,
        _force_refresh: bool,
    ) -> LocalFuture<Result<CatalogPage, ServiceError>> {
        let versions = if provider == GE {
            GE_RELEASES
                .iter()
                .map(|(tag, published, mib)| CatalogVersion {
                    key: VersionKey::new(GE, *tag),
                    published_at: Some((*published).into()),
                    asset_size: Some(mib << 20),
                })
                .collect()
        } else {
            Vec::new()
        };
        Box::pin(ready(Ok(CatalogPage {
            versions,
            stale: false,
            offline: false,
        })))
    }

    fn start_install(
        &self,
        _key: VersionKey,
        _root: String,
    ) -> LocalFuture<Result<(String, ProgressFeed), ServiceError>> {
        refused()
    }

    fn cancel(&self, _op_id: String) -> LocalFuture<Result<(), ServiceError>> {
        refused()
    }

    fn plan_uninstall(&self, _path: String) -> LocalFuture<Result<UninstallPlan, ServiceError>> {
        refused()
    }

    fn uninstall(&self, _path: String) -> LocalFuture<Result<(), ServiceError>> {
        refused()
    }

    fn migration_scan(&self) -> LocalFuture<Result<MigrationScan, ServiceError>> {
        Box::pin(ready(Ok(MigrationScan {
            suggestions: Vec::new(),
            unmatched: Vec::new(),
        })))
    }

    fn migration_apply(
        &self,
        _request: MigrationRequest,
    ) -> LocalFuture<Result<RowOutcome, ServiceError>> {
        refused()
    }

    fn migration_apply_batch(
        &self,
        _requests: Vec<MigrationRequest>,
    ) -> LocalFuture<Result<BatchSummary, ServiceError>> {
        refused()
    }
}
