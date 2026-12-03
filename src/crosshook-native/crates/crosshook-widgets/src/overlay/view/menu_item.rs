//! Menu item specs and their render-ready row data.

use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    rc::Rc,
};

use gpui::ScrollHandle;

use crate::focus::FocusId;
use crate::icons::Icon;
use crate::text::{one_line, sanitize};

use super::modal::ModalCx;

/// The label of an item whose label has nothing printable.
pub const UNTITLED_ITEM: &str = "Untitled";

/// The most characters a label keeps.
const MAX_LABEL: usize = 80;

/// The most characters a shortcut hint keeps.
const MAX_SHORTCUT: usize = 24;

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
    pub(crate) fn is_enabled(&self) -> bool {
        matches!(
            self,
            Self::Action {
                disabled: false,
                ..
            }
        )
    }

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

/// Upper bound on rows, including separators. Oversized menus are refused as a whole.
pub const MAX_MENU_ITEMS: usize = 128;

pub(crate) struct MenuView {
    pub(crate) rows: Vec<MenuRow>,
    /// How the surface draws as a list box; `None` for a menu.
    pub(crate) listbox: Option<super::listbox::ListboxStyle>,
    pub(crate) scroll: ScrollHandle,
    scrolled_to: Cell<Option<usize>>,
    pub(super) search: Rc<RefCell<super::menu_search::Search>>,
}

impl MenuView {
    pub(crate) fn new(mcx: &ModalCx, items: Vec<MenuItem>) -> Self {
        let rows = items
            .into_iter()
            .map(|item| match item.sanitized() {
                MenuItem::Separator => MenuRow::Separator,
                MenuItem::Action {
                    id,
                    label,
                    icon,
                    shortcut,
                    disabled,
                    destructive,
                } => {
                    let focus = mcx.focus_id(&id);
                    MenuRow::Action {
                        focus,
                        id: id.into(),
                        label: label.into(),
                        icon,
                        shortcut: shortcut.map(Into::into),
                        disabled,
                        destructive,
                    }
                }
            })
            .collect();
        Self {
            rows,
            listbox: None,
            scroll: ScrollHandle::new(),
            scrolled_to: Cell::default(),
            search: Rc::default(),
        }
    }

    /// The view drawn as a list box styled `style`.
    pub(crate) fn styled_as_listbox(mut self, style: super::listbox::ListboxStyle) -> Self {
        self.listbox = Some(style);
        self
    }

    pub(crate) fn reveal_focus(&self, focused: Option<&FocusId>) {
        let index = focused.and_then(|focused| {
            self.rows
                .iter()
                .position(|row| matches!(row, MenuRow::Action { focus, .. } if focus == focused))
        });
        if self.scrolled_to.replace(index) != index {
            if let Some(index) = index {
                self.scroll.scroll_to_item(index);
            }
        }
    }
}

pub(crate) enum MenuRow {
    Separator,
    Action {
        focus: FocusId,
        id: gpui::SharedString,
        label: gpui::SharedString,
        icon: Option<Icon>,
        shortcut: Option<gpui::SharedString>,
        disabled: bool,
        destructive: bool,
    },
}

#[cfg(test)]
mod tests {
    use super::{MenuItem, MAX_LABEL};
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

    fn focusable_ids(items: &[MenuItem]) -> Vec<&str> {
        items
            .iter()
            .filter(|item| item.is_enabled())
            .map(|item| action_fields(item).0)
            .collect()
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
