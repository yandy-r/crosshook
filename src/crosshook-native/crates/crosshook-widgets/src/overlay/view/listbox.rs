//! List box specs: an open select's list, drawn on the menu surface with the list box role.
//!
//! A list box is a menu whose surface has the list box role, whose rows are list box options
//! with a selected state, and that opens focused on the selected option. It shares the menu's
//! keys (arrows, Home and End move between enabled options, letters jump by label, Enter or the
//! gamepad's A picks, Tab, Escape and B close) and its stacking and focus restore.

use gpui::SharedString;

use crate::focus::FocusId;

use super::menu_item::MenuItem;
use super::modal::ModalCx;

/// The accessible name of a list box whose label has nothing printable.
pub(crate) const LISTBOX_LABEL: &str = "Options";

/// The item id prefix of option `i`: `option-<i>`.
const OPTION_PREFIX: &str = "option-";

/// One option of a list box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListboxOption {
    /// The visible text and accessible name, flattened to one line.
    pub label: SharedString,
    /// Drawn but never focused or picked.
    pub disabled: bool,
}

impl ListboxOption {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            disabled: false,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

/// What [`crate::overlay::Overlays::open_listbox`] opens.
#[derive(Debug, Clone, PartialEq)]
pub struct ListboxSpec {
    /// The list box's accessible name (the select's label).
    pub label: SharedString,
    pub options: Vec<ListboxOption>,
    /// The option drawn and announced as selected.
    pub selected: Option<usize>,
    /// The option the list opens focused on; the first enabled one when `None` or disabled.
    pub highlighted: Option<usize>,
    /// The narrowest the surface gets, in window pixels (the trigger's width).
    pub min_width: Option<f32>,
}

impl ListboxSpec {
    pub fn new(label: impl Into<SharedString>, options: Vec<ListboxOption>) -> Self {
        Self {
            label: label.into(),
            options,
            selected: None,
            highlighted: None,
            min_width: None,
        }
    }

    pub fn selected(mut self, selected: Option<usize>) -> Self {
        self.selected = selected;
        self
    }

    pub fn highlighted(mut self, highlighted: Option<usize>) -> Self {
        self.highlighted = highlighted;
        self
    }

    pub fn min_width(mut self, min_width: Option<f32>) -> Self {
        self.min_width = min_width;
        self
    }

    /// The options as menu items, `option-<i>` each.
    pub(crate) fn items(&self) -> Vec<MenuItem> {
        self.options
            .iter()
            .enumerate()
            .map(|(index, option)| {
                let item = MenuItem::action(item_id(index), &option.label);
                if option.disabled {
                    item.disabled()
                } else {
                    item
                }
            })
            .collect()
    }

    /// The item suffix the list opens focused on: the highlighted option when it is enabled.
    pub(crate) fn initial(&self) -> Option<String> {
        self.highlighted
            .filter(|&i| self.options.get(i).is_some_and(|o| !o.disabled))
            .map(item_id)
    }

    /// The menu-surface style of this list box in the overlay `mcx`.
    pub(crate) fn style(&self, mcx: &ModalCx) -> ListboxStyle {
        ListboxStyle {
            selected: self.selected.map(|i| mcx.focus_id(&item_id(i))),
            min_width: self.min_width,
        }
    }
}

/// How a menu surface draws as a list box.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ListboxStyle {
    /// The focus id of the selected option's row.
    pub(crate) selected: Option<FocusId>,
    pub(crate) min_width: Option<f32>,
}

fn item_id(index: usize) -> String {
    format!("{OPTION_PREFIX}{index}")
}

/// The option index of the menu item id `id`.
pub(crate) fn option_index(id: &str) -> Option<usize> {
    id.strip_prefix(OPTION_PREFIX)?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlay::model::{DismissPolicy, OverlayKind, OverlayStack};

    fn spec() -> ListboxSpec {
        ListboxSpec::new(
            "Proton",
            vec![
                ListboxOption::new("Proton 9"),
                ListboxOption::new("Proton 8").disabled(true),
                ListboxOption::new("GE-Proton"),
            ],
        )
    }

    #[test]
    fn options_become_indexed_items_that_keep_their_disabled_state() {
        let items = spec().items();
        assert_eq!(
            items,
            [
                MenuItem::action("option-0", "Proton 9"),
                MenuItem::action("option-1", "Proton 8").disabled(),
                MenuItem::action("option-2", "GE-Proton"),
            ]
        );
    }

    #[test]
    fn item_ids_round_trip_to_option_indexes() {
        assert_eq!(option_index(&item_id(7)), Some(7));
        assert_eq!(option_index("option-x"), None);
        assert_eq!(option_index("first"), None);
    }

    #[test]
    fn the_list_opens_on_an_enabled_highlight_only() {
        assert_eq!(
            spec().highlighted(Some(2)).initial().as_deref(),
            Some("option-2")
        );
        assert_eq!(spec().highlighted(Some(1)).initial(), None, "disabled");
        assert_eq!(spec().highlighted(Some(9)).initial(), None, "out of range");
        assert_eq!(spec().initial(), None);
    }

    #[test]
    fn the_style_names_the_selected_row_in_its_overlay() {
        let entry = OverlayStack::new()
            .push(OverlayKind::Menu, DismissPolicy::MODAL)
            .expect("an empty stack takes an overlay");
        let mcx = ModalCx {
            layer: entry.layer,
            id: entry.id,
        };
        let style = spec().selected(Some(2)).min_width(Some(240.0)).style(&mcx);
        let expected = format!("overlay.{}.option-2", entry.id.get());
        assert_eq!(
            style.selected.as_ref().map(FocusId::as_str),
            Some(expected.as_str())
        );
        assert_eq!(style.min_width, Some(240.0));
    }
}
