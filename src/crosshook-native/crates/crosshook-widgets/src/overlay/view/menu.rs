//! The menu and popover surfaces: a raised surface placed next to an anchor.
//!
//! The host draws one of these per open menu or popover inside `deferred(..)`. Both are an
//! elevated surface in a [`Positioned`] element that flips and shifts to stay inside the window.
//! A menu holds [`MenuItem`]s, each a focus target on the menu's layer, so arrows move between
//! them and a disabled item is skipped; Tab closes the menu through [`CloseMenu`]. A popover holds
//! whatever its content builds. Only the top overlay reacts to a press outside it, because
//! `on_mouse_down_out` is pure geometry and ignores occlusion: a click inside an upper overlay
//! counts as outside every lower one.

use std::rc::Rc;

use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, InteractiveElement as _, IntoElement,
    ParentElement as _, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
};

use crate::focus::{A11y, FocusLayer, Focusable, Role as FocusRole, Zone};

use super::menu_item::{MenuRow, MenuView};
use crate::overlay::keys::{CloseMenu, MENU_CONTEXT};
use crate::overlay::model::DismissReason;
use crate::overlay::motion;
use crate::overlay::placement::{AnchorTarget, Placement};
use crate::overlay::positioned::{room, Positioned};
use crate::overlay::view::modal::{ContentFn, DismissRequestFn, ModalCx};
use crate::theme::styles::{icon, surface, text, IconSize, SurfaceKind, TextRole};
use crate::theme::{ColorToken, LengthToken, Theme};

/// The accessible name of every menu surface.
pub(crate) const MENU_LABEL: &str = "Menu";

/// The narrowest a menu gets, in logical pixels.
const MENU_MIN_WIDTH: f32 = 200.0;

/// Runs when a menu item is chosen, with the item's id.
pub type SelectFn = Rc<dyn Fn(&str, &mut Window, &mut App)>;

const ROW_GAP: f32 = 8.0;
const ROW_PADDING_X: f32 = 10.0;
const ROW_PADDING_Y: f32 = 6.0;
const ROW_RADIUS: f32 = 6.0;
const ROW_DISABLED_OPACITY: f32 = 0.6;
const SEPARATOR_HEIGHT: f32 = 1.0;
const SEPARATOR_MARGIN: f32 = 4.0;

fn separator(theme: &Theme) -> AnyElement {
    div()
        .h(theme.scaled(SEPARATOR_HEIGHT))
        .my(theme.spacing(SEPARATOR_MARGIN))
        .bg(theme.color(ColorToken::Border))
        .into_any_element()
}

/// How a list box option row differs from a menu item row.
#[derive(Clone, Copy)]
struct OptionRow {
    /// Drawn bold and announced selected.
    selected: bool,
    /// The touch-sized row height (larger in controller mode).
    min_height: gpui::Pixels,
}

fn action_row(
    theme: &Theme,
    label: SharedString,
    shortcut: Option<SharedString>,
    leading: Option<crate::icons::Icon>,
    disabled: bool,
    destructive: bool,
    option: Option<OptionRow>,
) -> impl IntoElement {
    let selected = option.is_some_and(|o| o.selected);
    let color = if disabled {
        ColorToken::TextSubtle
    } else if destructive {
        ColorToken::Danger
    } else {
        ColorToken::Text
    };
    let body = text(theme, TextRole::Body)
        .apply(div().flex_1())
        .text_color(theme.color(color))
        .when(selected, |el| el.font_weight(gpui::FontWeight::BOLD));
    let hint = text(theme, TextRole::Caption);
    let hover = theme.color(ColorToken::AccentSoft);
    div()
        .flex()
        .items_center()
        .gap(theme.spacing(ROW_GAP))
        .px(theme.spacing(ROW_PADDING_X))
        .py(theme.spacing(ROW_PADDING_Y))
        .rounded(theme.scaled(ROW_RADIUS))
        .flex_shrink_0()
        .when_some(option, |el, o| el.min_h(o.min_height))
        .when(!disabled, |el| el.hover(move |style| style.bg(hover)))
        .when(disabled, |el| el.opacity(ROW_DISABLED_OPACITY))
        .when_some(leading, |el, glyph| {
            el.child(icon(theme, glyph, IconSize::Sm, color))
        })
        .child(body.child(label))
        .when_some(shortcut, |el, hint_text| {
            el.child(hint.apply(div()).child(hint_text))
        })
}

/// The elevated surface shared by menus and popovers, with its enter animation.
fn raised(
    theme: &Theme,
    mcx: &ModalCx,
    name: &'static str,
    role: Role,
    label: SharedString,
    room: gpui::Size<gpui::Pixels>,
    animation: Option<gpui::Animation>,
    configure: impl FnOnce(gpui::Stateful<gpui::Div>) -> gpui::Stateful<gpui::Div>,
    cx: &App,
) -> AnyElement {
    let base = surface(theme, SurfaceKind::Elevated)
        .apply(div())
        .id((name, mcx.id.get()))
        .role(role)
        .aria_label(label)
        // Never larger than the window: a long menu or tall popover scrolls instead.
        .max_w(room.width)
        .max_h(room.height)
        .overflow_y_scroll()
        .occlude();
    let element = configure(base);
    #[cfg(not(any(test, feature = "test-support")))]
    let _ = cx;
    #[cfg(any(test, feature = "test-support"))]
    if matches!(role, Role::Menu | Role::ListBox) {
        let kind = if role == Role::Menu {
            "menu"
        } else {
            "listbox"
        };
        crate::a11y::snapshot::record_element(
            format!("overlay.{}.{kind}", mcx.id.get()),
            None,
            &element,
            false,
            cx,
        );
    }
    motion::enter_surface(element, (name, mcx.id.get()), animation, gpui::px(0.))
}

/// Debug selector of a menu's surface: headless tests read its drawn bounds.
pub const MENU_SURFACE: &str = "overlay.menu";

/// Draws one menu: an elevated surface of `items` placed below `anchor` (flipping when it does not
/// fit). A menu view styled as a list box draws with the list box role, its rows as list box
/// options (the selected one bold and announced selected), at least its trigger's width.
///
/// `on_select` requests a selection. Tab and Shift+Tab close the menu with
/// [`DismissReason::Programmatic`]
/// so focus returns to the opener. Only when `is_top` does a press outside close it.
pub(crate) fn render_menu(
    mcx: &ModalCx,
    anchor: AnchorTarget,
    label: SharedString,
    menu_view: &MenuView,
    on_select: SelectFn,
    on_close: DismissRequestFn,
    is_top: bool,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    menu_view.reveal_focus(focus.zones().focused());
    let theme = Theme::global(cx).clone();
    let animation = motion::enter(&theme, cx);
    let listbox = menu_view.listbox.as_ref();
    let selected_id = listbox.and_then(|style| style.selected.as_ref());
    let item_role = if listbox.is_some() {
        FocusRole::ListBoxOption
    } else {
        FocusRole::MenuItem
    };
    let option_height = theme.length(if theme.options().controller_mode {
        LengthToken::TouchTargetMin
    } else {
        LengthToken::TouchTargetCompact
    });
    let mut targets = Vec::new();
    let children = menu_view
        .rows
        .iter()
        .map(|row| match row {
            MenuRow::Separator => separator(&theme),
            MenuRow::Action {
                focus: id,
                id: chosen,
                label,
                icon,
                shortcut,
                disabled,
                destructive,
            } => {
                let select = on_select.clone();
                let chosen = chosen.clone();
                let selected = selected_id == Some(id);
                let option = listbox.map(|_| OptionRow {
                    selected,
                    min_height: option_height,
                });
                let element = action_row(
                    &theme,
                    label.clone(),
                    shortcut.clone(),
                    *icon,
                    *disabled,
                    *destructive,
                    option,
                );
                if !disabled {
                    targets.push((label.to_lowercase(), focus.handle(id, cx)));
                }
                let a11y = A11y::new(item_role, label.clone());
                let a11y = if listbox.is_some() {
                    a11y.selected(selected)
                } else {
                    a11y
                };
                let focusable = Focusable::new(id.clone(), Zone::Overlay, a11y, element)
                    .layer(mcx.layer)
                    .disabled(*disabled)
                    .on_activate(move |window, cx| select(&chosen, window, cx))
                    .build(focus, window, cx);
                div().flex_shrink_0().child(focusable).into_any_element()
            }
        })
        .collect::<Vec<_>>();

    let theme = Theme::global(cx);
    let menu_room = room(window);
    let room_width = menu_room.width;
    let min_width = match listbox.and_then(|style| style.min_width) {
        Some(trigger) => gpui::px(trigger),
        None => theme.scaled(MENU_MIN_WIDTH),
    };
    let role = if listbox.is_some() {
        Role::ListBox
    } else {
        Role::Menu
    };
    let close_menu = on_close.clone();
    let search = menu_view.search.clone();
    let outside = is_top.then(|| on_close.clone());
    let menu = raised(
        theme,
        mcx,
        "overlay-menu",
        role,
        label,
        menu_room,
        animation,
        move |base| {
            base.debug_selector(|| MENU_SURFACE.to_owned())
                .min_w(min_width.min(room_width))
                .track_scroll(&menu_view.scroll)
                .flex()
                .flex_col()
                .key_context(MENU_CONTEXT)
                .on_key_down(move |event, window, cx| {
                    super::menu_search::focus_match(&search, &targets, event, window, cx);
                })
                .on_action(move |_: &CloseMenu, window, cx| {
                    close_menu(DismissReason::Programmatic, window, cx);
                })
                .when_some(outside, light_dismiss)
                .children(children)
        },
        cx,
    );
    Positioned::new(anchor, Placement::BELOW_START, menu).into_any_element()
}

/// Draws one popover: an elevated surface holding `content`, placed on the `placement` side of
/// `anchor`. Only when `is_top` does a press outside close it with
/// [`DismissReason::OutsideClick`].
pub(crate) fn render_popover(
    mcx: &ModalCx,
    label: SharedString,
    description: Option<SharedString>,
    anchor: AnchorTarget,
    placement: Placement,
    content: &ContentFn,
    on_close: DismissRequestFn,
    is_top: bool,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let body = content(mcx, focus, window, cx);
    let theme = Theme::global(cx);
    let animation = motion::enter(theme, cx);
    let outside = is_top.then_some(on_close);
    let popover = raised(
        theme,
        mcx,
        "overlay-popover",
        Role::Dialog,
        label,
        room(window),
        animation,
        move |base| {
            base.when_some(
                description,
                gpui::StatefulInteractiveElement::aria_description,
            )
            .when_some(outside, light_dismiss)
            .child(body)
        },
        cx,
    );
    Positioned::new(anchor, placement, popover).into_any_element()
}

/// Closes on a press outside the surface. gpui runs `on_mouse_down_out` in the capture phase, so
/// the control that was clicked still receives the press and its focus.
fn light_dismiss(
    surface: gpui::Stateful<gpui::Div>,
    on_close: DismissRequestFn,
) -> gpui::Stateful<gpui::Div> {
    surface.on_mouse_down_out(move |_, window, cx| {
        on_close(DismissReason::OutsideClick, window, cx);
    })
}
