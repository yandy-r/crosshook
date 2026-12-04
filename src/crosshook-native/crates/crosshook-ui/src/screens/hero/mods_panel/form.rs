use crate::bridge::hero_mods::{ModCategory, ModProvenance, ProfileModInput, ProfileModRecord};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::form::{
    Checkbox, Field, Select, SelectOption, SelectState, TextInput, TextInputState,
};
use crosshook_widgets::theme::styles::ButtonVariant;
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, AppContext as _, Context, Entity, IntoElement as _, ParentElement as _,
    Styled as _, Window,
};

use super::{record_input, ModWrite, ModsPanel, CATEGORIES};

#[derive(Clone)]
pub(super) struct ModForm {
    id: Option<String>,
    draft: ProfileModInput,
    name: Entity<TextInputState>,
    source: Entity<TextInputState>,
    paths: Vec<Entity<TextInputState>>,
    category: Entity<SelectState>,
}

impl ModForm {
    pub(super) fn new(entry: Option<&ProfileModRecord>, window: &mut Window, cx: &mut App) -> Self {
        let mut draft = entry.map_or_else(
            || ProfileModInput {
                name: String::new(),
                category: ModCategory::Other,
                paths: Vec::new(),
                enabled: true,
                source_url: None,
                provenance: ModProvenance::Manual,
            },
            record_input,
        );
        if draft.paths.is_empty() {
            draft.paths.push(String::new());
        }
        Self {
            id: entry.map(|entry| entry.mod_id.clone()),
            paths: draft
                .paths
                .iter()
                .map(|_| cx.new(|cx| TextInputState::new(window, cx)))
                .collect(),
            name: cx.new(|cx| TextInputState::new(window, cx)),
            source: cx.new(|cx| TextInputState::new(window, cx)),
            category: cx.new(|_| SelectState::new()),
            draft,
        }
    }

    fn update(panel: &mut ModsPanel, cx: &mut Context<ModsPanel>, edit: impl FnOnce(&mut Self)) {
        if panel.ready() {
            if let Some(form) = &mut panel.form {
                edit(form);
                panel.errors.clear();
                cx.notify();
            }
        }
    }
}

pub(super) fn build(
    panel: &Entity<ModsPanel>,
    form: ModForm,
    enabled: bool,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let validation = crate::bridge::hero_mods::validate_draft(&form.draft);
    let error = (!form.draft.name.trim().is_empty())
        .then(|| validation.as_ref().err())
        .flatten();
    let field = |suffix: &str,
                 label: &str,
                 state: &Entity<TextInputState>,
                 value: String,
                 update: fn(&mut ModForm, String),
                 focus: &mut FocusLayer,
                 window: &mut Window,
                 cx: &mut App| {
        let id = format!("hero.mods.form.{suffix}");
        let weak = panel.downgrade();
        let input = TextInput::new(id.clone(), state, value)
            .label(label)
            .disabled(!enabled)
            .on_change(move |value, _, cx| {
                weak.update(cx, |panel, cx| {
                    ModForm::update(panel, cx, |form| update(form, value));
                })
                .ok();
            })
            .build(focus, window, cx);
        Field::new(id, label).child(input)
    };
    let name = field(
        "name",
        "Name",
        &form.name,
        form.draft.name.clone(),
        |form, value| form.draft.name = value,
        focus,
        window,
        cx,
    );
    let source = field(
        "source",
        "Source URL (optional)",
        &form.source,
        form.draft.source_url.clone().unwrap_or_default(),
        |form, value| form.draft.source_url = Some(value),
        focus,
        window,
        cx,
    );
    let weak = panel.downgrade();
    let category = Select::new(
        "hero.mods.form.category",
        &form.category,
        CATEGORIES
            .into_iter()
            .map(|(value, label)| SelectOption::new(value, label))
            .collect(),
        Some(&form.draft.category),
    )
    .label("Category")
    .disabled(!enabled)
    .on_change(move |value, _, cx| {
        weak.update(cx, |panel, cx| {
            ModForm::update(panel, cx, |form| form.draft.category = *value);
        })
        .ok();
    })
    .build(focus, window, cx);
    let paths = form
        .paths
        .iter()
        .enumerate()
        .map(|(index, state)| {
            let id = format!("hero.mods.form.path.{index}");
            let label = format!("Path {} (optional)", index + 1);
            let weak = panel.downgrade();
            let input = TextInput::new(id.clone(), state, form.draft.paths[index].clone())
                .label(label.clone())
                .disabled(!enabled)
                .on_change(move |value, _, cx| {
                    weak.update(cx, |panel, cx| {
                        ModForm::update(panel, cx, |form| form.draft.paths[index] = value);
                    })
                    .ok();
                })
                .build(focus, window, cx);
            Field::new(id, label).child(input)
        })
        .collect::<Vec<_>>();
    let weak = panel.downgrade();
    let checked = Checkbox::new("hero.mods.form.enabled", "Enabled")
        .checked(form.draft.enabled)
        .disabled(!enabled)
        .on_change(move |value, _, cx| {
            weak.update(cx, |panel, cx| {
                ModForm::update(panel, cx, |form| form.draft.enabled = value);
            })
            .ok();
        })
        .build(focus, window, cx);
    let add = panel.downgrade();
    let add_path = crate::screens::hero::button(
        &theme,
        "hero.mods.form.add-path",
        "Add path",
        None,
        ButtonVariant::Secondary,
        move |window, cx| {
            add.update(cx, |panel, cx| {
                let input = cx.new(|cx| TextInputState::new(window, cx));
                ModForm::update(panel, cx, |form| {
                    form.draft.paths.push(String::new());
                    form.paths.push(input);
                });
            })
            .ok();
        },
    )
    .disabled(!enabled)
    .build(focus, window, cx);
    let remove = panel.downgrade();
    let cancel = crate::screens::hero::button(
        &theme,
        "hero.mods.form.cancel",
        "Cancel",
        None,
        ButtonVariant::Secondary,
        move |_, cx| {
            remove
                .update(cx, |panel, cx| {
                    panel.form = None;
                    panel.errors.clear();
                    cx.notify();
                })
                .ok();
        },
    )
    .disabled(!enabled)
    .build(focus, window, cx);
    let submit = panel.downgrade();
    let save = crate::screens::hero::button(
        &theme,
        "hero.mods.form.save",
        "Save mod",
        None,
        ButtonVariant::Primary,
        move |_, cx| {
            submit
                .update(cx, |panel, cx| {
                    if let Some(form) = &panel.form {
                        panel.write(ModWrite::Save(form.id.clone(), form.draft.clone()), cx);
                    }
                })
                .ok();
        },
    )
    .disabled(!enabled || validation.is_err())
    .build(focus, window, cx);

    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(8.0))
        .child(name)
        .child(Field::new("hero.mods.form.category", "Category").child(category))
        .child(source)
        .children(paths)
        .child(checked)
        .children(error.map(|error| crate::screens::hero::muted(&theme, error.clone())))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(theme.spacing(8.0))
                .child(add_path)
                .child(cancel)
                .child(save),
        )
        .into_any_element()
}
