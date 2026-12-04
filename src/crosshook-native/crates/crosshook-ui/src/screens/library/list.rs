//! List rows (Classic `LibraryListRow.tsx`): thumbnail, favorite badge, game and profile name,
//! and the details, Launch, favorite and edit buttons.

use crosshook_widgets::icons::Icon;
use crosshook_widgets::theme::styles::{self, IconSize, TextRole};
use crosshook_widgets::theme::{ColorToken, LengthToken, Theme};
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, Entity, IntoElement as _,
    ParentElement as _, Styled as _,
};

use super::card::{self, Tile};
use super::{LibraryScreen, CARD_ASPECT};
use crate::media::TextureSize;

/// Focus id of the list.
pub const LIST_ID: &str = "library.list";

/// Thumbnail width, in logical pixels.
const THUMB_WIDTH: f32 = 40.0;

/// The size list thumbnails are decoded at.
pub(super) fn texture_size(theme: &Theme, scale_factor: f32) -> TextureSize {
    let width = f32::from(theme.scaled(THUMB_WIDTH));
    TextureSize::from_layout(width, width * CARD_ASPECT, scale_factor)
}

/// One list row.
pub(super) fn row(
    theme: &Theme,
    screen: &Entity<LibraryScreen>,
    tile: &Tile,
    cx: &App,
) -> AnyElement {
    let game_name = if tile.card.game_name.is_empty() {
        "Unnamed Game".to_owned()
    } else {
        tile.card.game_name.clone()
    };
    let thumb = div()
        .flex_none()
        .w(theme.scaled(THUMB_WIDTH))
        .h(theme.scaled(THUMB_WIDTH * CARD_ASPECT))
        .rounded(theme.scaled(4.0))
        .overflow_hidden()
        .child(card::cover(theme, tile, cx, 14.0));
    let info = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(
            styles::text(theme, TextRole::Body)
                .apply(div())
                .truncate()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(game_name),
        )
        .child(
            styles::text(theme, TextRole::Muted)
                .apply(div())
                .truncate()
                .child(tile.card.name.clone()),
        );
    let body = div()
        .size_full()
        .flex()
        .items_center()
        .gap(theme.spacing(12.0))
        .px(theme.spacing(12.0))
        .rounded(theme.length(LengthToken::RadiusMd))
        .bg(theme.color(ColorToken::Surface))
        .child(thumb)
        .when(tile.card.is_favorite, |el| {
            el.child(styles::icon(
                theme,
                Icon::HeartFilled,
                IconSize::Sm,
                ColorToken::Accent,
            ))
        })
        .child(info)
        .children(card::version_badge(theme, tile))
        .child(
            div()
                .flex()
                .items_center()
                .gap(theme.spacing(6.0))
                .child(card::details_button(theme, screen, tile, cx))
                .child(card::launch_button(theme, screen, tile, cx))
                .child(card::heart(theme, screen, tile, cx))
                .child(card::edit_button(theme, screen, tile, cx)),
        );
    let body = card::selection_border(body, theme, tile.selected);
    card::on_double_click(body, screen, &tile.card.name).into_any_element()
}
