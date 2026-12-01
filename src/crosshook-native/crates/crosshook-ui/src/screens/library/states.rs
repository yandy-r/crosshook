//! The page body: placeholder tiles while loading, the first-load error, the empty library,
//! "no matches", or the grid or list (with the load-error banner after a failed reload).

use crosshook_view_model::library::{LibraryIntent, LibraryViewMode, LoadState};
use crosshook_widgets::focus::{A11y, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::icons::Icon;
use crosshook_widgets::overlay::{Overlays, Tooltip};
use crosshook_widgets::r#virtual::{ActivateItem, ItemContext, VirtualList, VirtualListState};
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, IconSize, TextRole};
use crosshook_widgets::theme::{ColorToken, LengthToken, Theme};
use gpui::{
    div, AnyElement, App, Entity, InteractiveElement as _, IntoElement as _, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window,
};

use super::actions::{ToggleFavoriteAtCursor, LIBRARY_CONTEXT};
use super::card::{self, Tile};
use super::{grid, list, DetailTab, LibraryScreen, CARD_ASPECT, LIST_ROW_HEIGHT};
use crate::media::{cover_placeholder, with_prefetch, PlaceholderMotion, TextureSize};

/// Focus id of the Retry button (first-load error and reload banner).
pub const RETRY_ID: &str = "library.retry";
/// Placeholder tiles drawn while the first load runs.
const PLACEHOLDER_TILES: usize = 12;

pub(super) fn body(
    screen: &Entity<LibraryScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (load_state, mode, len, no_profiles, error) = {
        let vm = &screen.read(cx).vm;
        (
            vm.load_state(),
            vm.view_mode(),
            vm.visible_len(),
            vm.has_no_profiles(),
            vm.load_error().map(|e| e.message.clone()),
        )
    };
    match load_state {
        LoadState::Loading => placeholders(theme, mode),
        LoadState::Failed => {
            let message = error.unwrap_or_default();
            notice(
                screen,
                theme,
                focus,
                window,
                cx,
                "Your library could not be loaded",
                &message,
            )
        }
        LoadState::Loaded => {
            let list = if len == 0 && no_profiles {
                let overlays = screen.read(cx).overlays.clone();
                empty_library(theme, &overlays, focus, window, cx)
            } else if len == 0 {
                message(theme, "No games match your search or filters.")
            } else {
                items(screen, theme, mode, focus, window, cx)
            };
            // A failed reload keeps what was shown, with the error and a retry above it.
            match error {
                Some(error) => div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .gap(theme.spacing(12.0))
                    .child(banner(screen, theme, focus, window, cx, &error))
                    .child(div().flex_1().min_h_0().child(list))
                    .into_any_element(),
                None => list,
            }
        }
    }
}

/// The grid or list, with the Library keys around it and covers requested for its window.
fn items(
    screen: &Entity<LibraryScreen>,
    theme: &Theme,
    mode: LibraryViewMode,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let scale = window.scale_factor();
    screen.update(cx, |s, _| s.sync_geometry(theme));
    let (state, size, id, label) = {
        let s = screen.read(cx);
        let state = s.list_state().clone();
        state.set_count(s.vm.visible_len());
        // The cursor is an index, the selection a name: after a search, filter, sort or reload
        // put the cursor back on the selected card while it is listed.
        if let Some(index) = s.vm.selected_index() {
            if state.cursor() != Some(index) {
                state.set_cursor(Some(index));
            }
        }
        match mode {
            LibraryViewMode::Grid => (
                state,
                grid::texture_size(theme, scale),
                grid::GRID_ID,
                "Games",
            ),
            LibraryViewMode::List => (
                state,
                list::texture_size(theme, scale),
                list::LIST_ID,
                "Games",
            ),
        }
    };
    want_covers(screen, &state, size, cx);

    let render = {
        let screen = screen.clone();
        let theme = theme.clone();
        move |ctx: ItemContext, _: &mut Window, cx: &mut App| -> AnyElement {
            let Some(tile) = Tile::read(&screen, ctx.index, size, cx) else {
                return div().into_any_element();
            };
            match mode {
                LibraryViewMode::Grid => grid::card(&theme, &screen, &tile, cx),
                LibraryViewMode::List => list::row(&theme, &screen, &tile, cx),
            }
        }
    };
    let select = screen.clone();
    let element = VirtualList::new(id, label, &state, render)
        .on_cursor(move |index, _, _, cx| {
            select.update(cx, |s, cx| {
                let name = s.vm.visible_at(index).map(|card| card.name.clone());
                if name.is_some() {
                    s.send(LibraryIntent::Select(name), cx);
                }
            });
        })
        // A new window of items: draw again so its covers are requested.
        .on_visible_range(|_, window, _| window.refresh())
        .build(focus, window, cx);

    let (activate, favorite) = (screen.clone(), screen.clone());
    let (activate_state, favorite_state) = (state.clone(), state);
    div()
        .size_full()
        .key_context(LIBRARY_CONTEXT)
        .on_action(move |_: &ActivateItem, window, cx| {
            if let Some(name) = cursor_card(&activate, &activate_state, cx) {
                super::open_detail(&activate, &name, DetailTab::Overview, window, cx);
            }
        })
        .on_action(move |_: &ToggleFavoriteAtCursor, _, cx| {
            if let Some(name) = cursor_card(&favorite, &favorite_state, cx) {
                favorite.update(cx, |s, cx| s.send(LibraryIntent::ToggleFavorite(name), cx));
            }
        })
        .child(element)
        .into_any_element()
}

/// The card under the cursor, which becomes the selection, so a key acts on the card the
/// inspector shows.
fn cursor_card(
    screen: &Entity<LibraryScreen>,
    state: &VirtualListState,
    cx: &mut App,
) -> Option<String> {
    let index = state.cursor()?;
    let name = screen
        .read(cx)
        .vm
        .visible_at(index)
        .map(|card| card.name.clone())?;
    let selected = Some(name.clone());
    screen.update(cx, |s, cx| s.send(LibraryIntent::Select(selected), cx));
    Some(name)
}

/// Asks the cover cache for the last frame's window plus one row each side: one request set
/// per window, never one per card. Cancels loads that scrolled away.
fn want_covers(
    screen: &Entity<LibraryScreen>,
    state: &VirtualListState,
    size: TextureSize,
    cx: &mut App,
) {
    let (keys, covers) = {
        let s = screen.read(cx);
        let len = s.vm.visible_len();
        let range = with_prefetch(state.visible_range(), state.columns(), len);
        let keys: Vec<_> = range
            .filter_map(|index| s.vm.visible_at(index))
            .filter_map(|card| card::cover_key(card, size))
            .collect();
        (keys, s.covers.clone())
    };
    covers.update(cx, |covers, cx| covers.want(keys, cx));
}

/// Static placeholder tiles (or rows) while the first load runs (M1-44 animates them later).
fn placeholders(theme: &Theme, mode: LibraryViewMode) -> AnyElement {
    let motion = PlaceholderMotion::Static;
    let tiles = (0..PLACEHOLDER_TILES).map(|index| {
        let id = gpui::ElementId::NamedInteger("library.placeholder".into(), index as u64);
        let tile = div()
            .rounded(theme.length(LengthToken::RadiusMd))
            .overflow_hidden()
            .child(cover_placeholder(id, motion, theme));
        match mode {
            LibraryViewMode::Grid => {
                let width = theme.length(LengthToken::LibraryCardWidth);
                tile.w(width).h(width * CARD_ASPECT)
            }
            LibraryViewMode::List => tile.w_full().h(theme.scaled(LIST_ROW_HEIGHT)),
        }
    });
    div()
        .id("library.loading")
        .aria_label("Loading games")
        .size_full()
        .overflow_hidden()
        .flex()
        .flex_wrap()
        .content_start()
        .gap(theme.length(LengthToken::LibraryGridGap))
        .children(tiles)
        .into_any_element()
}

fn message(theme: &Theme, text: &'static str) -> AnyElement {
    styles::text(theme, TextRole::Muted)
        .apply(div())
        .p(theme.spacing(24.0))
        .child(text)
        .into_any_element()
}

/// "Add your first game" (Classic `crosshook-library-empty`).
fn empty_library(
    theme: &Theme,
    overlays: &Overlays,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let buttons = [
        ("library.empty.add-game", "Add game", ButtonVariant::Primary),
        (
            "library.empty.import-steam",
            "Import from Steam",
            ButtonVariant::Secondary,
        ),
    ]
    .map(|(id, label, variant)| {
        let face = styles::button(theme, variant, ButtonSize::Regular)
            .apply(div())
            .flex()
            .items_center()
            .opacity(0.5)
            .child(label);
        let control = Focusable::new(id, Zone::Content, A11y::new(Role::Button, label), face)
            .disabled(true)
            .build(focus, window, cx);
        Tooltip::new(format!("{id}.tooltip"), super::toolbar::NOT_PORTED).wrap(overlays, control)
    });
    div()
        .p(theme.spacing(24.0))
        .flex()
        .flex_col()
        .gap(theme.spacing(12.0))
        .child(
            styles::text(theme, TextRole::Heading)
                .apply(div())
                .child("Add your first game"),
        )
        .child(styles::text(theme, TextRole::Muted).apply(div()).child(
            "CrossHook builds your library from saved game profiles. Add a game profile to \
             choose its executable, runner, trainer, and artwork.",
        ))
        .child(div().flex().gap(theme.spacing(8.0)).children(buttons))
        .into_any_element()
}

fn retry(
    screen: &Entity<LibraryScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let face = styles::button(theme, ButtonVariant::Secondary, ButtonSize::Compact)
        .apply(div())
        .flex()
        .items_center()
        .gap(theme.spacing(6.0))
        .child(styles::icon(
            theme,
            Icon::RefreshCw,
            IconSize::Sm,
            ColorToken::Text,
        ))
        .child("Retry");
    let target = screen.clone();
    Focusable::new(
        RETRY_ID,
        Zone::Content,
        A11y::new(Role::Button, "Retry"),
        face,
    )
    .on_activate(move |_, cx| {
        target.update(cx, |s, cx| s.send(LibraryIntent::Refresh, cx));
    })
    .build(focus, window, cx)
}

/// The first load failed: what went wrong and a retry.
fn notice(
    screen: &Entity<LibraryScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
    title: &'static str,
    detail: &str,
) -> AnyElement {
    div()
        .p(theme.spacing(24.0))
        .flex()
        .flex_col()
        .gap(theme.spacing(12.0))
        .child(
            styles::text(theme, TextRole::Heading)
                .apply(div())
                .child(title),
        )
        .child(
            styles::text(theme, TextRole::Muted)
                .apply(div())
                .child(detail.to_owned()),
        )
        .child(div().flex().child(retry(screen, theme, focus, window, cx)))
        .into_any_element()
}

/// A reload failed: the last list stays, with this banner above it.
fn banner(
    screen: &Entity<LibraryScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
    error: &str,
) -> AnyElement {
    div()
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
                .child(format!("The library could not be refreshed: {error}")),
        )
        .child(retry(screen, theme, focus, window, cx))
        .into_any_element()
}
