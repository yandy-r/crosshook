//! Section bodies: the dispatcher, Identity, Trainer, and the Save footer.
//! Runtime and Media live in their own modules.

use crosshook_view_model::profile::editor::{
    EditorSection, FieldKind, ProfileField, TrainerLoadingMode,
};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::form::SelectOption;
use crosshook_widgets::theme::styles::{self, ButtonVariant, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window,
};

use super::{field_focus_id, ProfileEditorView, ID_PREFIX};
use crate::bridge::ProfileEditorIntent as I;

impl ProfileEditorView {
    /// The body of `section`.
    pub(super) fn section(
        &mut self,
        section: EditorSection,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut children = Vec::new();
        if section == EditorSection::Runtime {
            children.push(
                styles::text(theme, TextRole::Heading)
                    .apply(div())
                    .child(crosshook_view_model::profile::editor::runtime_title(
                        self.editor.method(),
                    ))
                    .into_any_element(),
            );
        }
        if section == EditorSection::Media {
            children.extend(self.media_intro(theme, focus, window, cx));
        }
        for &field in self.editor.fields(section) {
            if field == ProfileField::LauncherIconPath {
                children.push(Self::subheading(theme, "Launcher Icon"));
            }
            children.push(self.control(field, theme, focus, window, cx));
        }
        match section {
            EditorSection::Identity => children.extend(self.identity_facts(theme)),
            EditorSection::Runtime => {
                children.extend(self.runtime_extras(theme, focus, window, cx));
            }
            _ => {}
        }
        div()
            .id(format!(
                "{ID_PREFIX}.section.{}",
                section.label().to_lowercase()
            ))
            .flex()
            .flex_col()
            .gap(theme.spacing(16.0))
            .children(children)
            .into_any_element()
    }

    /// One field's control by kind.
    fn control(
        &mut self,
        field: ProfileField,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match field.kind() {
            FieldKind::Text if field.section() == EditorSection::Media => {
                self.art_field(field, theme, focus, window, cx)
            }
            FieldKind::Text => self.text_field(field, focus, window, cx),
            FieldKind::Path => self.path_field(field, theme, focus, window, cx),
            FieldKind::ProtonPath => self.proton_field(field, theme, focus, window, cx),
            FieldKind::Select => self.select(field, focus, window, cx),
            FieldKind::Toggle => self.toggle(field, theme, focus, window, cx),
            FieldKind::List => self.dependencies(theme, focus, window, cx),
        }
    }

    fn select(
        &mut self,
        field: ProfileField,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use crosshook_view_model::profile::editor::{UmuPreference, LAUNCH_METHOD_OPTIONS};
        let draft = self.editor.draft().clone();
        match field {
            ProfileField::LaunchMethod => {
                let options = LAUNCH_METHOD_OPTIONS
                    .iter()
                    .map(|&(method, label)| SelectOption::new(method, label))
                    .collect();
                self.select_field(
                    field,
                    options,
                    Some(&draft.runtime.launch_method),
                    I::SetLaunchMethod,
                    focus,
                    window,
                    cx,
                )
            }
            ProfileField::UmuPreference => {
                let global = self.editor.global_umu_preference();
                let mut options = vec![SelectOption::new(
                    None,
                    UmuPreference::inherit_label(global),
                )];
                options.extend(
                    UmuPreference::ALL
                        .iter()
                        .map(|&value| SelectOption::new(Some(value), value.label())),
                );
                self.select_field(
                    field,
                    options,
                    Some(&draft.runtime.umu_preference),
                    I::SetUmuPreference,
                    focus,
                    window,
                    cx,
                )
            }
            ProfileField::TrainerType => {
                let options = self
                    .editor
                    .trainer_types()
                    .into_iter()
                    .map(|entry| SelectOption::new(entry.id, entry.display_name))
                    .collect();
                let select = self.select_field(
                    field,
                    options,
                    Some(&draft.trainer.trainer_type.trim().to_owned()),
                    I::SetTrainerType,
                    focus,
                    window,
                    cx,
                );
                match self.editor.trainer_types_error() {
                    Some(error) => div()
                        .flex()
                        .flex_col()
                        .child(select)
                        .child(
                            div()
                                .id(format!("{ID_PREFIX}.trainer-types-error"))
                                .role(gpui::Role::Status)
                                .child(error),
                        )
                        .into_any_element(),
                    None => select,
                }
            }
            ProfileField::TrainerLoadingMode => {
                let options = TrainerLoadingMode::ALL
                    .iter()
                    .map(|&mode| SelectOption::new(mode, mode.label()))
                    .collect();
                self.select_field(
                    field,
                    options,
                    Some(&draft.trainer.loading_mode),
                    I::SetLoadingMode,
                    focus,
                    window,
                    cx,
                )
            }
            _ => unreachable!("{field:?} is not a select"),
        }
    }

    fn toggle(
        &mut self,
        field: ProfileField,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match field {
            ProfileField::NetworkIsolation => {
                let view = self.editor.network_isolation();
                self.checkbox(
                    field,
                    view.checked,
                    view.disabled,
                    view.help,
                    |view| view.editor.network_isolation().checked,
                    I::SetNetworkIsolation,
                    theme,
                    focus,
                    window,
                    cx,
                )
            }
            _ => {
                let enabled = self.editor.draft().trainer.gamescope_enabled;
                let help = self
                    .editor
                    .trainer_gamescope_notice()
                    .or(field.help())
                    .unwrap_or_default()
                    .to_owned();
                self.checkbox(
                    field,
                    enabled,
                    false,
                    help,
                    |view| view.editor.draft().trainer.gamescope_enabled,
                    I::SetTrainerGamescope,
                    theme,
                    focus,
                    window,
                    cx,
                )
            }
        }
    }

    /// The prefix dependency editor: input, Add, and removable chips.
    fn dependencies(
        &mut self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let field = ProfileField::PrefixDependencies;
        let state = self.dependency_input.clone();
        let on_change = self.sender(cx, I::DependencyInput);
        let input = crosshook_widgets::form::TextInput::new(
            field_focus_id(field).as_str().to_owned(),
            &state,
            self.editor.dependency_input().to_owned(),
        )
        .label("Add prefix dependency")
        .placeholder(field.placeholder().unwrap_or_default())
        .invalid(self.editor.dependency_error().is_some())
        .on_change(on_change)
        .on_submit({
            let view = cx.weak_entity();
            move |_, cx| {
                view.update(cx, |view, cx| view.send(I::AddDependency, cx))
                    .ok();
            }
        })
        .build(focus, window, cx);
        let add = self.button(
            format!("{}.add", field_focus_id(field).as_str()),
            "Add dependency",
            ButtonVariant::Secondary,
            true,
            I::AddDependency,
            focus,
            window,
            cx,
        );
        let verbs = self.editor.draft().trainer.required_protontricks.clone();
        let chips: Vec<AnyElement> = verbs
            .into_iter()
            .map(|verb| {
                let remove = self.button(
                    format!("{}.remove.{verb}", field_focus_id(field).as_str()),
                    format!("Remove {verb} dependency"),
                    ButtonVariant::Ghost,
                    true,
                    I::RemoveDependency(verb.clone()),
                    focus,
                    window,
                    cx,
                );
                div()
                    .flex()
                    .items_center()
                    .gap(theme.spacing(4.0))
                    .child(verb)
                    .child(remove)
                    .into_any_element()
            })
            .collect();
        let error = self.editor.dependency_error().map(|message| {
            div()
                .id(format!("{ID_PREFIX}.dependency-error"))
                .role(gpui::Role::Alert)
                .text_color(theme.color(ColorToken::Danger))
                .child(message.to_owned())
        });
        let frame = self.field_frame(field);
        frame
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(theme.spacing(8.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(theme.spacing(8.0))
                            .child(div().flex_1().child(input))
                            .child(add),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(theme.spacing(8.0))
                            .children(chips),
                    )
                    .children(error),
            )
            .into_any_element()
    }

    /// Read-only Game rows: resolved Steam App ID and cover art source.
    fn identity_facts(&self, theme: &Theme) -> Vec<AnyElement> {
        let app_id = match self.editor.draft().runtime.art_app_id() {
            "" => "Not set".to_owned(),
            id => id.to_owned(),
        };
        vec![
            Self::readonly_row(theme, "resolved-app-id", "Steam App ID", app_id),
            Self::readonly_row(
                theme,
                "cover-art-source",
                "Cover art source",
                self.editor.cover_art_source_label().to_owned(),
            ),
        ]
    }

    /// A heading inside a section.
    pub(super) fn subheading(theme: &Theme, text: &'static str) -> AnyElement {
        styles::text(theme, TextRole::Eyebrow)
            .apply(div())
            .child(text)
            .into_any_element()
    }

    /// The Save button.
    pub(super) fn footer(
        &mut self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let label = if self.editor.is_saving() {
            "Saving..."
        } else {
            "Save"
        };
        let save = self.button(
            format!("{ID_PREFIX}.save"),
            label,
            ButtonVariant::Primary,
            self.editor.can_save(),
            I::Save,
            focus,
            window,
            cx,
        );
        div()
            .flex()
            .items_center()
            .gap(theme.spacing(12.0))
            .child(save)
            .into_any_element()
    }
}
