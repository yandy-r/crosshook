//! Native UI fixtures and input helpers, available with `test-support` (and to the crate's own
//! tests).

use std::rc::Rc;

use crosshook_widgets::a11y::audit;
use crosshook_widgets::{focus, overlay, theme::ThemeOptions};
use gpui::{
    accesskit, point, px, size, AnyWindowHandle, App, AppContext as _, Bounds, Entity, Global,
    Render, TestAppContext, VisualTestContext, Window, WindowBounds, WindowOptions,
};
use gpui_kit::test::TestWindowExt as _;

#[cfg(feature = "test-support")]
pub use crate::bridge::fixture::{fixture_app, fixture_session, FixtureApp};
pub use crate::bridge::Session;
pub use gpui_kit::test::ElementSnapshot;

use crate::shell::ShellHost;

mod idle_hosts;
pub use idle_hosts::{
    idle_community, idle_compatibility_host, idle_discover_host, idle_health_host,
    idle_host_tools_host, idle_install_host, idle_library_host, idle_nag_board_host,
    idle_proton_manager_host, idle_settings_host, quiet_nag_board_host,
};
mod simulator;
pub use simulator::Simulator;

#[cfg(feature = "test-support")]
mod fixture_editor;
#[cfg(feature = "test-support")]
pub use fixture_editor::{fixture_editor, fixture_profile, FIXTURE_PROFILE};
#[cfg(feature = "test-support")]
mod isolated_editor;
#[cfg(feature = "test-support")]
pub use isolated_editor::{isolated_editor_runner, isolated_review_factory};

struct Initialized;
impl Global for Initialized {}

/// Initializes Kit and CrossHook's actual keymaps and theme in a test app.
/// Embedded fonts must be registered separately for pixel tests.
pub fn initialize(cx: &mut App) {
    if cx.try_global::<Initialized>().is_some() {
        return;
    }
    gpui_kit::init(cx);
    focus::bind_keys(cx);
    overlay::bind_keys(cx);
    crate::shell::actions::bind_keys(cx);
    crosshook_widgets::r#virtual::bind_keys(cx);
    crate::screens::library::bind_keys(cx);
    crate::screens::hero::bind_keys(cx);
    crate::app::apply_theme(
        ThemeOptions {
            reduced_motion: true,
            ..ThemeOptions::default()
        },
        cx,
    );
    cx.set_global(Initialized);
}

/// The production shell host over a fixture [`Session`] (`app::shell_host`): every page's real
/// host and the layout writer over the fixture stores, with `launch` as given, an idle nag board
/// ([`idle_nag_board_host`], so no banner depends on the machine) and no onboarding host. Tests
/// pass a [`ShellLaunchHost`](crate::shell::ShellLaunchHost) over a fake launch runner, or `None`
/// for the shell alone; tests of the board set `nags` to a scripted port, a
/// [`quiet_nag_board_host`] or [`fixture_nag_board_host`].
#[cfg(feature = "test-support")]
pub fn fixture_shell_host(
    session: &Session,
    launch: Option<crate::shell::ShellLaunchHost>,
    cx: &App,
) -> ShellHost {
    ShellHost {
        detail: "Fixture renderer".into(),
        hero: Some(crate::bridge::hero_host(session)),
        launch,
        onboarding: None,
        // The fixture owns its instance lock.
        instance_unguarded: false,
        nags: idle_nag_board_host(),
        controller_mode: false,
        pad_layout: crosshook_widgets::icons::PadLayout::Xbox,
        ..crate::app::shell_host(session, cx)
    }
}

/// The production nag board's link to the app over a fixture [`Session`]: the real
/// [`AppNags`](crate::bridge::AppNags) port and the fixture's app events.
#[cfg(feature = "test-support")]
pub fn fixture_nag_board_host(session: &Session) -> crate::screens::nag_board::NagBoardHost {
    crate::screens::nag_board::NagBoardHost {
        port: Rc::new(crate::bridge::AppNags::new(session)),
        events: Some(session.clone()),
        links: None,
    }
}

/// The shell host of tests of the shell alone: every page's idle host (`idle_*_host`), the
/// default layout with no persistence, a quiet nag board, and no Hero Detail, launch,
/// onboarding or collections host. Nothing reaches a store or a Tokio runtime. Tests replace
/// the hosts they drive (a scripted Library or Settings host, a fake launch).
pub fn standalone_shell_host() -> ShellHost {
    ShellHost {
        prefs: crate::shell::LayoutPrefs {
            sidebar_collapsed: false,
            inspector_width: 320,
            console_drawer_height: 280,
        },
        limits: crate::bridge::layout_limits(),
        persist: Rc::new(|_| {}),
        detail: "Test renderer".into(),
        library: idle_library_host(),
        hero: None,
        launch: None,
        settings: idle_settings_host(),
        proton_manager: idle_proton_manager_host(),
        community: idle_community(),
        compatibility: idle_compatibility_host(),
        discover: idle_discover_host(),
        host_tools: idle_host_tools_host(),
        health: idle_health_host(),
        install: idle_install_host(),
        onboarding: None,
        instance_unguarded: false,
        nags: quiet_nag_board_host(),
        collections: None,
        controller_mode: false,
        pad_layout: crosshook_widgets::icons::PadLayout::Xbox,
    }
}

/// Opens content inside the same Kit Root as production, draws the first
/// frame and returns the simulator and content entity.
pub fn open<V: Render>(
    cx: &mut TestAppContext,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
) -> anyhow::Result<(Simulator, Entity<V>)> {
    open_at(cx, (960., 600.), build)
}

/// [`open`] at a `(width, height)` logical viewport, for screens whose layout
/// depends on the breakpoint (the shell, Hero Detail).
pub fn open_at<V: Render>(
    cx: &mut TestAppContext,
    viewport: (f32, f32),
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
) -> anyhow::Result<(Simulator, Entity<V>)> {
    let (window, view) = cx.update(|cx| {
        initialize(cx);
        open_root_at(viewport, cx, build)
    })?;
    let simulator = Simulator::new(window);
    simulator.render(cx);
    Ok((simulator, view))
}

/// Opens a Kit Root on an already initialized GPUI context. Shared by
/// behavioral tests and the offscreen renderer.
pub fn open_root<V: Render>(
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
) -> anyhow::Result<(AnyWindowHandle, Entity<V>)> {
    open_root_at((960., 600.), cx, build)
}

/// [`open_root`] at a `(width, height)` logical viewport.
pub fn open_root_at<V: Render>(
    (width, height): (f32, f32),
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
) -> anyhow::Result<(AnyWindowHandle, Entity<V>)> {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(0.), px(0.)),
            size: size(px(width), px(height)),
        })),
        ..Default::default()
    };
    let (window, view) = gpui_kit::open_window(options, cx, build)?;
    cx.update_window(window, |_, window, cx| window.render_frame(cx))?;
    Ok((window, view))
}

/// Starts recording the accessibility tree; call before the first frame that should be read.
pub fn record_accessibility(cx: &mut App) {
    crate::a11y_support::record(cx);
}

/// The accessibility tree of a fresh frame and each recorded node's key. Needs
/// [`record_accessibility`] first.
pub fn fresh_a11y_tree(
    cx: &mut VisualTestContext,
) -> (accesskit::TreeUpdate, Vec<(String, accesskit::NodeId)>) {
    crate::a11y_support::fresh_tree(cx)
}

/// Audits a fresh frame's accessibility tree (YAN-797): every interactive node has a role and a
/// name, every dialog is named and modal, and every list box, tab list and grid is named.
/// `scope` limits it to recorded keys with that prefix. Needs [`record_accessibility`] first.
pub fn a11y_audit(cx: &mut VisualTestContext, scope: Option<&str>) -> audit::Report {
    crate::a11y_support::audit(cx, scope)
}
