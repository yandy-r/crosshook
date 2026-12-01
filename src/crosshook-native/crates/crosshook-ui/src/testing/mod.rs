//! Native UI fixtures and input helpers, available with `test-support`.

use crosshook_widgets::{focus, overlay, theme::ThemeOptions};
use gpui::{
    point, px, size, AnyWindowHandle, App, AppContext as _, Bounds, Entity, Global, Render,
    TestAppContext, Window, WindowBounds, WindowOptions,
};
use gpui_kit::test::TestWindowExt as _;

pub use crate::bridge::fixture::{fixture_app, FixtureApp};
pub use gpui_kit::test::ElementSnapshot;

mod simulator;
pub use simulator::Simulator;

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

/// Opens content inside the same Kit Root as production, draws the first
/// frame and returns the simulator and content entity.
pub fn open<V: Render>(
    cx: &mut TestAppContext,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
) -> anyhow::Result<(Simulator, Entity<V>)> {
    let (window, view) = cx.update(|cx| {
        initialize(cx);
        open_root(cx, build)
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
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(0.), px(0.)),
            size: size(px(960.), px(600.)),
        })),
        ..Default::default()
    };
    let (window, view) = gpui_kit::open_window(options, cx, build)?;
    cx.update_window(window, |_, window, cx| window.render_frame(cx))?;
    Ok((window, view))
}
