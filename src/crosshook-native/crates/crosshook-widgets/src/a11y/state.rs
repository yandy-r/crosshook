//! The accessible state of a focusable (checked, expanded, selected, value, position) and how it
//! reaches the AccessKit node gpui builds for the control.

use std::borrow::Cow;

use gpui::{accesskit, SharedString, StatefulInteractiveElement};

use crate::focus::{A11y, Role};

/// What a screen reader announces after a control's name and role. Every field is optional:
/// `None` means the control has no such state (a plain button is neither checked nor unchecked).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct A11yState {
    /// On or off, for a checkbox, switch, radio or toggle button.
    pub checked: Option<bool>,
    /// Open or closed, for a select, menu button or disclosure.
    pub expanded: Option<bool>,
    /// Whether a tab, list item or card is the selected one.
    pub selected: Option<bool>,
    /// Read after the name, for example a setting's subtitle.
    pub description: Option<SharedString>,
    /// The current value, for example a select's chosen option or a slider's reading.
    pub value: Option<Cow<'static, str>>,
    /// The 1-based position in its list or grid and the list's size, for cards and rows.
    pub position: Option<(usize, usize)>,
    /// A slider's or stepper's numeric value and bounds.
    pub range: Option<Range>,
    /// The name itself says the expanded state ("Hide details"), so a toggle is not
    /// announced on top of the name change ([`crate::a11y::expanded`]).
    pub name_says_state: bool,
}

/// A numeric value within bounds, for a slider or stepper. Screen readers read it through the
/// AT-SPI Value interface ("Volume slider 5").
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Range {
    pub value: f64,
    pub min: f64,
    pub max: f64,
    /// How much one step changes the value.
    pub step: f64,
}

// Ranges come from integer settings; NaN never reaches them (`A11y::range` rejects it).
impl Eq for Range {}

impl A11y {
    /// A checkbox, switch, radio or toggle button that is on (`true`) or off.
    #[must_use]
    pub fn checked(mut self, checked: bool) -> Self {
        self.state.checked = Some(checked);
        self
    }

    /// A select, menu button or disclosure that is open (`true`) or closed.
    #[must_use]
    pub fn expanded(mut self, expanded: bool) -> Self {
        self.state.expanded = Some(expanded);
        self
    }

    /// The name changes with the expanded state ("Install help" and "Hide install help"):
    /// the name change already says it, so the toggle is not announced as well.
    #[must_use]
    pub fn names_its_state(mut self) -> Self {
        self.state.name_says_state = true;
        self
    }

    /// A tab, list item or card that is (or is not) the selected one.
    #[must_use]
    pub fn selected(mut self, selected: bool) -> Self {
        self.state.selected = Some(selected);
        self
    }

    /// Supplementary text read after the name, role and value.
    #[must_use]
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.state.description = Some(description.into());
        self
    }

    /// The control's current value, read after its name.
    #[must_use]
    pub fn value(mut self, value: impl Into<Cow<'static, str>>) -> Self {
        self.state.value = Some(value.into());
        self
    }

    /// A slider or stepper at `value` between `min` and `max`, moving by `step`. A NaN or
    /// inverted range is ignored.
    #[must_use]
    pub fn range(mut self, value: f64, min: f64, max: f64, step: f64) -> Self {
        let valid = [value, min, max, step].iter().all(|n| n.is_finite()) && min <= max;
        self.state.range = valid.then(|| Range {
            value: value.clamp(min, max),
            min,
            max,
            step,
        });
        self
    }

    /// The control is item `position` (1-based) of `size` in its list or grid.
    #[must_use]
    pub fn position(mut self, position: usize, size: usize) -> Self {
        self.state.position = Some((position, size));
        self
    }
}

/// The AccessKit role gpui reports for `role`.
pub(crate) fn accessible_role(role: Role) -> accesskit::Role {
    match role {
        Role::Button => accesskit::Role::Button,
        Role::Checkbox => accesskit::Role::CheckBox,
        Role::Switch => accesskit::Role::Switch,
        Role::ComboBox => accesskit::Role::ComboBox,
        Role::Slider => accesskit::Role::Slider,
        Role::Radio => accesskit::Role::RadioButton,
        Role::TextInput => accesskit::Role::TextInput,
        Role::Link => accesskit::Role::Link,
        Role::Tab => accesskit::Role::Tab,
        Role::ListItem => accesskit::Role::ListItem,
        Role::Menu => accesskit::Role::Menu,
        Role::MenuItem => accesskit::Role::MenuItem,
        Role::ListBoxOption => accesskit::Role::ListBoxOption,
        Role::Text => accesskit::Role::Paragraph,
    }
}

/// Sets `a11y`'s role, name and state on `element` through gpui's setters, so gpui writes them
/// to the control's AccessKit node. The element needs an id for the node to exist.
pub(crate) fn describe<E: StatefulInteractiveElement>(element: E, a11y: &A11y) -> E {
    let state = &a11y.state;
    let mut element = element
        .role(accessible_role(a11y.role))
        .aria_label(a11y.label.clone());
    if let Some(description) = &state.description {
        element = element.aria_description(description.clone());
    }
    if let Some(checked) = state.checked {
        element = element.aria_toggled(if checked {
            accesskit::Toggled::True
        } else {
            accesskit::Toggled::False
        });
    }
    if let Some(expanded) = state.expanded {
        element = element.aria_expanded(expanded);
    }
    if let Some(selected) = state.selected {
        element = element.aria_selected(selected);
    }
    if let Some(value) = &state.value {
        element = element.aria_value(value.clone());
    }
    if let Some((position, size)) = state.position {
        element = element
            .aria_position_in_set(position)
            .aria_size_of_set(size);
    }
    if let Some(range) = state.range {
        element = element
            .aria_numeric_value(range.value)
            .aria_min_numeric_value(range.min)
            .aria_max_numeric_value(range.max)
            .aria_numeric_value_step(range.step);
    }
    element
}

/// The node flags gpui has no element setter for. They are written to the node from
/// `a11y_synthetic_children`, which runs once the node exists.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct NodeFlags {
    pub(crate) disabled: bool,
    pub(crate) modal: bool,
}

impl NodeFlags {
    pub(crate) fn is_empty(self) -> bool {
        self == Self::default()
    }

    pub(crate) fn apply(self, node: &mut accesskit::Node) {
        if self.disabled {
            node.set_disabled();
        }
        if self.modal {
            node.set_modal();
        }
    }
}

/// Marks `element`'s node disabled when `disabled` is set (gpui has no element setter for it).
/// It takes the element's one `a11y_synthetic_children` slot when set.
pub fn with_disabled<E: StatefulInteractiveElement>(element: E, disabled: bool) -> E {
    with_flags(
        element,
        NodeFlags {
            disabled,
            modal: false,
        },
    )
}

/// Writes `flags` to `element`'s node. A no-op when there is nothing to write, so the common
/// enabled control installs no closure. gpui keeps one `a11y_synthetic_children` closure per
/// element, so never combine this with another one on the same element.
pub(crate) fn with_flags<E: StatefulInteractiveElement>(element: E, flags: NodeFlags) -> E {
    if flags.is_empty() {
        element
    } else {
        element.a11y_synthetic_children(move |builder| flags.apply(builder.parent_node()))
    }
}

#[cfg(test)]
mod tests {
    use gpui::{accesskit, div, Element as _, InteractiveElement as _};

    use super::*;

    fn node_of(a11y: &A11y, flags: NodeFlags) -> accesskit::Node {
        let element = describe(div().id("control"), a11y);
        let mut node = accesskit::Node::new(element.a11y_role().expect("a role"));
        element.write_a11y_info(&mut node);
        flags.apply(&mut node);
        node
    }

    #[test]
    fn every_role_maps_to_its_accesskit_role() {
        let expected = [
            (Role::Button, accesskit::Role::Button),
            (Role::Checkbox, accesskit::Role::CheckBox),
            (Role::Switch, accesskit::Role::Switch),
            (Role::ComboBox, accesskit::Role::ComboBox),
            (Role::Slider, accesskit::Role::Slider),
            (Role::Radio, accesskit::Role::RadioButton),
            (Role::TextInput, accesskit::Role::TextInput),
            (Role::Link, accesskit::Role::Link),
            (Role::Tab, accesskit::Role::Tab),
            (Role::ListItem, accesskit::Role::ListItem),
            (Role::Menu, accesskit::Role::Menu),
            (Role::MenuItem, accesskit::Role::MenuItem),
            (Role::ListBoxOption, accesskit::Role::ListBoxOption),
            (Role::Text, accesskit::Role::Paragraph),
        ];
        for (role, accesskit) in expected {
            assert_eq!(accessible_role(role), accesskit, "{role:?}");
        }
    }

    #[test]
    fn a_plain_control_reports_only_its_name_and_role() {
        let node = node_of(&A11y::new(Role::Button, "Save"), NodeFlags::default());
        assert_eq!(node.role(), accesskit::Role::Button);
        assert_eq!(node.label(), Some("Save"));
        assert_eq!(node.toggled(), None);
        assert_eq!(node.is_expanded(), None);
        assert_eq!(node.is_selected(), None);
        assert!(!node.is_disabled());
    }

    #[test]
    fn the_state_reaches_the_node() {
        let a11y = A11y::new(Role::Switch, "Gamescope")
            .checked(true)
            .expanded(false)
            .selected(true)
            .description("Runs the game in a nested compositor")
            .value("On")
            .position(2, 5);
        let node = node_of(&a11y, NodeFlags::default());
        assert_eq!(node.role(), accesskit::Role::Switch);
        assert_eq!(node.toggled(), Some(accesskit::Toggled::True));
        assert_eq!(node.is_expanded(), Some(false));
        assert_eq!(node.is_selected(), Some(true));
        assert_eq!(
            node.description(),
            Some("Runs the game in a nested compositor")
        );
        assert_eq!(node.value(), Some("On"));
        assert_eq!(node.position_in_set(), Some(2));
        assert_eq!(node.size_of_set(), Some(5));
    }

    #[test]
    fn an_unchecked_control_reports_off_not_nothing() {
        let node = node_of(
            &A11y::new(Role::Checkbox, "Use MangoHud").checked(false),
            NodeFlags::default(),
        );
        assert_eq!(node.toggled(), Some(accesskit::Toggled::False));
    }

    #[test]
    fn a_range_reports_its_numeric_value_and_bounds() {
        let node = node_of(
            &A11y::new(Role::Slider, "Volume").range(5.0, 0.0, 10.0, 1.0),
            NodeFlags::default(),
        );
        assert_eq!(node.numeric_value(), Some(5.0));
        assert_eq!(node.min_numeric_value(), Some(0.0));
        assert_eq!(node.max_numeric_value(), Some(10.0));
        assert_eq!(node.numeric_value_step(), Some(1.0));
    }

    #[test]
    fn an_invalid_range_is_ignored_and_a_value_out_of_bounds_is_clamped() {
        let slider = A11y::new(Role::Slider, "Volume");
        assert_eq!(
            slider.clone().range(f64::NAN, 0.0, 1.0, 1.0).state.range,
            None
        );
        assert_eq!(slider.clone().range(1.0, 2.0, 1.0, 1.0).state.range, None);
        let clamped = slider
            .range(12.0, 0.0, 10.0, 1.0)
            .state
            .range
            .expect("valid");
        assert_eq!(clamped.value, 10.0);
    }

    #[test]
    fn the_flags_mark_disabled_and_modal() {
        let flags = NodeFlags {
            disabled: true,
            modal: true,
        };
        assert!(!flags.is_empty());
        let node = node_of(&A11y::new(Role::Button, "Launch"), flags);
        assert!(node.is_disabled());
        assert!(node.is_modal());
        assert!(NodeFlags::default().is_empty());
    }
}
