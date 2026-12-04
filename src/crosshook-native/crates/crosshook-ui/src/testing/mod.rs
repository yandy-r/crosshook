//! Native UI fixtures and input helpers, available with `test-support`.

use std::rc::Rc;

use crosshook_widgets::a11y::{audit, snapshot};
use crosshook_widgets::{focus, overlay, theme::ThemeOptions};
use gpui::{
    accesskit, point, px, size, AnyWindowHandle, App, AppContext as _, Bounds, Entity, Global,
    Render, TestAppContext, VisualTestContext, Window, WindowBounds, WindowOptions,
};
use gpui_kit::test::TestWindowExt as _;

pub use crate::bridge::fixture::{fixture_app, fixture_session, FixtureApp};
pub use crate::bridge::Session;
pub use gpui_kit::test::ElementSnapshot;

use crate::screens::nag_board::NagBoardHost;
use crate::shell::{ShellHost, ShellLaunchHost};

mod simulator;
pub use simulator::Simulator;

#[cfg(feature = "test-support")]
mod fixture_editor;
#[cfg(feature = "test-support")]
pub use fixture_editor::{fixture_editor, fixture_profile, FIXTURE_PROFILE};
mod isolated_editor;
pub use isolated_editor::isolated_editor_runner;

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

/// The production shell host over a fixture [`Session`]: the real Library and
/// Hero Detail hosts and the layout writer over the fixture stores, `launch`
/// as given, and a Classic handoff that reports failure at once (nothing can
/// hand off from a test, and a silent no-op would leave the shell's pending
/// flag set). Tests pass a [`ShellLaunchHost`] over a fake launch runner, or
/// `None` for the shell alone.
pub fn fixture_shell_host(session: &Session, launch: Option<ShellLaunchHost>) -> ShellHost {
    let writer = session.layout_writer().clone();
    ShellHost {
        prefs: session.layout_prefs(),
        limits: crate::bridge::layout_limits(),
        persist: Rc::new(move |prefs| writer.save(prefs)),
        open_classic: Rc::new(|_, cx, report: Box<dyn FnOnce(String, &mut App)>| {
            report("The Classic UI cannot be opened from a test".to_owned(), cx);
        }),
        detail: "Fixture renderer".into(),
        collections: Some(Rc::new(crate::bridge::AppCollections::new(session))),
        library: Some(crate::bridge::library_host(session)),
        hero: Some(crate::bridge::hero_host(session)),
        launch,
        settings: Some(crate::bridge::settings_host(session)),
        // The fixture owns its instance lock.
        proton_manager: None,
        community: None,
        health: None,
        discover: None,
        host_tools: None,
        install: None,
        onboarding: None,
        instance_unguarded: false,
        // No nag board: existing tests see no nag or platform banner. Tests of
        // the board set `nags` to a scripted port or `fixture_nag_board_host`.
        nags: None,
        controller_mode: false,
        pad_layout: crosshook_widgets::icons::PadLayout::Xbox,
    }
}

/// The production nag board's link to the app over a fixture [`Session`]: the real
/// [`AppNags`](crate::bridge::AppNags) port and the fixture's app events.
pub fn fixture_nag_board_host(session: &Session) -> NagBoardHost {
    NagBoardHost {
        port: Rc::new(crate::bridge::AppNags::new(session)),
        events: Some(session.clone()),
        links: None,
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
    cx.set_global(snapshot::Recorder::default());
}

/// The accessibility tree of a fresh frame and each recorded node's key. Needs
/// [`record_accessibility`] first.
pub fn fresh_a11y_tree(
    cx: &mut VisualTestContext,
) -> (accesskit::TreeUpdate, Vec<(String, accesskit::NodeId)>) {
    cx.update(|window, cx| {
        snapshot::clear(cx);
        window.refresh();
    });
    cx.run_until_parked();
    cx.update(|_, cx| snapshot::tree(cx))
}

/// Audits a fresh frame's accessibility tree, the native replacement for Classic's jest-axe
/// checks (YAN-797): every interactive node has a role and a name, every dialog is named and
/// modal, and every list box, tab list and grid is named. `scope` limits it to recorded keys
/// with that prefix. Needs [`record_accessibility`] first.
pub fn a11y_audit(cx: &mut VisualTestContext, scope: Option<&str>) -> audit::Report {
    let (update, keys) = fresh_a11y_tree(cx);
    audit::audit(&update, &keys, scope)
}
