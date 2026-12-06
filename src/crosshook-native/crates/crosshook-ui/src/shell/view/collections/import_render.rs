//! Draws the import review from its shared state: name, description, the
//! summary, matched / ambiguous / unmatched entries and every launch default
//! the preset sets. All file text is sanitized before it is drawn.

use std::cell::RefCell;
use std::rc::Rc;

use crosshook_view_model::library::collection_import::{name_taken, summary, Pick};
use crosshook_widgets::a11y::Region;
use crosshook_widgets::focus::{A11y, FocusLayer, Role, Zone};
use crosshook_widgets::form::{Field, FieldStatus, TextInput, TextInputState};
use crosshook_widgets::overlay::ModalCx;
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{self, ButtonVariant, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, AnyElement, App, Entity, InteractiveElement as _, IntoElement as _, ParentElement as _,
    SharedString, Styled as _, WeakEntity, Window,
};

use super::super::Shell;
use super::import::{ImportEdit, ImportModal, TITLE};
use crate::screens::profiles::dialogs;

/// Longest file text drawn on one line; longer text ends in `…`, so a cut is visible.
const LINE_CHARS: usize = 300;

type Inputs = (Entity<TextInputState>, Entity<TextInputState>);

/// The review's body and buttons.
#[allow(clippy::too_many_arguments)] // The modal's draw context, passed through.
pub(super) fn draw(
    state: &Rc<RefCell<Option<ImportModal>>>,
    shell: &WeakEntity<Shell>,
    inputs: &Inputs,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let Some((review, draft, busy, error, taken)) = state.borrow().as_ref().map(|open| {
        (
            open.review.clone(),
            open.draft.clone(),
            open.busy,
            open.error.clone(),
            open.taken.clone(),
        )
    }) else {
        return div().into_any_element();
    };
    let button = |suffix: &str,
                  label: &str,
                  spoken: String,
                  variant: ButtonVariant,
                  enabled: bool,
                  run: Box<dyn Fn(&mut Shell, &mut gpui::Context<Shell>)>,
                  focus: &mut FocusLayer,
                  window: &mut Window,
                  cx: &mut App| {
        let shell = shell.clone();
        dialogs::button_described(
            mcx,
            focus,
            suffix,
            label,
            A11y::new(Role::Button, spoken),
            variant,
            enabled && !busy,
            move |_, cx| {
                shell.update(cx, |shell, cx| run(shell, cx)).ok();
            },
            window,
            cx,
        )
    };
    let text = |line: &str| dialogs::paragraph(&theme, one_line(line, LINE_CHARS));
    let heading = |line: &str| {
        styles::text(&theme, TextRole::Body)
            .apply(div())
            .child(line.to_owned())
            .into_any_element()
    };

    let name_error = name_taken(&draft.name, &taken);
    let mut body = vec![dialogs::paragraph(
        &theme,
        "Review matches before creating a new collection. Unmatched descriptors are skipped.",
    )];
    if let Some(error) = &error {
        let error = one_line(error, LINE_CHARS);
        body.push(
            Region::Alert
                .named(
                    styles::text(&theme, TextRole::Body)
                        .apply(
                            div()
                                .id("collections.import.error")
                                .debug_selector(|| "collections.import.error".into()),
                        )
                        .text_color(theme.color(ColorToken::Danger))
                        .child(error.clone()),
                    error,
                    cx,
                )
                .into_any_element(),
        );
    }
    body.push(field(
        mcx,
        shell,
        &inputs.0,
        "name",
        "Collection name",
        draft.name.clone(),
        name_error.clone(),
        busy,
        focus,
        window,
        cx,
    ));
    body.push(field(
        mcx,
        shell,
        &inputs.1,
        "description",
        "Description (optional)",
        draft.description.clone(),
        None,
        busy,
        focus,
        window,
        cx,
    ));
    for line in summary(&review) {
        body.push(text(&line));
    }
    if !review.matched.is_empty() {
        body.push(heading("Matched"));
        for (local, label) in &review.matched {
            body.push(text(&format!("{local} — {label}")));
        }
    }
    if !review.ambiguous.is_empty() {
        body.push(heading("Choose local profile"));
        for (index, entry) in review.ambiguous.iter().enumerate() {
            body.push(text(&format!(
                "{} (steam_app_id: {})",
                entry.label, entry.steam_app_id
            )));
            let chosen = draft.picks.get(index).copied().unwrap_or(Pick::Unset);
            let mut choices = Vec::new();
            let options =
                std::iter::once((Pick::Skip, "Skip this entry".to_owned())).chain(
                    entry.candidates.iter().enumerate().map(|(at, candidate)| {
                        (Pick::Profile(at), one_line(&candidate.label, 120))
                    }),
                );
            for (slot, (pick, label)) in options.enumerate() {
                let selected = chosen == pick;
                choices.push(button(
                    &format!("entry.{index}.{slot}"),
                    &label,
                    format!(
                        "{} for {}{}",
                        label,
                        one_line(&entry.label, 120),
                        if selected { ", selected" } else { "" }
                    ),
                    if selected {
                        ButtonVariant::Primary
                    } else {
                        ButtonVariant::Secondary
                    },
                    true,
                    Box::new(move |shell, cx| shell.edit_import(ImportEdit::Pick(index, pick), cx)),
                    focus,
                    window,
                    cx,
                ));
            }
            body.push(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(theme.spacing(8.0))
                    .children(choices)
                    .into_any_element(),
            );
        }
    }
    if !review.unmatched.is_empty() {
        body.push(heading("Unmatched (will be skipped)"));
        for label in &review.unmatched {
            body.push(text(label));
        }
    }
    if review.defaults.is_empty() {
        body.push(heading("Launch defaults: none"));
    } else {
        body.push(heading("Launch defaults this preset sets"));
        for (index, line) in review.defaults.iter().enumerate() {
            // Each line is observable, so tests can check nothing is left out.
            body.push(
                div()
                    .id(SharedString::from(format!(
                        "collections.import.default.{index}"
                    )))
                    .debug_selector(move || format!("collections.import.default.{index}"))
                    .child(dialogs::paragraph(&theme, default_line(line)))
                    .into_any_element(),
            );
        }
    }

    let can_import = draft.ready(&review) && name_error.is_none();
    let buttons = vec![
        button(
            "cancel",
            "Cancel",
            "Cancel import".to_owned(),
            ButtonVariant::Secondary,
            true,
            Box::new(Shell::cancel_import_review),
            focus,
            window,
            cx,
        ),
        button(
            "import",
            if busy {
                "Importing…"
            } else {
                "Import collection"
            },
            "Import collection".to_owned(),
            ButtonVariant::Primary,
            can_import,
            Box::new(Shell::confirm_import),
            focus,
            window,
            cx,
        ),
    ];
    dialogs::frame(&theme, TITLE, body, buttons)
}

/// A launch default as drawn: sanitized, never cut (the whole value is what gets stored).
pub(super) fn default_line(line: &str) -> String {
    one_line(line, usize::MAX)
}

/// A text field of the review; `error` marks it invalid with that message.
#[allow(clippy::too_many_arguments)] // Each is one visible property of the field.
fn field(
    mcx: &ModalCx,
    shell: &WeakEntity<Shell>,
    input: &Entity<TextInputState>,
    suffix: &'static str,
    label: &'static str,
    value: String,
    error: Option<String>,
    busy: bool,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let id = mcx.focus_id(suffix).as_str().to_owned();
    let change = shell.clone();
    let submit = shell.clone();
    let widget = TextInput::new(id.clone(), input, value)
        .label(label)
        .zone(Zone::Overlay)
        .layer(mcx.layer)
        .disabled(busy)
        .invalid(error.is_some())
        .on_change(move |value, _, cx| {
            let edit = if suffix == "name" {
                ImportEdit::Name(value)
            } else {
                ImportEdit::Description(value)
            };
            change
                .update(cx, |shell, cx| shell.edit_import(edit, cx))
                .ok();
        })
        .on_submit(move |_, cx| {
            submit.update(cx, Shell::confirm_import).ok();
        })
        .build(focus, window, cx);
    Field::new(id, label)
        .status(FieldStatus {
            error: error.map(SharedString::from),
            dirty: false,
        })
        .child(widget)
        .into_any_element()
}
