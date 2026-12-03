//! [`SelectOption`], one choice of a select or combobox, and reporting a picked option.

use gpui::{App, SharedString, Window};

use super::ChangeFn;

/// One choice of a [`super::Select`] or [`crate::form::Combobox`].
#[derive(Debug, Clone, PartialEq)]
pub struct SelectOption<V> {
    pub value: V,
    pub label: SharedString,
    /// Drawn but never highlighted or picked.
    pub disabled: bool,
}

impl<V> SelectOption<V> {
    pub fn new(value: V, label: impl Into<SharedString>) -> Self {
        Self {
            value,
            label: label.into(),
            disabled: false,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

/// Reports option `index` through `on_change` when it is enabled and not already selected.
pub(super) fn report<V>(
    options: &[SelectOption<V>],
    selected: Option<usize>,
    on_change: Option<&ChangeFn<V>>,
    index: usize,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(option) = options.get(index) else {
        return;
    };
    if option.disabled || selected == Some(index) {
        return;
    }
    if let Some(on_change) = on_change {
        on_change(&option.value, window, cx);
    }
}
