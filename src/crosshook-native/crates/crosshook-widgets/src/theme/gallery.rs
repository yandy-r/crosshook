//! The theme gallery (debug feature `gallery`): every colour token, text role, button, surface,
//! tone and icon on one scrollable page, with switches for each modifier. `crosshook-ui
//! --gallery` opens it; `theme::tests::gallery_snapshot_matches` snapshots the values it shows.
//! The switches change the CrossHook theme only; GPUI Kit's mapping (set by the shell at
//! startup) is not re-applied, which is fine because the gallery shows no Kit widgets.

use gpui::{
    div, AnyElement, App, Context, Div, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
};

use super::styles::{self, ButtonSize, ButtonVariant, IconSize, SurfaceKind, TextRole, Tone};
use super::{ColorToken, Contrast, Density, Theme, ThemeOptions};
use crate::focus::{bind_keys, A11y, FocusLayer, Focusable, Role, Zone};
use crate::icons::Icon;

/// The gallery's root view. Needs a [`Theme`] global and the [`crate::icons::IconAssets`]
/// source. Its switches are focusable: Tab and the arrows move between them, Enter and Space
/// toggle them, as a click does.
pub struct ThemeGallery {
    focus: FocusLayer,
}

impl ThemeGallery {
    /// Binds the focus keys and builds the gallery's focus layer.
    pub fn new(cx: &mut App) -> Self {
        bind_keys(cx);
        Self {
            focus: FocusLayer::new("gallery", cx),
        }
    }
}

/// One modifier switch: its focus id, label and what activating it does.
type Switch = (&'static str, String, fn(&mut App));

fn update_options(cx: &mut App, change: impl FnOnce(&mut ThemeOptions)) {
    let theme = Theme::global(cx);
    let mut options = *theme.options();
    change(&mut options);
    let next = theme.with_options(options);
    cx.set_reduce_motion(options.reduced_motion);
    Theme::set_global(next, cx);
    cx.refresh_windows();
}

fn switch(
    theme: &Theme,
    (id, label, toggle): Switch,
    focus: &mut FocusLayer,
    window: &Window,
    cx: &mut App,
) -> AnyElement {
    let face = styles::button(theme, ButtonVariant::Secondary, ButtonSize::Compact)
        .apply(div().flex().items_center().cursor_pointer())
        .child(label.clone());
    Focusable::new(id, Zone::Content, A11y::new(Role::Button, label), face)
        .on_activate(move |_, cx| toggle(cx))
        .build(focus, window, cx)
}

fn section(theme: &Theme, title: &str) -> Div {
    div().flex().flex_col().gap(theme.spacing(12.0)).child(
        styles::text(theme, TextRole::Heading)
            .apply(div())
            .child(title.to_owned()),
    )
}

fn swatch(theme: &Theme, token: ColorToken) -> impl IntoElement {
    let name: SharedString = token
        .css_name()
        .trim_start_matches("--crosshook-")
        .to_owned()
        .into();
    div()
        .flex()
        .items_center()
        .gap(theme.spacing(8.0))
        .w(theme.scaled(300.0))
        .child(
            div()
                .size(theme.scaled(24.0))
                .rounded(theme.scaled(6.0))
                .border(theme.scaled(1.0))
                .border_color(theme.color(ColorToken::BorderStrong))
                .bg(theme.color(token)),
        )
        .child(
            styles::text(theme, TextRole::Caption)
                .apply(div())
                .child(name),
        )
}

impl Render for ThemeGallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        Theme::sync_viewport(window, cx);
        let theme = Theme::global(cx).clone();
        let o = *theme.options();
        let switches: [Switch; 5] = [
            ("contrast", format!("Contrast: {:?}", o.contrast), |cx| {
                update_options(cx, |o| {
                    o.contrast = match o.contrast {
                        Contrast::Standard => Contrast::High,
                        Contrast::High => Contrast::Standard,
                    }
                });
            }),
            (
                "controller",
                format!("Controller mode: {}", o.controller_mode),
                |cx| {
                    update_options(cx, |o| o.controller_mode = !o.controller_mode);
                },
            ),
            (
                "motion",
                format!("Reduced motion: {}", o.reduced_motion),
                |cx| {
                    update_options(cx, |o| o.reduced_motion = !o.reduced_motion);
                },
            ),
            ("density", format!("Density: {:?}", o.density), |cx| {
                update_options(cx, |o| {
                    o.density = match o.density {
                        Density::Compact => Density::Comfortable,
                        Density::Comfortable => Density::Spacious,
                        Density::Spacious => Density::Compact,
                    }
                });
            }),
            ("scale", format!("UI scale: {:.2}", o.ui_scale), |cx| {
                update_options(cx, |o| {
                    o.ui_scale = if o.ui_scale >= 1.5 {
                        1.0
                    } else {
                        o.ui_scale + 0.25
                    }
                });
            }),
        ];
        let mut toolbar = div().flex().flex_wrap().gap(theme.spacing(8.0));
        for entry in switches {
            toolbar = toolbar.child(switch(&theme, entry, &mut self.focus, window, cx));
        }

        let text = TextRole::ALL
            .iter()
            .fold(section(&theme, "Text"), |s, &role| {
                s.child(
                    styles::text(&theme, role)
                        .apply(div())
                        .child(format!("{role:?} — The quick brown fox 0123456789")),
                )
            });
        let buttons = section(&theme, "Buttons").child(ButtonVariant::ALL.iter().fold(
            div().flex().flex_wrap().gap(theme.spacing(8.0)),
            |row, &variant| {
                row.child(
                    styles::button(&theme, variant, ButtonSize::Regular)
                        .apply(div().flex().items_center())
                        .child(format!("{variant:?}")),
                )
            },
        ));
        let tones = section(&theme, "Tones").child(Tone::ALL.iter().fold(
            div().flex().flex_wrap().gap(theme.spacing(8.0)),
            |row, &t| {
                row.child(
                    styles::tone(&theme, t)
                        .apply(div())
                        .border(theme.scaled(1.0))
                        .rounded_full()
                        .px(theme.spacing(12.0))
                        .py(theme.spacing(4.0))
                        .child(format!("{t:?}")),
                )
            },
        ));
        let surfaces = section(&theme, "Surfaces").child(SurfaceKind::ALL.iter().fold(
            div().flex().flex_wrap().gap(theme.spacing(16.0)),
            |row, &kind| {
                row.child(
                    styles::surface(&theme, kind)
                        .apply(div().w(theme.scaled(220.0)))
                        .child(
                            styles::text(&theme, TextRole::Body)
                                .apply(div())
                                .child(format!("{kind:?}")),
                        ),
                )
            },
        ));
        let icons = section(&theme, "Icons").child(Icon::ALL.iter().fold(
            div().flex().flex_wrap().gap(theme.spacing(10.0)),
            |row, &icon| {
                // Route art at row size; full banners live on the routes.
                let size = if icon.path().contains("/art/") {
                    IconSize::Lg
                } else {
                    IconSize::Md
                };
                row.child(styles::icon(&theme, icon, size, ColorToken::TextMuted))
            },
        ));
        let colors = section(&theme, "Colour tokens").child(ColorToken::ALL.iter().fold(
            div().flex().flex_wrap().gap(theme.spacing(8.0)),
            |row, &token| row.child(swatch(&theme, token)),
        ));

        let page = styles::surface(&theme, SurfaceKind::Page)
            .apply(div().id("theme-gallery").size_full().overflow_y_scroll())
            .flex()
            .flex_col()
            .gap(theme.spacing(28.0))
            .child(
                styles::text(&theme, TextRole::Title)
                    .apply(div())
                    .child("Theme gallery"),
            )
            .child(toolbar)
            .child(text)
            .child(buttons)
            .child(tones)
            .child(surfaces)
            .child(icons)
            .child(colors);
        self.focus.install(
            div().size_full().child(page),
            |gallery: &mut ThemeGallery| &mut gallery.focus,
            cx,
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui::{px, size, AppContext as _, Bounds, TestAppContext, WindowBounds, WindowOptions};

    use super::*;
    use crate::theme::LengthToken;

    /// Opens the gallery headless at `width`×`height` under `options` and draws it.
    fn draw(cx: &mut TestAppContext, options: ThemeOptions, width: f32, height: f32) -> Theme {
        cx.update(|cx| Theme::set_global(Theme::new(options), cx));
        open(cx, width, height);
        cx.update(|cx| Theme::global(cx).clone())
    }

    /// Opens one more gallery window at `width`×`height` and draws it.
    fn open(cx: &mut TestAppContext, width: f32, height: f32) -> gpui::AnyWindowHandle {
        let window = cx.update(|cx| {
            let bounds = Bounds {
                origin: gpui::Point::default(),
                size: size(px(width), px(height)),
            };
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                |_, cx| cx.new(|cx| ThemeGallery::new(cx)),
            )
            .expect("open window")
        });
        cx.run_until_parked();
        window.update(cx, |_, window, _| window.refresh()).unwrap();
        cx.run_until_parked();
        window.into()
    }

    #[gpui::test]
    fn draws_every_variant(cx: &mut TestAppContext) {
        for options in [
            ThemeOptions::default(),
            ThemeOptions {
                contrast: Contrast::High,
                ..ThemeOptions::default()
            },
            ThemeOptions {
                controller_mode: true,
                reduced_motion: true,
                density: Density::Spacious,
                ui_scale: 1.5,
                ..ThemeOptions::default()
            },
        ] {
            let theme = draw(cx, options, 1280., 800.);
            assert_eq!(*theme.options(), options);
        }
    }

    /// Two windows on different sides of a breakpoint must not take turns re-resolving the
    /// app-wide theme (each refresh would redraw the other, forever): the first window owns it.
    #[gpui::test]
    fn the_first_window_owns_the_breakpoints(cx: &mut TestAppContext) {
        let first = draw(cx, ThemeOptions::default(), 800., 700.);
        open(cx, 1600., 1000.);
        let after = cx.update(|cx| Theme::global(cx).clone());
        assert_eq!(after, first);
        assert_eq!(after.length(LengthToken::PagePadding), px(14.));
    }

    /// The switches work from the keyboard: Tab focuses the first one, Enter toggles it.
    #[gpui::test]
    fn switches_toggle_from_the_keyboard(cx: &mut TestAppContext) {
        cx.update(|cx| Theme::set_global(Theme::default(), cx));
        let window = open(cx, 1280., 800.);
        cx.simulate_keystrokes(window, "tab enter");
        cx.run_until_parked();
        let theme = cx.update(|cx| Theme::global(cx).clone());
        assert_eq!(theme.options().contrast, Contrast::High);
    }

    #[gpui::test]
    fn follows_the_window_breakpoints(cx: &mut TestAppContext) {
        let theme = draw(cx, ThemeOptions::default(), 800., 700.);
        assert_eq!(theme.length(LengthToken::PagePadding), px(14.));
    }
}
