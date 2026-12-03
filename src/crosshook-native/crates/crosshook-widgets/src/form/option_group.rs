//! [`OptionGroup`]: one group of a curated catalog (Classic
//! `launch-optimizations/OptionGroup.tsx` and the Command Arguments groups):
//! a legend, an optional conflict warning, and one row per option with its
//! check box, description, pills and an info button whose tooltip explains it.
//!
//! The group takes plain data. The screen computes every row (checked,
//! disabled, the pills and the tooltip text) from its view-model and turns
//! `on_toggle` into its own edit; no option id is known here.
//!
//! Row `id` has focus ids `<prefix>.<id>` (the check box) and
//! `<prefix>.<id>.info` (the info button), which is also its tooltip key, so
//! keyboard focus and hover show the same tooltip. Pills carry the debug selector `pill:<text>`, the
//! warning `banner:<text>` and the legend `legend:<key>` (the key defaults to
//! the prefix; see [`OptionGroup::key`]). Each row is an element scope
//! `row:<prefix>.<id>`, so repeated pill texts keep distinct ids.

use std::rc::Rc;

use gpui::{
    div, AnyElement, App, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window,
};

use super::Checkbox;
use crate::focus::{A11y, FocusId, FocusLayer, Focusable, Role, Zone};
use crate::icons::Icon;
use crate::overlay::{Overlays, Tooltip};
use crate::theme::styles::{self, IconSize, SurfaceKind, TextRole, Tone};
use crate::theme::{ColorToken, Theme};

/// A pill under an option: its text and tone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionPill {
    /// What it says ("Advanced", "Blocked by X", …).
    pub text: SharedString,
    /// Its colour.
    pub tone: Tone,
}

impl OptionPill {
    /// A pill saying `text` in `tone`.
    pub fn new(text: impl Into<SharedString>, tone: Tone) -> Self {
        Self {
            text: text.into(),
            tone,
        }
    }
}

/// One option row, as the screen computed it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionRow {
    /// The option's id, echoed by `on_toggle` and used in the focus ids.
    pub id: SharedString,
    /// The check box's label.
    pub label: SharedString,
    /// The line under the label.
    pub description: SharedString,
    /// The check box is checked.
    pub checked: bool,
    /// The check box is inert.
    pub disabled: bool,
    /// The pills under the description, in order.
    pub pills: Vec<OptionPill>,
    /// The info tooltip, one paragraph per line; `None` draws no info button.
    pub info: Option<SharedString>,
}

type OnToggle = Rc<dyn Fn(&str, bool, &mut Window, &mut App)>;

/// One catalog group. See the module docs for ids and selectors.
pub struct OptionGroup {
    prefix: SharedString,
    key: SharedString,
    legend: SharedString,
    warning: Option<SharedString>,
    rows: Vec<OptionRow>,
    zone: Zone,
    overlays: Option<Overlays>,
    on_toggle: Option<OnToggle>,
}

impl OptionGroup {
    /// A group whose controls' focus ids start with `prefix`, titled `legend`.
    pub fn new(prefix: impl Into<SharedString>, legend: impl Into<SharedString>) -> Self {
        let prefix = prefix.into();
        Self {
            key: prefix.clone(),
            prefix,
            legend: legend.into(),
            warning: None,
            rows: Vec::new(),
            zone: Zone::Content,
            overlays: None,
            on_toggle: None,
        }
    }

    /// The group's element key when several groups share one focus prefix
    /// (default: the prefix). Keeps sibling groups' element and accessibility
    /// ids apart.
    pub fn key(mut self, key: impl Into<SharedString>) -> Self {
        self.key = key.into();
        self
    }

    /// The warning banner above the rows (the group's enabled conflicts).
    pub fn warning(mut self, warning: Option<impl Into<SharedString>>) -> Self {
        self.warning = warning.map(Into::into);
        self
    }

    /// The rows, in drawing order.
    pub fn rows(mut self, rows: Vec<OptionRow>) -> Self {
        self.rows = rows;
        self
    }

    /// The focus zone (default [`Zone::Content`]).
    pub fn zone(mut self, zone: Zone) -> Self {
        self.zone = zone;
        self
    }

    /// The window's overlays: the info tooltips open in them. Without
    /// overlays the tooltip text is the info button's accessible description.
    pub fn overlays(mut self, overlays: Option<Overlays>) -> Self {
        self.overlays = overlays;
        self
    }

    /// Called with a row's id and its next state when the user toggles it.
    pub fn on_toggle(mut self, f: impl Fn(&str, bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(f));
        self
    }

    /// Builds the group and registers its controls with `layer` for this frame.
    pub fn build(self, layer: &mut FocusLayer, window: &mut Window, cx: &mut App) -> AnyElement {
        let theme = super::theme(cx);
        let key = self.key.clone();
        let mut group = styles::surface(&theme, SurfaceKind::Panel)
            .apply(div())
            .id(gpui::ElementId::Name(format!("group:{key}").into()))
            .role(gpui::Role::Group)
            .aria_label(self.legend.clone())
            .flex()
            .flex_col()
            .gap(theme.spacing(8.0))
            .p(theme.spacing(12.0))
            .child(
                styles::text(&theme, TextRole::Eyebrow)
                    .apply(div())
                    .debug_selector(move || format!("legend:{key}"))
                    .child(self.legend.clone()),
            );
        if let Some(warning) = &self.warning {
            group = group.child(banner(&theme, warning));
        }
        for row in &self.rows {
            group = group.child(self.row(&theme, row, layer, window, cx));
        }
        group.into_any_element()
    }

    fn row(
        &self,
        theme: &Theme,
        row: &OptionRow,
        layer: &mut FocusLayer,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let prefix = &self.prefix;
        let id = &row.id;
        let mut checkbox = Checkbox::new(format!("{prefix}.{id}"), row.label.clone())
            .checked(row.checked)
            .disabled(row.disabled)
            .zone(self.zone);
        if let Some(on_toggle) = self.on_toggle.clone() {
            let id = row.id.clone();
            checkbox = checkbox.on_change(move |next, window, cx| on_toggle(&id, next, window, cx));
        }
        let mut copy = div()
            .flex()
            .flex_col()
            .flex_1()
            .gap(theme.spacing(4.0))
            .child(checkbox.build(layer, window, cx))
            .child(
                styles::text(theme, TextRole::Muted)
                    .apply(div())
                    .child(row.description.clone()),
            );
        if !row.pills.is_empty() {
            copy = copy.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(theme.spacing(6.0))
                    .children(row.pills.iter().map(|p| pill(theme, p))),
            );
        }
        // Each row is its own element scope, so pills that repeat a text on
        // several rows keep distinct ids.
        let mut line = div()
            .id(gpui::ElementId::Name(format!("row:{prefix}.{id}").into()))
            .flex()
            .items_start()
            .justify_between()
            .gap(theme.spacing(12.0))
            .child(copy);
        if let Some(info) = &row.info {
            line = line.child(self.info(theme, row, info, layer, window, cx));
        }
        line.into_any_element()
    }

    fn info(
        &self,
        theme: &Theme,
        row: &OptionRow,
        text: &SharedString,
        layer: &mut FocusLayer,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let prefix = &self.prefix;
        let id = &row.id;
        let button = Focusable::new(
            FocusId::new(format!("{prefix}.{id}.info")),
            self.zone,
            A11y::new(
                Role::Button,
                format!("More information about {}", row.label),
            ),
            div().child(styles::icon(
                theme,
                Icon::Info,
                IconSize::Sm,
                ColorToken::Info,
            )),
        );
        match &self.overlays {
            Some(overlays) => Tooltip::new(format!("{prefix}.{id}.info"), text.to_string())
                .wrap_focusable(overlays, button, layer, window, cx),
            None => button.description(text.clone()).build(layer, window, cx),
        }
    }
}

fn pill(theme: &Theme, pill: &OptionPill) -> AnyElement {
    let text = pill.text.clone();
    let selector = format!("pill:{text}");
    styles::tone(theme, pill.tone)
        .apply(div())
        .id(gpui::ElementId::Name(selector.clone().into()))
        .role(gpui::Role::Status)
        .aria_label(text.clone())
        .debug_selector(move || selector.clone())
        .min_h(theme.scaled(24.0))
        .px(theme.spacing(10.0))
        .flex()
        .items_center()
        .rounded(theme.scaled(999.0))
        .child(
            styles::text(theme, TextRole::Caption)
                .apply(div())
                .font_weight(gpui::FontWeight::BOLD)
                .child(text),
        )
        .into_any_element()
}

fn banner(theme: &Theme, text: &SharedString) -> AnyElement {
    let selector = format!("banner:{text}");
    styles::tone(theme, Tone::Warning)
        .apply(div())
        .id(gpui::ElementId::Name(selector.clone().into()))
        .role(gpui::Role::Note)
        .aria_label(text.clone())
        .debug_selector(move || selector.clone())
        .rounded(theme.scaled(8.0))
        .px(theme.spacing(12.0))
        .py(theme.spacing(8.0))
        .child(
            styles::text(theme, TextRole::Body)
                .apply(div())
                .child(text.clone()),
        )
        .into_any_element()
}
