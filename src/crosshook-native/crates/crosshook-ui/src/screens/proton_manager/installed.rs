//! The installed tools (Classic `InstalledVersionsSection.tsx`): official builds first, then
//! the newest release, with the catalog's release date and size when the tool matches a row.

use crosshook_view_model::proton_manager::{InstalledRow, ProtonManagerIntent};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::theme::styles::{self, ButtonVariant, TextRole, Tone};
use crosshook_widgets::theme::{ColorToken, LengthToken, Theme};
use gpui::{
    div, AnyElement, App, Entity, IntoElement as _, ParentElement as _, Styled as _, Window,
};

use super::controls::{button, muted, pill, release_caption, section};
use super::ProtonManagerScreen;
use crate::format::FormatLocale;

/// Focus id of an installed row's Uninstall button (by position: paths are not ids).
pub fn uninstall_id(index: usize) -> String {
    format!("proton-manager.installed.{index}.uninstall")
}

pub(super) fn build(
    screen: &Entity<ProtonManagerScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (rows, locale, busy) = {
        let s = screen.read(cx);
        (
            s.vm.installed_rows(),
            s.locale.clone(),
            s.vm.pending_uninstall().map(|p| p.tool.path.clone()),
        )
    };
    let count = rows.len();
    let body = if rows.is_empty() {
        muted(theme, "No Proton versions installed for this provider.")
    } else {
        div()
            .flex()
            .flex_col()
            .gap(theme.spacing(6.0))
            .children(rows.iter().enumerate().map(|(index, row)| {
                let this = busy.as_deref() == Some(row.tool.path.as_str());
                let target = screen.clone();
                let path = row.tool.path.clone();
                let action = button(
                    theme,
                    uninstall_id(index),
                    if this { "Uninstalling…" } else { "Uninstall" },
                    ButtonVariant::Ghost,
                    busy.is_some(),
                )
                .on_activate(move |_, cx| {
                    let path = path.clone();
                    target.update(cx, |s, cx| s.send(ProtonManagerIntent::Uninstall(path), cx));
                })
                .build(focus, window, cx);
                item(theme, &locale, row, action)
            }))
            .into_any_element()
    };
    section(theme, "Installed versions", Some(count), Vec::new(), body)
}

fn item(
    theme: &Theme,
    locale: &FormatLocale,
    row: &InstalledRow,
    action: AnyElement,
) -> AnyElement {
    let caption = release_caption(locale, row.published_at.as_deref(), row.asset_size);
    let mut headline = div()
        .flex()
        .items_center()
        .gap(theme.spacing(8.0))
        .child(
            styles::text(theme, TextRole::Body)
                .apply(div())
                .truncate()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(row.tool.name.clone()),
        )
        .child(
            styles::text(theme, TextRole::Muted)
                .apply(div())
                .child(row.provider.unwrap_or("unknown").to_owned()),
        )
        .child(pill(theme, Tone::Success, "Installed"));
    if row.tool.is_official {
        headline = headline.child(pill(theme, Tone::Accent, "Official"));
    }
    let info = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(headline)
        .children(caption.map(|caption| {
            styles::text(theme, TextRole::Caption)
                .apply(div())
                .child(caption)
        }));
    div()
        .flex()
        .items_center()
        .gap(theme.spacing(12.0))
        .px(theme.spacing(12.0))
        .py(theme.spacing(8.0))
        .rounded(theme.length(LengthToken::RadiusMd))
        .bg(theme.color(ColorToken::Surface))
        .child(info)
        .child(action)
        .into_any_element()
}
