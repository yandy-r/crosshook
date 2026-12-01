//! The menu and popover surfaces: a raised surface placed next to an anchor.
//!
//! The host draws one of these per open menu or popover inside `deferred(..)`. Both are an
//! elevated surface in a [`Positioned`] element that flips and shifts to stay inside the window.
//! A menu holds [`MenuItem`]s, each a focus target on the menu's layer, so arrows move between
//! them and a disabled item is skipped; Tab closes the menu through [`CloseMenu`]. A popover holds
//! whatever its content builds. Only the top overlay reacts to a press outside it, because
//! `on_mouse_down_out` is pure geometry and ignores occlusion: a click inside an upper overlay
//! counts as outside every lower one.

use std::borrow::Cow;
use std::rc::Rc;

use gpui::{
    div, prelude::FluentBuilder as _, AnimationExt as _, AnyElement, App, InteractiveElement as _,
    IntoElement, ParentElement as _, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window,
};

use crate::focus::{A11y, FocusLayer, Role as FocusRole};
use crate::icons::Icon;
use crate::overlay::keys::{CloseMenu, MENU_CONTEXT};
use crate::overlay::model::DismissReason;
use crate::overlay::motion;
use crate::overlay::placement::{AnchorTarget, Placement};
use crate::overlay::positioned::{room, Positioned};
use crate::overlay::view::modal::{ContentFn, DismissFn, ModalCx};
use crate::text::{one_line, sanitize};
use crate::theme::styles::{icon, surface, text, IconSize, SurfaceKind, TextRole};
use crate::theme::{ColorToken, Theme};

/// The label of an item whose label has nothing printable.
pub const UNTITLED_ITEM: &str = "Untitled";

/// The most characters a label keeps.
const MAX_LABEL: usize = 80;

/// The most characters a shortcut hint keeps.
const MAX_SHORTCUT: usize = 24;

/// The accessible name of every menu surface.
pub(crate) const MENU_LABEL: &str = "Menu";

/// The narrowest a menu gets, in logical pixels.
const MENU_MIN_WIDTH: f32 = 200.0;

/// Runs when a menu item is chosen, with the item's id.
pub type SelectFn = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// One entry of a menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuItem {
    /// A choice the user can make.
    Action {
        /// What `on_select` receives.
        id: Cow<'static, str>,
        /// The visible text and accessible name, on one line.
        label: Cow<'static, str>,
        /// An icon drawn before the label.
        icon: Option<Icon>,
        /// A key hint drawn after the label, on one line.
        shortcut: Option<Cow<'static, str>>,
        /// A disabled item is drawn but never focused or chosen.
        disabled: bool,
        /// A destructive item is drawn in the danger colour.
        destructive: bool,
    },
    /// A divider between groups.
    Separator,
}

impl MenuItem {
    /// The item with its label and hint flattened again, so a variant built directly still
    /// reaches the screen sanitized. Flattening is idempotent.
    pub(crate) fn sanitized(self) -> Self {
        match self {
            Self::Action {
                id,
                label,
                icon,
                shortcut,
                disabled,
                destructive,
            } => Self::Action {
                id,
                label: Cow::Owned(sanitize(&label, MAX_LABEL, UNTITLED_ITEM)),
                icon,
                shortcut: shortcut.map(|hint| Cow::Owned(one_line(&hint, MAX_SHORTCUT))),
                disabled,
                destructive,
            },
            Self::Separator => Self::Separator,
        }
    }

    /// An enabled, non-destructive action. `label` is flattened to one line.
    pub fn action(id: impl Into<Cow<'static, str>>, label: impl AsRef<str>) -> Self {
        MenuItem::Action {
            id: id.into(),
            label: Cow::Owned(sanitize(label.as_ref(), MAX_LABEL, UNTITLED_ITEM)),
            icon: None,
            shortcut: None,
            disabled: false,
            destructive: false,
        }
    }

    /// A divider.
    pub fn separator() -> Self {
        MenuItem::Separator
    }

    /// Draws `icon` before the label. A separator ignores it.
    pub fn icon(mut self, value: Icon) -> Self {
        if let MenuItem::Action { icon, .. } = &mut self {
            *icon = Some(value);
        }
        self
    }

    /// Shows `hint` after the label, flattened to one line. A separator ignores it.
    pub fn shortcut(mut self, hint: impl AsRef<str>) -> Self {
        if let MenuItem::Action { shortcut, .. } = &mut self {
            *shortcut = Some(Cow::Owned(one_line(hint.as_ref(), MAX_SHORTCUT)));
        }
        self
    }

    /// Draws the item but never focuses or chooses it. A separator ignores it.
    pub fn disabled(mut self) -> Self {
        if let MenuItem::Action { disabled, .. } = &mut self {
            *disabled = true;
        }
        self
    }

    /// Draws the item in the danger colour. A separator ignores it.
    pub fn destructive(mut self) -> Self {
        if let MenuItem::Action { destructive, .. } = &mut self {
            *destructive = true;
        }
        self
    }
}

/// The ids of the items focus can reach, in order: enabled actions only.
pub(crate) fn focusable_ids(items: &[MenuItem]) -> Vec<&str> {
    items
        .iter()
        .filter_map(|item| match item {
            MenuItem::Action {
                id,
                disabled: false,
                ..
            } => Some(id.as_ref()),
            _ => None,
        })
        .collect()
}

/// One menu entry drawn, waiting for its focus registration.
enum Row {
    Item {
        id: String,
        label: SharedString,
        disabled: bool,
        element: AnyElement,
    },
    Separator(AnyElement),
}

/// Draws the visible part of `item`; the theme is only borrowed here, so the caller can register
/// the row with the focus layer afterwards.
fn draw_row(theme: &Theme, item: &MenuItem) -> Row {
    let MenuItem::Action {
        id,
        label,
        icon: leading,
        shortcut,
        disabled,
        destructive,
    } = item
    else {
        let rule = div()
            .h(theme.scaled(1.0))
            .my(theme.spacing(4.0))
            .bg(theme.color(ColorToken::Border))
            .into_any_element();
        return Row::Separator(rule);
    };

    let color = if *disabled {
        ColorToken::TextSubtle
    } else if *destructive {
        ColorToken::Danger
    } else {
        ColorToken::Text
    };
    let body = text(theme, TextRole::Body)
        .apply(div().flex_1())
        .text_color(theme.color(color));
    let hint = text(theme, TextRole::Caption);
    let hover = theme.color(ColorToken::AccentSoft);
    let row = div()
        .id(SharedString::from(format!("overlay-menu-row.{id}")))
        .flex()
        .items_center()
        .gap(theme.spacing(8.0))
        .px(theme.spacing(10.0))
        .py(theme.spacing(6.0))
        .rounded(theme.scaled(6.0))
        .when(!*disabled, |el| el.hover(move |style| style.bg(hover)))
        .when(*disabled, |el| el.opacity(0.6))
        .when_some(*leading, |el, glyph| {
            el.child(icon(theme, glyph, IconSize::Sm, color))
        })
        .child(body.child(SharedString::from(label.to_string())))
        .when_some(shortcut.as_ref(), |el, hint_text| {
            el.child(
                hint.apply(div())
                    .child(SharedString::from(hint_text.to_string())),
            )
        });
    Row::Item {
        id: id.to_string(),
        label: SharedString::from(label.to_string()),
        disabled: *disabled,
        element: row.into_any_element(),
    }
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
    match animation {
        Some(animation) => element
            .with_animation((name, mcx.id.get()), animation, |el, delta| {
                el.opacity(delta)
            })
            .into_any_element(),
        None => element.into_any_element(),
    }
}

/// Draws one menu: an elevated surface of `items` placed below `anchor` (flipping when it does not
/// fit).
///
/// `on_select` runs with the chosen item's id and then `on_close` runs with
/// [`DismissReason::Action`]. Tab and Shift+Tab close the menu with [`DismissReason::Programmatic`]
/// so focus returns to the opener. Only when `is_top` does a press outside close it.
pub(crate) fn render_menu(
    mcx: &ModalCx,
    anchor: AnchorTarget,
    items: &[MenuItem],
    on_select: SelectFn,
    on_close: DismissFn,
    is_top: bool,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (rows, animation) = {
        let theme = Theme::global(cx);
        let rows: Vec<Row> = items.iter().map(|item| draw_row(theme, item)).collect();
        (rows, motion::enter(theme, cx))
    };

    let mut children = Vec::with_capacity(rows.len());
    for row in rows {
        match row {
            Row::Separator(rule) => children.push(rule),
            Row::Item {
                id,
                label,
                disabled,
                element,
            } => {
                let select = on_select.clone();
                let close = on_close.clone();
                let chosen = id.clone();
                let item = mcx
                    .focusable(
                        &id,
                        A11y::new(FocusRole::MenuItem, label.to_string()),
                        element,
                    )
                    .disabled(disabled)
                    .on_activate(move |window, cx| {
                        select(&chosen, window, cx);
                        close(DismissReason::Action, window, cx);
                    })
                    .build(focus, window, cx);
                children.push(item);
            }
        }
    }

    let theme = Theme::global(cx);
    let min_width = theme.scaled(MENU_MIN_WIDTH);
    let close_menu = on_close.clone();
    let outside = is_top.then(|| on_close.clone());
    let menu = raised(
        theme,
        mcx,
        "overlay-menu",
        Role::Menu,
        SharedString::new_static(MENU_LABEL),
        room(window),
        animation,
        move |base| {
            base.min_w(min_width)
                .flex()
                .flex_col()
                .key_context(MENU_CONTEXT)
                .on_action(move |_: &CloseMenu, window, cx| {
                    close_menu(DismissReason::Programmatic, window, cx);
                })
                .when_some(outside, light_dismiss)
                .children(children)
        },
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
    on_close: DismissFn,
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
    );
    Positioned::new(anchor, placement, popover).into_any_element()
}

/// Closes on a press outside the surface. gpui runs `on_mouse_down_out` in the capture phase, so
/// the control that was clicked still receives the press and its focus.
fn light_dismiss(
    surface: gpui::Stateful<gpui::Div>,
    on_close: DismissFn,
) -> gpui::Stateful<gpui::Div> {
    surface.on_mouse_down_out(move |_, window, cx| {
        on_close(DismissReason::OutsideClick, window, cx);
    })
}

#[cfg(test)]
mod tests {
    use super::{focusable_ids, MenuItem, MAX_LABEL};
    use crate::icons::Icon;

    fn action_fields(item: &MenuItem) -> (&str, &str, bool, bool) {
        match item {
            MenuItem::Action {
                id,
                label,
                disabled,
                destructive,
                ..
            } => (id, label, *disabled, *destructive),
            MenuItem::Separator => panic!("expected an action"),
        }
    }

    #[test]
    fn an_action_starts_enabled_plain_and_bare() {
        let item = MenuItem::action("open", "Open");
        assert_eq!(
            item,
            MenuItem::Action {
                id: "open".into(),
                label: "Open".into(),
                icon: None,
                shortcut: None,
                disabled: false,
                destructive: false,
            }
        );
    }

    #[test]
    fn the_builders_set_their_field_and_nothing_else() {
        let item = MenuItem::action("delete", "Delete")
            .icon(Icon::Check)
            .shortcut("Del")
            .disabled()
            .destructive();
        assert_eq!(
            item,
            MenuItem::Action {
                id: "delete".into(),
                label: "Delete".into(),
                icon: Some(Icon::Check),
                shortcut: Some("Del".into()),
                disabled: true,
                destructive: true,
            }
        );
    }

    #[test]
    fn a_separator_ignores_the_builders() {
        let item = MenuItem::separator()
            .icon(Icon::Check)
            .shortcut("x")
            .disabled()
            .destructive();
        assert_eq!(item, MenuItem::Separator);
    }

    #[test]
    fn labels_and_shortcuts_are_flattened_to_one_line() {
        let item =
            MenuItem::action("x", "Re\u{202E}name\n  this\tgame").shortcut("Ctrl\n+\u{200B}R");
        let MenuItem::Action {
            label, shortcut, ..
        } = &item
        else {
            panic!("expected an action");
        };
        assert_eq!(label, "Re name this game");
        assert_eq!(shortcut.as_deref(), Some("Ctrl + R"));
    }

    #[test]
    fn a_long_label_is_cut() {
        let item = MenuItem::action("x", "a".repeat(MAX_LABEL * 3));
        let (_, label, _, _) = action_fields(&item);
        assert_eq!(
            label.chars().count(),
            MAX_LABEL + 1,
            "the cut adds an ellipsis"
        );
        assert!(label.ends_with('…'));
    }

    #[test]
    fn only_enabled_actions_are_focusable_and_in_order() {
        let items = [
            MenuItem::action("open", "Open"),
            MenuItem::separator(),
            MenuItem::action("rename", "Rename").disabled(),
            MenuItem::action("delete", "Delete").destructive(),
            MenuItem::separator(),
        ];
        assert_eq!(focusable_ids(&items), ["open", "delete"]);
    }

    #[test]
    fn an_empty_or_all_disabled_menu_has_nothing_to_focus() {
        assert!(focusable_ids(&[]).is_empty());
        let items = [MenuItem::separator(), MenuItem::action("a", "A").disabled()];
        assert!(focusable_ids(&items).is_empty());
    }
}
