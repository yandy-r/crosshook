//! A live demo of the resizable split: a horizontal split whose left pane holds a vertical split,
//! for trying the mouse, touch and keyboard gestures on a real display.
//!
//! ```sh
//! cargo run --manifest-path src/crosshook-native/Cargo.toml -p crosshook-widgets \
//!     --example split_gallery [-- [--controller] [--high-contrast]]
//! ```
//!
//! Drag a handle, or Tab to it and use the arrows along its axis, Home, End and Enter;
//! double-click resets. Every reported change is printed to stdout (`change <id> <size>
//! collapsed=<bool> committed=<bool>`), so a walkthrough can be checked against what a host would
//! persist: one `committed=true` line per drag, at its release.

mod gallery_common;

use crosshook_widgets::focus::{self, A11y, FocusId, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::split::{
    self, Axis, SizedPane, Split, SplitChange, SplitLimits, SplitModel, SplitState,
};
use crosshook_widgets::theme::{ColorToken, Contrast, Theme, ThemeOptions};
use gpui::{
    div, px, size, App, AppContext as _, Bounds, Context, Entity, IntoElement, ParentElement as _,
    Render, Styled as _, Window, WindowBounds, WindowOptions,
};

const LIST: SplitLimits = SplitLimits {
    min: 200,
    max: 640,
    default: 320,
    collapse_threshold: 120,
    step: 16,
};

const CONSOLE: SplitLimits = SplitLimits {
    min: 120,
    max: 480,
    default: 200,
    collapse_threshold: 60,
    step: 16,
};

struct Gallery {
    focus: FocusLayer,
    printed: Option<FocusId>,
    list: Entity<SplitState>,
    console: Entity<SplitState>,
}

fn print_change(id: &str, change: SplitChange) {
    println!(
        "change {id} {} collapsed={} committed={}",
        change.size, change.collapsed, change.committed
    );
}

/// A pane with a title and one focusable button, so Tab has somewhere to go on each side.
fn pane(
    focus: &mut FocusLayer,
    id: &'static str,
    title: &'static str,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let theme = Theme::global(cx).clone();
    let button = Focusable::new(
        id,
        Zone::Content,
        A11y::new(Role::Button, title),
        div()
            .px(theme.spacing(12.0))
            .py(theme.spacing(6.0))
            .bg(theme.color(ColorToken::Surface))
            .child(title),
    )
    .on_activate(move |_, _| println!("activate {id}"))
    .build(focus, window, cx);
    div()
        .size_full()
        .p(theme.spacing(16.0))
        .bg(theme.color(ColorToken::BgElevated))
        .text_color(theme.color(ColorToken::Text))
        .child(button)
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let list = pane(&mut self.focus, "list.open", "Library", window, cx);
        let console = pane(&mut self.focus, "console.clear", "Console", window, cx);
        let detail = pane(&mut self.focus, "detail.launch", "Detail", window, cx);
        let left = Split::new("console", &self.console, Axis::Vertical)
            .sized(SizedPane::Second)
            .label("Console height")
            .on_change(|change, _, _| print_change("console", change))
            .first(list)
            .second(console)
            .build(&mut self.focus, window, cx);
        let root = Split::new("list", &self.list, Axis::Horizontal)
            .label("Library width")
            .on_change(|change, _, _| print_change("list", change))
            .first(left)
            .second(detail)
            .build(&mut self.focus, window, cx);
        gallery_common::print_focus(&self.focus, &mut self.printed);
        let bg = Theme::global(cx).color(ColorToken::Bg);
        let root = div().size_full().bg(bg).child(root);
        self.focus.install(root, |g: &mut Gallery| &mut g.focus, cx)
    }
}

fn main() {
    let controller_mode = std::env::args().any(|arg| arg == "--controller");
    let contrast = if std::env::args().any(|arg| arg == "--high-contrast") {
        Contrast::High
    } else {
        Contrast::Standard
    };
    gpui_platform::application().run(move |cx: &mut App| {
        Theme::set_global(
            Theme::new(ThemeOptions {
                controller_mode,
                contrast,
                ..ThemeOptions::default()
            }),
            cx,
        );
        focus::bind_keys(cx);
        split::bind_keys(cx);
        let bounds = Bounds::centered(None, size(px(1100.), px(720.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                app_id: Some("crosshook-split-gallery".into()),
                ..WindowOptions::default()
            },
            |_, cx| {
                cx.new(|cx| Gallery {
                    focus: FocusLayer::new("gallery", cx),
                    printed: None,
                    list: cx.new(|_| SplitState::new(SplitModel::new(LIST))),
                    console: cx.new(|_| SplitState::new(SplitModel::new(CONSOLE))),
                })
            },
        )
        .expect("open the split gallery window");
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.activate(true);
    });
}
