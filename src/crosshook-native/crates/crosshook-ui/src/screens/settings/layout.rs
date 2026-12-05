//! Page layout for Settings: the section nav, banners and save
//! chips (extracted from `mod` to keep each file near the cap).

use crosshook_view_model::settings::{PageIntent, SectionSave, SettingsSection};
use crosshook_widgets::focus::{A11y, FocusId, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::icons::Icon;
use crosshook_widgets::parts::observed;
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, IconSize, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, Context, Div, Entity,
    InteractiveElement as _, IntoElement as _, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window,
};

use super::{nav_focus_id, section_icon, RestartFn, SettingsScreen};

pub fn build(
    screen: &Entity<SettingsScreen>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let viewport_w = f32::from(window.viewport_size().width);
    let section = screen.read(cx).vm.section();
    let nav = nav_build(screen, &theme, section, viewport_w, focus, window, cx);
    let content = section_build(screen, &theme, focus, window, cx);
    // Deck width: nav on top; desk: nav on the left (YAN-853 shell).
    if viewport_w < 1100.0 {
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(theme.spacing(12.0))
            .child(nav)
            .child(div().flex_1().min_h_0().child(content))
            .into_any_element()
    } else {
        div()
            .size_full()
            .flex()
            .gap(theme.spacing(16.0))
            .child(nav)
            .child(div().flex_1().min_w_0().child(content))
            .into_any_element()
    }
}

fn nav_build(
    screen: &Entity<SettingsScreen>,
    theme: &Theme,
    section: SettingsSection,
    viewport_w: f32,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let wide = viewport_w >= 1100.0;
    let mut list = div().flex().gap(theme.spacing(4.0));
    list = if wide {
        list.flex_col().w(theme.spacing(200.0)).flex_none()
    } else {
        list.flex_row().flex_wrap()
    };
    for entry in SettingsSection::ALL {
        let selected = *entry == section;
        let id = nav_focus_id(*entry);
        let face = div()
            .flex()
            .items_center()
            .gap(theme.spacing(8.0))
            .when(selected, |face| face.bg(theme.color(ColorToken::Surface)))
            .child(styles::icon(
                theme,
                section_icon(*entry),
                IconSize::Sm,
                if selected {
                    ColorToken::Accent
                } else {
                    ColorToken::TextSubtle
                },
            ))
            .child(entry.title());
        let target = screen.downgrade();
        let entry = *entry;
        let item = Focusable::new(
            FocusId::from(id),
            Zone::Content,
            A11y::new(Role::Button, entry.title()).selected(selected),
            face,
        )
        .on_activate(move |window, cx| {
            target
                .update(cx, |view, cx| view.select_section(entry, window, cx))
                .ok();
        })
        .build(focus, window, cx);
        list = list.child(item);
    }
    list.into_any_element()
}

fn section_build(
    screen: &Entity<SettingsScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    screen.update(cx, |view, cx| {
        view.start(cx);
        let section = view.vm.section();
        let mut col = div().flex().flex_col().gap(theme.spacing(12.0));
        if let Some(error) = view.vm.load_error().map(ToOwned::to_owned) {
            let message = format!(
                "Settings could not be loaded: {error}. Showing defaults; the file was not changed."
            );
            col = col.child(observed(
                banner(theme, Icon::TriangleAlert, message.clone())
                    .id("settings.load-error")
                    .role(gpui::Role::Alert)
                    .aria_label(message),
            ));
        }
        if view.vm.restart_needed() {
            let restart = view.restart.clone();
            col = col.child(restart_banner(theme, view, restart, focus, window, cx));
        }
        if let Some(notice) = view.vm.notice().map(ToOwned::to_owned) {
            col = col.child(banner(theme, Icon::Info, notice));
        }
        let body = match section {
            SettingsSection::General => view.general_section(theme, focus, window, cx),
            SettingsSection::Runner => view.runner_section(theme, focus, window, cx),
            SettingsSection::ProtonDefaults => {
                view.proton_defaults_section(theme, focus, window, cx)
            }
            SettingsSection::Appearance => view.appearance_section(theme, focus, window, cx),
            SettingsSection::Accessibility => view.accessibility_section(theme, focus, window, cx),
            SettingsSection::PrefixDeps => view.prefix_deps_section(theme, focus, window, cx),
            SettingsSection::Profiles => view.profiles_section(theme, focus, window, cx),
            SettingsSection::SteamGridDb => view.steamgriddb_section(theme, focus, window, cx),
            SettingsSection::Advanced => view.advanced_section(theme, focus, window, cx),
            SettingsSection::StorageHealth => view.prefix_storage_section(theme, focus, window, cx),
            SettingsSection::DiagnosticExport => view.diagnostics_section(theme, focus, window, cx),
            SettingsSection::ManageLaunchers => view.launchers_section(theme, focus, window, cx),
        };
        col = col.child(body);
        let scroll = view.scroll.clone();
        div()
            .id("settings.scroll")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .child(col)
            .into_any_element()
    })
}

fn banner(theme: &Theme, icon: Icon, text: String) -> Div {
    div()
        .flex()
        .items_center()
        .gap(theme.spacing(8.0))
        .child(styles::icon(theme, icon, IconSize::Sm, ColorToken::Warning))
        .child(
            styles::text(theme, TextRole::Body)
                .apply(div())
                .flex_1()
                .child(SharedString::from(text)),
        )
}

fn restart_banner(
    theme: &Theme,
    view: &SettingsScreen,
    restart: Option<RestartFn>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut Context<SettingsScreen>,
) -> AnyElement {
    let override_note = if view.vm.snapshot().renderer.source.overrides_settings() {
        " A renderer override (flag or CROSSHOOK_RENDERER) is active and wins over the saved value."
    } else {
        ""
    };
    let text =
        format!("Restart CrossHook to apply the renderer or profiles directory.{override_note}");
    let mut row = div()
        .flex()
        .items_center()
        .gap(theme.spacing(8.0))
        .child(styles::icon(
            theme,
            Icon::TriangleAlert,
            IconSize::Sm,
            ColorToken::Warning,
        ))
        .child(
            styles::text(theme, TextRole::Body)
                .apply(div())
                .flex_1()
                .child(SharedString::from(text)),
        );
    if let Some(restart) = restart {
        let face = styles::button(theme, ButtonVariant::Primary, ButtonSize::Compact)
            .apply(div().id("button-face"), true)
            .flex()
            .items_center()
            .justify_center()
            .child("Restart now");
        let button = Focusable::new(
            FocusId::from("settings.restart"),
            Zone::Content,
            A11y::new(Role::Button, "Restart now"),
            face,
        )
        .on_activate(move |_, cx| restart(cx))
        .build(focus, window, cx);
        row = row.child(button);
    }
    row.into_any_element()
}

/// Save-status line for one section (Saving / Saved / error + Retry).
pub(super) fn save_chip(
    view: &SettingsScreen,
    theme: &Theme,
    section: SettingsSection,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut Context<SettingsScreen>,
) -> Option<AnyElement> {
    match view.vm.save_state(section) {
        SectionSave::Idle => None,
        SectionSave::Saving => Some(
            styles::text(theme, TextRole::Caption)
                .apply(div())
                .child("Saving…")
                .into_any_element(),
        ),
        SectionSave::Saved => Some(
            styles::text(theme, TextRole::Caption)
                .apply(div())
                .child("Saved")
                .into_any_element(),
        ),
        SectionSave::Failed(message) => {
            let target = cx.weak_entity();
            let face = styles::button(theme, ButtonVariant::Secondary, ButtonSize::Compact)
                .apply(div().id("button-face"), true)
                .flex()
                .items_center()
                .justify_center()
                .child("Retry");
            let retry = Focusable::new(
                FocusId::from(format!("settings.{}.retry", section.id())),
                Zone::Content,
                A11y::new(Role::Button, "Retry save"),
                face,
            )
            .on_activate(move |_, cx| {
                target
                    .update(cx, |view, cx| {
                        view.dispatch(PageIntent::RetrySave(section), cx);
                    })
                    .ok();
            })
            .build(focus, window, cx);
            Some(
                div()
                    .flex()
                    .items_center()
                    .gap(theme.spacing(8.0))
                    .child(
                        styles::text(theme, TextRole::Caption)
                            .apply(div())
                            .child(SharedString::from(format!("Not saved: {message}"))),
                    )
                    .child(retry)
                    .into_any_element(),
            )
        }
    }
}
