//! Grid cards (Classic `LibraryCard.tsx`): cover art, the favorite heart, the version badge,
//! and a footer with the title (when there is no art) and the details, Launch and edit buttons.

use crosshook_widgets::theme::styles::{self, TextRole};
use crosshook_widgets::theme::{ColorToken, LengthToken, Theme};
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, Entity, InteractiveElement as _,
    IntoElement as _, ParentElement as _, Styled as _,
};

use super::card::{self, Tile};
use super::{LibraryScreen, CARD_ASPECT};
use crate::media::{packed_size, TextureSize};

/// Focus id of the grid.
pub const GRID_ID: &str = "library.grid";

/// The size grid covers are decoded at: 1.25x to 1.5x the minimum card, so cells stretched
/// by the column fit stay sharp with four or more columns (narrower panes may upscale a
/// little), and one key per card whatever the window width. Within that
/// range it is the size that packs gpui's atlas pages best (YAN-2850): 240x320 device pixels
/// at scale 1 holds half the atlas memory of the 285x380 that 1.5x alone gives.
pub(super) fn texture_size(theme: &Theme, scale_factor: f32) -> TextureSize {
    let card = f32::from(theme.length(LengthToken::LibraryCardWidth));
    let device_width =
        |factor: f32| TextureSize::from_layout(card * factor, card * factor, scale_factor).width();
    packed_size(device_width(1.25), device_width(1.5), CARD_ASPECT)
}

/// One grid card.
pub(super) fn card(
    theme: &Theme,
    screen: &Entity<LibraryScreen>,
    tile: &Tile,
    cx: &App,
) -> AnyElement {
    let pad = theme.spacing(10.0);
    let badge = card::version_badge(theme, tile);
    // Leave room below the art when there is a badge, so the status cannot cover its title.
    let has_badge = badge.is_some();
    let footer = div()
        .when(!has_badge, |el| el.absolute().left_0().right_0().bottom_0())
        .p(pad)
        .flex()
        .flex_col()
        .gap(theme.spacing(8.0))
        .bg(theme.color(ColorToken::LibraryCardControlSurface))
        .when(!card::has_media(tile), |el| {
            el.child(
                styles::text(theme, TextRole::Body)
                    .apply(div())
                    .truncate()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(card::display_name(&tile.card).to_owned()),
            )
        })
        .children(badge.map(gpui::Styled::self_start))
        .child(
            div()
                .flex()
                .items_center()
                .gap(theme.spacing(6.0))
                .child(card::details_button(theme, screen, tile, cx))
                .child(
                    card::launch_button(theme, screen, tile, cx)
                        .flex_1()
                        .justify_center(),
                )
                .child(card::edit_button(theme, screen, tile, cx)),
        );
    let body = div()
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .overflow_hidden()
        .rounded(theme.length(LengthToken::RadiusMd))
        .bg(theme.color(ColorToken::Surface))
        .child(
            div()
                .debug_selector({
                    let index = tile.index;
                    move || format!("library.grid.cover.{index}")
                })
                .when(has_badge, |el| el.flex_1().min_h_0().overflow_hidden())
                .when(!has_badge, |el| el.absolute().size_full())
                .child(card::cover(theme, tile, cx, 28.0)),
        )
        .child(
            div()
                .absolute()
                .top(pad)
                .right(pad)
                .child(card::heart(theme, screen, tile, cx)),
        )
        .child(footer);
    let body = card::selection_border(body, theme, tile.selected);
    card::on_double_click(body, screen, &tile.card.name).into_any_element()
}
