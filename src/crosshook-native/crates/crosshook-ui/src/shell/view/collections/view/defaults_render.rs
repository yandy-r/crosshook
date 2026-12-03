//! Draws the launch-defaults editor inside the view modal from a snapshot of
//! its state; every control reports a [`DraftEdit`] or an action to the shell.

use std::cell::RefCell;
use std::rc::Rc;

use crosshook_widgets::focus::{A11y, FocusLayer, Role, Zone};
use crosshook_widgets::form::{TextInput, TextInputState};
use crosshook_widgets::overlay::ModalCx;
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{self, ButtonVariant, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, AnyElement, App, Context, Entity, IntoElement as _, ParentElement as _, Styled as _,
    WeakEntity, Window,
};

use super::super::super::Shell;
use super::defaults::{
    effective_lines, method_options, other_overrides_note, DefaultsEditor, DraftEdit, HINT,
    ISOLATION_OPTIONS,
};
use crate::screens::profiles::dialogs;

/// What the section needs to draw.
pub(super) struct DefaultsCx<'a> {
    pub(super) mcx: &'a ModalCx,
    pub(super) theme: &'a Theme,
    pub(super) shell: WeakEntity<Shell>,
    pub(super) env_inputs: &'a Rc<RefCell<Vec<(Entity<TextInputState>, Entity<TextInputState>)>>>,
    pub(super) busy: bool,
}

type Run = Box<dyn Fn(&mut Shell, &mut Context<Shell>)>;

impl DefaultsCx<'_> {
    #[allow(clippy::too_many_arguments)] // Each is one visible property of the button.
    fn button(
        &self,
        suffix: &str,
        label: &str,
        spoken: String,
        variant: ButtonVariant,
        enabled: bool,
        run: Run,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let shell = self.shell.clone();
        dialogs::button_described(
            self.mcx,
            focus,
            suffix,
            label,
            A11y::new(Role::Button, spoken),
            variant,
            enabled && !self.busy,
            move |_, cx| {
                shell.update(cx, |shell, cx| run(shell, cx)).ok();
            },
            window,
            cx,
        )
    }

    fn edit(&self, edit: DraftEdit) -> Run {
        Box::new(move |shell, cx| shell.edit_collection_defaults(edit.clone(), cx))
    }

    fn row(&self, children: Vec<AnyElement>) -> AnyElement {
        div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(self.theme.spacing(8.0))
            .children(children)
            .into_any_element()
    }

    fn error(&self, text: &str) -> AnyElement {
        styles::text(self.theme, TextRole::Body)
            .apply(div())
            .text_color(self.theme.color(ColorToken::Danger))
            .child(one_line(text, 200))
            .into_any_element()
    }
}

/// The disclosure button and, when open, the editor.
pub(super) fn defaults_section(
    dcx: &DefaultsCx<'_>,
    editor: &DefaultsEditor,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    let heading = editor.heading();
    let mut out = vec![dcx.button(
        "defaults.toggle",
        heading,
        format!(
            "{heading}, {}",
            if editor.expanded {
                "expanded"
            } else {
                "collapsed"
            }
        ),
        ButtonVariant::Ghost,
        true,
        Box::new(Shell::toggle_collection_defaults),
        focus,
        window,
        cx,
    )];
    if !editor.expanded {
        return out;
    }
    if let Some(error) = &editor.load_error {
        out.push(dcx.error(error));
    }
    if editor.saved.is_none() {
        if editor.load_error.is_none() {
            out.push(dialogs::paragraph(dcx.theme, "Loading defaults…"));
        }
        return out;
    }
    out.push(dialogs::paragraph(dcx.theme, HINT));
    out.extend(choice_rows(dcx, editor, focus, window, cx));
    out.extend(env_rows(dcx, editor, focus, window, cx));
    if let Some(note) = other_overrides_note(editor) {
        out.push(dialogs::paragraph(dcx.theme, note));
    }
    let blocked = editor.draft.blocked();
    if let Some(reason) = blocked {
        out.push(dialogs::paragraph(dcx.theme, reason));
    }
    out.push(dcx.row(vec![
        dcx.button(
            "defaults.clear",
            "Clear all",
            "Clear all launch defaults".to_owned(),
            ButtonVariant::Ghost,
            true,
            dcx.edit(DraftEdit::ClearAll),
            focus,
            window,
            cx,
        ),
        dcx.button(
            "defaults.reset",
            "Reset draft",
            "Reset draft".to_owned(),
            ButtonVariant::Ghost,
            true,
            dcx.edit(DraftEdit::Reset),
            focus,
            window,
            cx,
        ),
        dcx.button(
            "defaults.save",
            if editor.saving { "Saving…" } else { "Save" },
            "Save launch defaults".to_owned(),
            ButtonVariant::Primary,
            !editor.saving && blocked.is_none(),
            Box::new(Shell::save_collection_defaults),
            focus,
            window,
            cx,
        ),
    ]));
    if let Some(error) = &editor.save_error {
        out.push(dcx.error(error));
    }
    out.extend(effective_section(dcx, editor, focus, window, cx));
    out
}

/// Method and network isolation, one button per choice; the chosen one is primary.
fn choice_rows(
    dcx: &DefaultsCx<'_>,
    editor: &DefaultsEditor,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    let mut methods = vec![dialogs::paragraph(dcx.theme, "Method")];
    for (suffix, label, value) in method_options() {
        let chosen = editor.draft.method == value;
        methods.push(dcx.button(
            &suffix,
            label,
            format!("Method {label}{}", if chosen { ", selected" } else { "" }),
            if chosen {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Secondary
            },
            true,
            dcx.edit(DraftEdit::Method(value)),
            focus,
            window,
            cx,
        ));
    }
    let mut isolation = vec![dialogs::paragraph(dcx.theme, "Network isolation")];
    for (suffix, label, value) in ISOLATION_OPTIONS {
        let chosen = editor.draft.network_isolation == value;
        isolation.push(dcx.button(
            suffix,
            label,
            format!(
                "Network isolation {label}{}",
                if chosen { ", selected" } else { "" }
            ),
            if chosen {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Secondary
            },
            true,
            dcx.edit(DraftEdit::NetworkIsolation(value)),
            focus,
            window,
            cx,
        ));
    }
    vec![dcx.row(methods), dcx.row(isolation)]
}

/// The env var rows (name, value, Remove) and Add env var.
fn env_rows(
    dcx: &DefaultsCx<'_>,
    editor: &DefaultsEditor,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    let mut out = vec![dialogs::paragraph(dcx.theme, "Custom env vars (additive)")];
    if editor.draft.env.is_empty() {
        out.push(dialogs::paragraph(
            dcx.theme,
            "No collection env vars set. Profile env vars still apply.",
        ));
    }
    let inputs = {
        let mut inputs = dcx.env_inputs.borrow_mut();
        super::defaults::sync_env_inputs(&mut inputs, editor.draft.env.len(), window, cx);
        inputs.clone()
    };
    for (index, (row, (key_state, value_state))) in
        editor.draft.env.iter().zip(inputs.iter()).enumerate()
    {
        let key_name = if row.key.trim().is_empty() {
            format!("Environment variable name (row {})", index + 1)
        } else {
            format!("Environment variable name: {}", one_line(&row.key, 80))
        };
        let key = text_field(
            dcx,
            &format!("defaults.env.{index}.key"),
            key_state,
            &row.key,
            key_name,
            DraftEdit::EnvKey(index, String::new()),
            focus,
            window,
            cx,
        );
        let value = text_field(
            dcx,
            &format!("defaults.env.{index}.value"),
            value_state,
            &row.value,
            format!("Env var value for {}", one_line(&row.key, 80)),
            DraftEdit::EnvValue(index, String::new()),
            focus,
            window,
            cx,
        );
        let remove = dcx.button(
            &format!("defaults.env.{index}.remove"),
            "Remove",
            format!("Remove env var {}", one_line(&row.key, 80)),
            ButtonVariant::Ghost,
            true,
            dcx.edit(DraftEdit::RemoveEnv(index)),
            focus,
            window,
            cx,
        );
        out.push(dcx.row(vec![key, value, remove]));
    }
    out.push(dcx.button(
        "defaults.env.add",
        "+ Add env var",
        "Add env var".to_owned(),
        ButtonVariant::Ghost,
        true,
        dcx.edit(DraftEdit::AddEnv),
        focus,
        window,
        cx,
    ));
    out
}

/// One env text field; `edit` names which field (its text is replaced by the typed value).
#[allow(clippy::too_many_arguments)] // Each is one visible property of the field.
fn text_field(
    dcx: &DefaultsCx<'_>,
    suffix: &str,
    state: &Entity<TextInputState>,
    value: &str,
    label: String,
    edit: DraftEdit,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let shell = dcx.shell.clone();
    TextInput::new(
        dcx.mcx.focus_id(suffix).as_str().to_owned(),
        state,
        value.to_owned(),
    )
    .label(label)
    .zone(Zone::Overlay)
    .layer(dcx.mcx.layer)
    .disabled(dcx.busy)
    .on_change(move |typed, _, cx| {
        let edit = match &edit {
            DraftEdit::EnvKey(index, _) => DraftEdit::EnvKey(*index, typed),
            DraftEdit::EnvValue(index, _) => DraftEdit::EnvValue(*index, typed),
            other => other.clone(),
        };
        shell
            .update(cx, |shell, cx| shell.edit_collection_defaults(edit, cx))
            .ok();
    })
    .build(focus, window, cx)
}

/// The effective values of one member, with Previous / Next to change member.
fn effective_section(
    dcx: &DefaultsCx<'_>,
    editor: &DefaultsEditor,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    let Some(member) = editor.effective_for.as_deref() else {
        return vec![dialogs::paragraph(
            dcx.theme,
            "Add a profile to see its effective launch settings.",
        )];
    };
    let mut out = vec![dcx.row(vec![
        dialogs::paragraph(
            dcx.theme,
            format!("Effective for {} (saved defaults)", one_line(member, 120)),
        ),
        dcx.button(
            "defaults.effective.previous",
            "Previous",
            "Previous member".to_owned(),
            ButtonVariant::Ghost,
            true,
            Box::new(|shell, cx| shell.step_collection_effective(-1, cx)),
            focus,
            window,
            cx,
        ),
        dcx.button(
            "defaults.effective.next",
            "Next",
            "Next member".to_owned(),
            ButtonVariant::Ghost,
            true,
            Box::new(|shell, cx| shell.step_collection_effective(1, cx)),
            focus,
            window,
            cx,
        ),
    ])];
    match effective_lines(editor) {
        None => out.push(dialogs::paragraph(dcx.theme, "Loading effective values…")),
        Some(Err(error)) => out.push(dcx.error(&error)),
        Some(Ok(lines)) => out.extend(
            lines
                .into_iter()
                .map(|line| dialogs::paragraph(dcx.theme, line)),
        ),
    }
    out
}
