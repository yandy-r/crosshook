//! Runtime section extras: the Proton Path picker (detected installs, typed
//! path, Browse) and the Steam auto-populate panel.

use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::profile::editor::{
    AutoPopulateState, AutoPopulateTarget, ProfileField, ProtonInstalls,
};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::form::{Select, SelectOption};
use crosshook_widgets::theme::styles::{self, ButtonVariant, SurfaceKind, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window,
};

use super::{field_focus_id, ProfileEditorView, ID_PREFIX};
use crate::bridge::ProfileEditorIntent as I;

impl ProfileEditorView {
    /// The Proton Path field: detected-install select, then path and Browse.
    pub(super) fn proton_field(
        &mut self,
        field: ProfileField,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (installs, labels, selected) = self.editor.proton_options();
        let options: Vec<SelectOption<String>> = installs
            .iter()
            .zip(labels)
            .map(|(install, label)| SelectOption::new(install.path.clone(), label.clone()))
            .collect();
        let selected = selected.map(|index| installs[index].path.clone());
        let loading = matches!(self.editor.proton_installs(), ProtonInstalls::Loading(..));
        let error = self.editor.proton_error().map(str::to_owned);
        let send = self.sender(cx, I::ChooseProtonInstall);
        let select = Select::new(
            format!("{}.installs", field_focus_id(field).as_str()),
            &self.proton_select,
            options,
            selected.as_ref(),
        )
        .label("Detected Proton install")
        .placeholder(if loading {
            "Detecting Proton installs…"
        } else {
            "Detected Proton install"
        })
        .disabled(!self.editor.is_editable(field))
        .on_change(move |path: &String, window, cx| send(path.clone(), window, cx))
        .build(focus, window, cx);
        let reload = self.button(
            format!("{}.reload", field_focus_id(field).as_str()),
            "Detect again",
            ButtonVariant::Ghost,
            !loading,
            I::ReloadProtonInstalls,
            focus,
            window,
            cx,
        );
        let row = self.path_row(field, theme, focus, window, cx);
        let error = error.map(|message| {
            let line = div()
                .id(format!("{ID_PREFIX}.proton-error"))
                .text_color(theme.color(ColorToken::Danger))
                .child(message.clone());
            crosshook_widgets::a11y::Region::Alert.named(line, message, cx)
        });
        self.field_frame(field)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(theme.spacing(10.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(theme.spacing(8.0))
                            .child(div().flex_1().child(select))
                            .child(reload),
                    )
                    .child(row)
                    .children(error),
            )
            .into_any_element()
    }

    /// Extras after the runtime fields: auto-populate for Steam launches.
    pub(super) fn runtime_extras(
        &mut self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        if self.editor.method() != LaunchMethod::SteamApplaunch {
            return Vec::new();
        }
        vec![self.autopopulate(theme, focus, window, cx)]
    }

    fn autopopulate(
        &mut self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let state = self.editor.autopopulate().clone();
        let scanning = state == AutoPopulateState::Scanning;
        let run = self.button(
            format!("{ID_PREFIX}.autopopulate"),
            if scanning {
                "Scanning..."
            } else {
                "Auto-Populate"
            },
            ButtonVariant::Primary,
            self.editor.can_autopopulate(),
            I::RunAutoPopulate,
            focus,
            window,
            cx,
        );
        let cards: Vec<AnyElement> = AutoPopulateTarget::ALL
            .iter()
            .map(|&target| self.autopopulate_card(target, theme, focus, window, cx))
            .collect();
        let (diagnostics, hints) = match &state {
            AutoPopulateState::Done(result) => {
                (result.diagnostics.clone(), result.manual_hints.clone())
            }
            _ => (Vec::new(), Vec::new()),
        };
        let diagnostics = if scanning {
            vec!["Waiting for Steam discovery output...".to_owned()]
        } else if diagnostics.is_empty() {
            vec!["Run auto-populate to see discovery steps.".to_owned()]
        } else {
            diagnostics
        };
        let hints = if hints.is_empty() {
            vec!["Hints appear here when discovery is incomplete or ambiguous.".to_owned()]
        } else {
            hints
        };
        let error = match &state {
            AutoPopulateState::Failed(message) => {
                let line = div()
                    .id(format!("{ID_PREFIX}.autopopulate-error"))
                    .text_color(theme.color(ColorToken::Danger))
                    .child(message.clone());
                Some(crosshook_widgets::a11y::Region::Alert.named(line, message.clone(), cx))
            }
            _ => None,
        };
        let list = |title: &'static str, lines: Vec<String>| {
            div()
                .flex()
                .flex_col()
                .gap(theme.spacing(4.0))
                .child(
                    styles::text(theme, TextRole::Caption)
                        .apply(div())
                        .child(title),
                )
                .children(
                    lines
                        .into_iter()
                        .map(|line| styles::text(theme, TextRole::Mono).apply(div()).child(line)),
                )
        };
        styles::surface(theme, SurfaceKind::Panel)
            .apply(div())
            .id(format!("{ID_PREFIX}.autopopulate-panel"))
            .role(gpui::Role::Group)
            .aria_label("Auto-populate Steam values")
            .p(theme.spacing(16.0))
            .flex()
            .flex_col()
            .gap(theme.spacing(12.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(theme.spacing(12.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                styles::text(theme, TextRole::Heading)
                                    .apply(div())
                                    .child("Auto-Populate Steam"),
                            )
                            .child(styles::text(theme, TextRole::Muted).apply(div()).child(
                                "Scan the selected game and Steam install to fill App ID, prefix path, and Proton values.",
                            )),
                    )
                    .child(run),
            )
            .child(div().flex().flex_wrap().gap(theme.spacing(12.0)).children(cards))
            .children(error)
            .child(list("Diagnostics", diagnostics))
            .child(list("Manual Hints", hints))
            .into_any_element()
    }

    fn autopopulate_card(
        &mut self,
        target: AutoPopulateTarget,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let card = self.editor.autopopulate_card(target);
        let key = match target {
            AutoPopulateTarget::AppId => "app-id",
            AutoPopulateTarget::CompatdataPath => "prefix",
            AutoPopulateTarget::ProtonPath => "proton",
        };
        let apply = card.can_apply.then(|| {
            self.button(
                format!("{ID_PREFIX}.autopopulate.{key}.apply"),
                format!("Apply {}", target.label()),
                ButtonVariant::Secondary,
                true,
                I::ApplyAutoPopulate(target),
                focus,
                window,
                cx,
            )
        });
        let current = if card.current.trim().is_empty() {
            "unset".to_owned()
        } else {
            card.current.clone()
        };
        let proposed = if card.proposed.trim().is_empty() {
            "none".to_owned()
        } else {
            card.proposed.clone()
        };
        styles::surface(theme, SurfaceKind::Inset)
            .apply(div())
            .id(format!("{ID_PREFIX}.autopopulate.{key}"))
            .p(theme.spacing(10.0))
            .min_w(theme.spacing(220.0))
            .flex()
            .flex_col()
            .gap(theme.spacing(4.0))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .gap(theme.spacing(8.0))
                    .child(
                        styles::text(theme, TextRole::Caption)
                            .apply(div())
                            .child(target.label()),
                    )
                    .child(
                        styles::text(theme, TextRole::Caption)
                            .apply(div())
                            .debug_selector({
                                let id = format!("{ID_PREFIX}.autopopulate.{key}.state");
                                move || id
                            })
                            .child(card.state.label()),
                    ),
            )
            .child(div().child(format!("Current: {current}")))
            .child(div().child(format!("Proposed: {proposed}")))
            .children(apply)
            .into_any_element()
    }
}
