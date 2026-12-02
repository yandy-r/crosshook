//! The installed tools (Classic `InstalledVersionsSection.tsx`): official builds first, then
//! the newest release, with the catalog's release date and size when the tool matches a row.

use crosshook_view_model::proton_manager::InstalledRow;
use crosshook_widgets::theme::styles::{self, TextRole, Tone};
use crosshook_widgets::theme::{ColorToken, LengthToken, Theme};
use gpui::{div, AnyElement, App, Entity, IntoElement as _, ParentElement as _, Styled as _};

use super::controls::{muted, pill, release_caption, section};
use super::ProtonManagerScreen;
use crate::format::FormatLocale;

pub(super) fn build(
    screen: &Entity<ProtonManagerScreen>,
    theme: &Theme,
    cx: &mut App,
) -> AnyElement {
    let (rows, locale) = {
        let s = screen.read(cx);
        (s.vm.installed_rows(), s.locale.clone())
    };
    let count = rows.len();
    let body = if rows.is_empty() {
        muted(theme, "No Proton versions installed for this provider.")
    } else {
        div()
            .flex()
            .flex_col()
            .gap(theme.spacing(6.0))
            .children(rows.iter().map(|row| item(theme, &locale, row)))
            .into_any_element()
    };
    section(theme, "Installed versions", Some(count), Vec::new(), body)
}

fn item(theme: &Theme, locale: &FormatLocale, row: &InstalledRow) -> AnyElement {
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
    div()
        .flex()
        .flex_col()
        .px(theme.spacing(12.0))
        .py(theme.spacing(8.0))
        .rounded(theme.length(LengthToken::RadiusMd))
        .bg(theme.color(ColorToken::Surface))
        .child(headline)
        .children(caption.map(|caption| {
            styles::text(theme, TextRole::Caption)
                .apply(div())
                .child(caption)
        }))
        .into_any_element()
}
