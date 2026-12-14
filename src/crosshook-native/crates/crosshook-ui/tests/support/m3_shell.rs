//! The real shell over deterministic hosts for the M3 pixel snapshots
//! (YAN-3038): the Library rails fixture on the Library route, every other
//! page's idle host unless a surface module fills its host, and a
//! helper that opens the window and drives the shell to the surface under
//! test. Nothing drawn is read from a store or the host.

use crosshook_ui::shell::{Route, Shell, ShellHost};
use gpui::{
    point, px, size, AnyWindowHandle, AppContext as _, Bounds, Context, Entity, HeadlessAppContext,
    Window, WindowBounds, WindowOptions,
};

use gpui_kit::test::TestWindowExt as _;

use super::library_rails;

/// The shell host every M3 surface starts from: the Library rails fixture's host, so the
/// sidebar, header and console match the core-loop snapshots, with the bridge's layout limits.
pub(super) fn base_host() -> ShellHost {
    ShellHost {
        limits: crosshook_ui::bridge::layout_limits(),
        ..library_rails::host()
    }
}

/// Opens the shell over `host` at `(width, height)` logical pixels, lets
/// its first loads settle, then runs `drive` on the shell (a navigation, a
/// wizard open) and settles again.
pub(super) fn open(
    cx: &mut HeadlessAppContext,
    (width, height): (u32, u32),
    host: ShellHost,
    drive: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>),
) -> anyhow::Result<(AnyWindowHandle, Entity<Shell>)> {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(0.), px(0.)),
            size: size(px(width as f32), px(height as f32)),
        })),
        ..Default::default()
    };
    let (window, shell) = cx.update(|cx| {
        gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| Shell::new(host, window, cx))
        })
    })?;
    settle(cx, window)?;
    cx.update_window(window, |_, window, cx| {
        shell.update(cx, |shell, cx| drive(shell, window, cx));
    })?;
    settle(cx, window)?;
    Ok((window, shell))
}

/// Fails unless the shell shows `route`, so a navigation that silently did
/// nothing is not captured (and blessed) as the surface.
pub(super) fn ensure_route(
    cx: &mut HeadlessAppContext,
    shell: &Entity<Shell>,
    route: Route,
) -> anyhow::Result<()> {
    let shown = cx.update(|cx| shell.read(cx).route_state().route);
    anyhow::ensure!(shown == route, "the shell shows {shown:?}, not {route:?}");
    Ok(())
}

/// Drains pending work and draws a frame twice, so loads answered on the
/// first frame and the layout they cause both land before the capture.
pub(super) fn settle(cx: &mut HeadlessAppContext, window: AnyWindowHandle) -> anyhow::Result<()> {
    for _ in 0..2 {
        cx.run_until_parked();
        cx.update_window(window, |_, window, cx| window.render_frame(cx))?;
    }
    cx.run_until_parked();
    Ok(())
}
