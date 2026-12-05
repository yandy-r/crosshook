//! The log console's filter, copy and follow-tail controls.

use gpui::{
    div, AnyElement, App, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window,
};

use super::super::ring::{LevelFilter, LogLevel};
use super::{deliver, LogView};
use crate::focus::{A11y, FocusId, FocusLayer, Focusable, Role, Zone};
use crate::theme::styles::{button, ButtonSize, ButtonVariant};
use crate::theme::Theme;

/// The level filter choices of the toolbar.
const FILTERS: [(&str, LevelFilter); 4] = [
    ("All", LevelFilter::ALL),
    ("Info", LevelFilter::at_least(LogLevel::Info)),
    ("Warnings", LevelFilter::at_least(LogLevel::Warn)),
    ("Errors", LevelFilter::at_least(LogLevel::Error)),
];

impl LogView {
    pub(super) fn toolbar(
        &self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let id = self.id.as_str();
        let current = self.state.filter();
        let mut bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(theme.spacing(6.0))
            .pb(theme.spacing(6.0));
        // One named group, the active level checked (M2-14, YAN-2807). A section, not a
        // radio group: AT-SPI maps RadioGroup to a panel, which Orca reads twice on entry
        // ("Log level panel", then the group name again) (YAN-2808).
        let mut levels = div()
            .id(format!("{id}.filter"))
            .role(gpui::Role::Section)
            .aria_label("Log level")
            .flex()
            .items_center()
            .gap(theme.spacing(6.0));
        for (index, (label, filter)) in FILTERS.into_iter().enumerate() {
            let variant = if filter == current {
                ButtonVariant::Secondary
            } else {
                ButtonVariant::Ghost
            };
            let state = self.state.clone();
            levels = levels.child(
                tool_button(theme, variant, label)
                    .id(format!("{id}.filter.{index}"), self.zone)
                    .a11y(
                        A11y::new(Role::Radio, format!("Show {label}")).checked(filter == current),
                    )
                    .on_activate(move |window, _| {
                        state.set_filter(filter);
                        window.refresh();
                    })
                    .build(focus, window, cx),
            );
        }
        #[cfg(any(test, feature = "test-support"))]
        crate::a11y::snapshot::record_element(format!("{id}.filter"), None, &levels, false, cx);
        bar = bar.child(levels);
        let state = self.state.clone();
        let copy_to = self.on_copy.clone();
        bar = bar.child(
            tool_button(theme, ButtonVariant::Ghost, "Copy")
                .id(format!("{id}.copy"), self.zone)
                .on_activate(move |window, cx| {
                    let text = state.selection_text().unwrap_or_else(|| state.shown_text());
                    deliver(copy_to.as_ref(), text, window, cx);
                })
                .build(focus, window, cx),
        );
        if !self.state.is_following() {
            let new = self.state.new_while_paused();
            let label = if new > 0 {
                format!("Jump to latest ({new} new)")
            } else {
                "Jump to latest".to_owned()
            };
            let state = self.state.clone();
            bar = bar.child(
                tool_button(theme, ButtonVariant::Primary, label)
                    .id(format!("{id}.latest"), self.zone)
                    .on_activate(move |window, _| {
                        state.jump_to_latest();
                        window.refresh();
                    })
                    .build(focus, window, cx),
            );
        }
        bar.into_any_element()
    }
}

/// A compact toolbar button, built into a [`Focusable`].
struct ToolButton {
    label: SharedString,
    el: gpui::Stateful<gpui::Div>,
    id: Option<(FocusId, Zone)>,
    a11y: Option<A11y>,
    on_activate: Option<Box<dyn Fn(&mut Window, &mut App)>>,
}

fn tool_button(
    theme: &Theme,
    variant: ButtonVariant,
    label: impl Into<SharedString>,
) -> ToolButton {
    let label = label.into();
    let style = button(theme, variant, ButtonSize::Compact);
    let el = style
        .apply(div().id("button-face"), true)
        .flex()
        .items_center()
        .child(label.clone());
    ToolButton {
        label,
        el,
        id: None,
        a11y: None,
        on_activate: None,
    }
}

impl ToolButton {
    fn id(mut self, id: String, zone: Zone) -> Self {
        self.id = Some((id.into(), zone));
        self
    }

    fn a11y(mut self, a11y: A11y) -> Self {
        self.a11y = Some(a11y);
        self
    }

    fn on_activate(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_activate = Some(Box::new(f));
        self
    }

    fn build(self, focus: &mut FocusLayer, window: &mut Window, cx: &mut App) -> AnyElement {
        let (id, zone) = self.id.expect("tool button id");
        let a11y = self
            .a11y
            .unwrap_or_else(|| A11y::new(Role::Button, self.label.to_string()));
        let mut focusable = Focusable::new(id, zone, a11y, self.el);
        if let Some(f) = self.on_activate {
            focusable = focusable.on_activate(f);
        }
        focusable.build(focus, window, cx)
    }
}
