//! The page body: placeholder tiles while loading, the first-load error, the empty library,
//! "no matches", or the grid or list (with the load-error banner after a failed reload).

use crosshook_view_model::library::{LibraryIntent, LibraryViewMode, LoadState};
use crosshook_widgets::focus::{A11y, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::icons::Icon;
use crosshook_widgets::overlay::{AnchorTarget, OpenContextMenu, Overlays, CONTEXT_MENU_CONTEXT};
use crosshook_widgets::r#virtual::{ActivateItem, ItemContext, VirtualList, VirtualListState};
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, IconSize, TextRole};
use crosshook_widgets::theme::{ColorToken, LengthToken, Theme};
use gpui::{
    canvas, div, prelude::FluentBuilder as _, AnyElement, App, Entity, InteractiveElement as _,
    IntoElement as _, MouseButton, ParentElement as _, StatefulInteractiveElement as _,
    Styled as _, Window,
};

use super::actions::{ToggleFavoriteAtCursor, LIBRARY_CONTEXT};
use super::card::{self, Tile};
use super::toolbar::entry_button;
use super::{grid, list, menu, AddGameFn, DetailTab, LibraryScreen, CARD_ASPECT, LIST_ROW_HEIGHT};
use crate::media::{cover_placeholder, with_prefetch, PlaceholderMotion, TextureSize};
use std::{cell::Cell, rc::Rc};

/// Focus id of the Retry button (first-load error and reload banner).
pub const RETRY_ID: &str = "library.retry";
/// Debug selector of the card or row under the cursor, other than the first (that one keeps
/// `library.first-card`): headless tests read its drawn bounds.
#[cfg(any(debug_assertions, test))]
pub(super) const CURSOR_CARD: &str = "library.cursor-card";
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
                let (overlays, add_game) = {
                    let screen = screen.read(cx);
                    (screen.overlays.clone(), screen.add_game.clone())
                };
                let import_steam =
                    super::steam_import::open_action(screen, EMPTY_IMPORT_STEAM_ID, cx);
                empty_library(theme, &overlays, add_game, import_steam, focus, window, cx)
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
    want_covers(screen, &state, mode, size, cx);

    let anchor = Rc::new(Cell::new(None));
    let list_bounds = Rc::new(Cell::new(None));
    let handle = focus.handle(&id.into(), cx);
    let render = {
        let screen = screen.clone();
        let theme = theme.clone();
        let state = state.clone();
        let anchor = anchor.clone();
        move |ctx: ItemContext, _: &mut Window, cx: &mut App| -> AnyElement {
            let Some(tile) = Tile::read(&screen, ctx.index, mode, size, cx) else {
                return div().into_any_element();
            };
            let rendered_name = tile.card.name.clone();
            let name = card::display_name(&tile.card);
            let item_label = match tile.card.version {
                Some(status) => format!("{name}, {}", status.label()),
                None => name.to_owned(),
            };
            let item_key = card::item_key(ctx.index);
            let item_selected = tile.selected;
            let item_count = screen.read(cx).vm.visible_len();
            let tiles = &screen.read(cx).tiles;
            let content = tiles.clone().draw(&screen, &theme, mode, tile, cx);
            let initial = state.cursor().is_none();
            let (screen, state, handle) = (screen.clone(), state.clone(), handle.clone());
            let activate_screen = screen.clone();
            let activate_name = rendered_name.clone();
            let mut item = div()
                .id(gpui::ElementId::Name(item_key.clone().into()))
                .relative()
                .size_full()
                .role(gpui::Role::ListItem)
                .aria_label(item_label)
                .aria_selected(item_selected)
                .aria_position_in_set(ctx.index + 1)
                .aria_size_of_set(item_count)
                .when(
                    ctx.focused,
                    gpui::StatefulInteractiveElement::aria_active_descendant,
                )
                .on_a11y_action(gpui::AccessibleAction::Click, move |_, window, cx| {
                    let stale = {
                        let view = activate_screen.read(cx);
                        view.vm
                            .visible_at(ctx.index)
                            .is_none_or(|card| card.name != activate_name)
                            || view.overlays.depth(cx) > 0
                    };
                    if stale {
                        return;
                    }
                    activate_screen.update(cx, |screen, cx| {
                        screen.send(LibraryIntent::Select(Some(activate_name.clone())), cx);
                    });
                    super::open_detail(
                        &activate_screen,
                        &activate_name,
                        DetailTab::Overview,
                        window,
                        cx,
                    );
                })
                .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                    // A queued pointer event belongs to the card the user saw.
                    let view = screen.read(cx);
                    if view
                        .vm
                        .visible_at(ctx.index)
                        .is_none_or(|card| card.name != rendered_name)
                        || view.overlays.depth(cx) > 0
                    {
                        return;
                    }
                    handle.focus(window, cx);
                    menu::open(
                        &screen,
                        &state,
                        ctx.index,
                        AnchorTarget::Point {
                            x: event.position.x.as_f32(),
                            y: event.position.y.as_f32(),
                        },
                        cx,
                    );
                    cx.stop_propagation();
                })
                .child(content);
            #[cfg(debug_assertions)]
            if ctx.index == 0 {
                item = item.debug_selector(|| "library.first-card".into());
            } else if ctx.cursor {
                item = item.debug_selector(|| CURSOR_CARD.into());
            }
            if ctx.cursor || (ctx.index == 0 && initial) {
                let anchor = anchor.clone();
                // Pinned to the item's origin: an absolute child without insets sits at its
                // static position, after the card content, one item height too low (YAN-2800).
                item = item.child(
                    canvas(
                        move |bounds, _, _| anchor.set(Some((ctx.index, rect(bounds)))),
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                );
            }
            #[cfg(any(test, feature = "test-support"))]
            crosshook_widgets::a11y::snapshot::record_element(
                item_key,
                Some(id.to_owned()),
                &item,
                ctx.focused,
                cx,
            );
            item.into_any_element()
        }
    };
    let select = screen.clone();
    let visible = screen.downgrade();
    let element = VirtualList::new(id, label, &state, render)
        .cursor_notifies_view()
        .on_cursor(move |index, _, _, cx| {
            select.update(cx, |s, cx| {
                let name = s.vm.visible_at(index).map(|card| card.name.clone());
                if name.is_some() {
                    s.send(LibraryIntent::Select(name), cx);
                }
            });
        })
        // A new window of items: draw again so its covers are requested.
        .on_visible_range(move |_, _, cx| {
            visible.update(cx, |_, cx| cx.notify()).ok();
        })
        .build(focus, window, cx);

    let (activate, favorite, context_menu) = (screen.clone(), screen.clone(), screen.clone());
    let menu_state = state.clone();
    let keyboard_bounds = list_bounds.clone();
    let (activate_state, favorite_state) = (state.clone(), state);
    div()
        .size_full()
        .relative()
        .key_context(format!("{LIBRARY_CONTEXT} {CONTEXT_MENU_CONTEXT}").as_str())
        .on_action(move |_: &OpenContextMenu, _, cx| {
            let index = menu_state.cursor().unwrap_or(0);
            let bounds = anchor
                .get()
                .filter(|(i, _)| *i == index)
                .map(|(_, rect)| rect)
                .or_else(|| keyboard_bounds.get());
            if let Some(bounds) = bounds {
                menu::open(
                    &context_menu,
                    &menu_state,
                    index,
                    AnchorTarget::Rect(bounds),
                    cx,
                );
            }
        })
        .child(
            canvas(
                move |bounds, _, _| list_bounds.set(Some(rect(bounds))),
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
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
    mode: LibraryViewMode,
    size: TextureSize,
    cx: &mut App,
) {
    let (keys, covers) = {
        let s = screen.read(cx);
        let len = s.vm.visible_len();
        let range = with_prefetch(state.visible_range(), state.columns(), len);
        s.tiles.retain(s.vm.view_mode(), range.clone());
        let keys: Vec<_> = range
            .filter_map(|index| s.vm.visible_at(index))
            .filter_map(|card| card::cover_key(card, mode, size))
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

/// Focus id of the empty library's Import from Steam button.
pub(super) const EMPTY_IMPORT_STEAM_ID: &str = "library.empty.import-steam";

/// "Add your first game" (Classic `crosshook-library-empty`).
fn empty_library(
    theme: &Theme,
    overlays: &Overlays,
    add_game: Option<AddGameFn>,
    import_steam: Option<AddGameFn>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let buttons = [
        (
            "library.empty.add-game",
            "Add game",
            ButtonVariant::Primary,
            add_game,
        ),
        (
            EMPTY_IMPORT_STEAM_ID,
            "Import from Steam",
            ButtonVariant::Secondary,
            import_steam,
        ),
    ]
    .map(|(id, label, variant, action)| {
        entry_button(
            id, label, variant, action, overlays, theme, focus, window, cx,
        )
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
        .apply(div().id("button-face"), true)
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

fn rect(bounds: gpui::Bounds<gpui::Pixels>) -> crosshook_widgets::focus::Rect {
    crosshook_widgets::focus::Rect::new(
        bounds.origin.x.as_f32(),
        bounds.origin.y.as_f32(),
        bounds.size.width.as_f32(),
        bounds.size.height.as_f32(),
    )
}
