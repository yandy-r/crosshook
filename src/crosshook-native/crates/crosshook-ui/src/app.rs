//! gpui event loop: theme, the main window, and the renderer fallback hook.

use gpui::{px, size, AppContext as _, Bounds, Size, TitlebarOptions, WindowBounds, WindowOptions};

use crate::bridge::{self, Session, Started};
use crate::platform::logging;
use crate::screens::Placeholder;

/// gpui's compositor name when no display server is reachable.
const HEADLESS: &str = "headless";
/// Default window size, in logical pixels.
pub const DEFAULT_WINDOW: Size<f32> = Size {
    width: 1280.0,
    height: 800.0,
};
/// Smallest window size; fits the Steam Deck (1280x800) with room for UI scaling.
pub const MIN_WINDOW: Size<f32> = Size {
    width: 960.0,
    height: 600.0,
};

/// Runs gpui until the last window closes, then shuts the app down.
///
/// Consumes [`Started`], which only [`bridge::start`] creates, so the event
/// loop cannot start before Phase A and Phase B have completed.
/// Builds gpui's platform. Call it before any other thread exists (it edits
/// the environment); `bridge::start` runs it between Phase A and the runtime.
pub fn platform() -> gpui::Application {
    gpui_platform::application().with_assets(gpui_kit_assets::Assets)
}

pub fn run(platform: gpui::Application, started: Started) {
    bridge::runtime::mark_ui_thread();
    let session = started.session().clone();
    platform.run(move |cx| {
        bridge::mark_event_loop_begin();
        session.attach(cx);
        bridge::quit_on_termination(cx);
        gpui_kit::init(cx);
        gpui_component::Theme::change(gpui_component::ThemeMode::Dark, None, cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        // With no Wayland or X11 display gpui starts headless and every
        // window "opens" invisibly; never keep running like that.
        if cx.compositor_name() == HEADLESS {
            bridge::exit_without_display(&session);
            return;
        }
        if let Err(error) = open_main_window(&session, cx) {
            bridge::after_window_failure(&session, &format!("{error:#}"));
        }
    });
    if !started.finish() {
        tracing::warn!("CrossHook exited before every job finished");
    }
}

fn open_main_window(session: &Session, cx: &mut gpui::App) -> anyhow::Result<()> {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(DEFAULT_WINDOW.width), px(DEFAULT_WINDOW.height)),
            cx,
        ))),
        window_min_size: Some(size(px(MIN_WINDOW.width), px(MIN_WINDOW.height))),
        // application_id, desktop file and StartupWMClass: M1-30 (YAN-799).
        titlebar: Some(TitlebarOptions {
            title: Some("CrossHook".into()),
            ..Default::default()
        }),
        ..WindowOptions::default()
    };
    let plan = session.plan().clone();
    gpui_kit::open_window(options, cx, move |window, cx| {
        let adapter = logging::describe_adapter(window.gpu_specs());
        tracing::info!(renderer = %plan.renderer, %adapter, "window opened");
        cx.new(|_| Placeholder::new(&plan, adapter))
    })?;
    Ok(())
}
