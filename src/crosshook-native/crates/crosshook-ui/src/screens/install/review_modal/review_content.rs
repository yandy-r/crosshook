//! The install review modal's rendering (Classic `ProfileReviewModal`).

use super::candidates::candidate_list;
use super::*;
use crosshook_widgets::a11y::Region;

/// The modal's content, rebuilt every frame from the session.
pub(super) fn review_content(
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
    state: &Rc<RefCell<Option<ReviewSession>>>,
    env_table: &Entity<crosshook_widgets::form::KeyValueTableState>,
    name_input: &Entity<TextInputState>,
    executable_input: &Entity<TextInputState>,
    candidate_rows: &VirtualListState,
    weak: &WeakEntity<InstallScreen>,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let editor = review_editor::ensure(state, weak, window, cx);
    let shown = {
        let state = state.borrow();
        let Some(session) = state.as_ref() else {
            return div().into_any_element();
        };
        Shown {
            name: session.name.clone(),
            name_error: session.name_error(),
            executable: session.draft.executable_path().to_owned(),
            working_directory: session.draft.working_directory().to_owned(),
            candidates: Rc::new(session.draft.candidates().to_vec()),
            selected: session.draft.selected_candidate().map(|c| c.index),
            save_error: session.save_error.clone(),
            can_save: session.can_save(),
            saving: session.saving,
            dirty: session.dirty(),
            log_path: session.helper_log_path.clone(),
            message: session.message.clone(),
        }
    };
    let sections = editor.map(|view| {
        let executable = state
            .borrow()
            .as_ref()
            .map(|session| session.draft.executable_path().to_owned())
            .unwrap_or_default();
        let (profile, pending) =
            review_editor::sections(state, &view, &executable, mcx, focus, window, cx);
        // Classic's review also edits the custom environment variables; they
        // follow the editor's last section.
        let env = (!pending).then(|| weak.upgrade()).flatten().map(|screen| {
            focus.with_modal_scope(
                crosshook_widgets::focus::ModalZone::Overlay,
                mcx.layer,
                |focus| {
                    super::super::render::section(
                        &theme,
                        super::super::launch_rows::ENV_TITLE,
                        super::super::launch_rows::env_table_with(
                            &screen,
                            REVIEW_ENV_ID,
                            env_table,
                            Zone::Content,
                            &theme,
                            focus,
                            window,
                            cx,
                        ),
                    )
                },
            )
        });
        div()
            .flex()
            .flex_col()
            .gap(theme.spacing(14.0))
            .child(profile)
            .children(env)
            .into_any_element()
    });
    build_body(
        mcx,
        focus,
        window,
        cx,
        &theme,
        &shown,
        sections,
        state,
        name_input,
        executable_input,
        candidate_rows,
        weak,
    )
}

/// Focus id of the review's environment table.
pub(in crate::screens::install) const REVIEW_ENV_ID: &str = "install.review.env";

/// What one frame of the modal shows, read from the session in one borrow.
pub(super) struct Shown {
    name: String,
    name_error: Option<String>,
    executable: String,
    working_directory: String,
    pub(super) candidates: Rc<Vec<crosshook_view_model::install::InstallCandidate>>,
    pub(super) selected: Option<usize>,
    save_error: Option<String>,
    can_save: bool,
    saving: bool,
    dirty: bool,
    log_path: String,
    message: String,
}

fn build_body(
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
    theme: &Theme,
    shown: &Shown,
    sections: Option<AnyElement>,
    state: &Rc<RefCell<Option<ReviewSession>>>,
    name_input: &Entity<TextInputState>,
    executable_input: &Entity<TextInputState>,
    candidate_rows: &VirtualListState,
    weak: &WeakEntity<InstallScreen>,
) -> AnyElement {
    let name_id = mcx.focus_id(NAME_FIELD).as_str().to_owned();
    let change_state = state.clone();
    let notify = weak.clone();
    // The inputs stay enabled while saving: a disabled input drops focus, and
    // a failed save must leave Enter in the name field able to retry. Save
    // itself is guarded (`can_save`, `review_save`).
    let name_field = TextInput::new(name_id.clone(), name_input, shown.name.clone())
        .label("Profile name")
        .zone(Zone::Overlay)
        .layer(mcx.layer)
        .invalid(shown.name_error.is_some())
        .on_change(move |value, _, cx| {
            if let Some(session) = change_state.borrow_mut().as_mut() {
                session.edit_name(value);
            }
            notify.update(cx, |_, cx| cx.notify()).ok();
        })
        .on_submit({
            let weak = weak.clone();
            move |_, cx| {
                weak.update(cx, super::InstallScreen::review_save).ok();
            }
        })
        .build(focus, window, cx);
    let name_field = Field::new(name_id, "Profile name")
        .help("The name the profile is saved under.")
        .status(FieldStatus {
            error: shown.name_error.clone().map(SharedString::from),
            dirty: false,
        })
        .child(name_field)
        .into_any_element();
    let exe_id = mcx.focus_id(EXECUTABLE_FIELD).as_str().to_owned();
    let exe_state = state.clone();
    let exe_screen = weak.clone();
    let executable_field =
        TextInput::new(exe_id.clone(), executable_input, shown.executable.clone())
            .label("Final executable")
            .placeholder("/home/user/.local/share/crosshook/prefixes/example/drive_c/Game/Game.exe")
            .zone(Zone::Overlay)
            .layer(mcx.layer)
            .on_change(move |value, _, cx| {
                if let Some(session) = exe_state.borrow_mut().as_mut() {
                    session.edit_draft(|draft| draft.set_executable_path(value.clone()));
                }
                exe_screen
                    .update(cx, |screen, cx| {
                        screen.send_install(
                            InstallIntent::SetField {
                                field: InstallField::InstalledGameExecutablePath,
                                value,
                            },
                            cx,
                        );
                    })
                    .ok();
            })
            .on_submit({
                let weak = weak.clone();
                move |_, cx| {
                    weak.update(cx, super::InstallScreen::review_save).ok();
                }
            })
            .build(focus, window, cx);
    let executable_field = Field::new(exe_id, "Final executable")
        .help(
            "Selecting a candidate fills this field; it stays editable for the final review step.",
        )
        .status(FieldStatus {
            error: None,
            dirty: false,
        })
        .child(executable_field)
        .into_any_element();
    let candidates = (!shown.candidates.is_empty()).then(|| {
        candidate_list(
            mcx,
            focus,
            window,
            cx,
            theme,
            shown,
            state,
            candidate_rows,
            weak,
        )
    });
    let description = if shown.executable.trim().is_empty() {
        "The review draft is still incomplete. Select the final executable before saving, and the \
         draft will stay open until you finish."
            .to_owned()
    } else {
        format!(
            "{} Saving persists the profile and opens its Library details.",
            shown.message
        )
        .trim()
        .to_owned()
    };
    let tone = if shown.save_error.is_some() {
        Tone::Danger
    } else if shown.dirty || shown.executable.trim().is_empty() {
        Tone::Warning
    } else {
        Tone::Neutral
    };
    let chip = styles::tone(theme, tone)
        .apply(styles::text(theme, TextRole::Caption).apply(div()))
        .border(theme.scaled(1.0))
        .rounded(theme.length(LengthToken::RadiusMd))
        .px(theme.spacing(8.0))
        .py(theme.spacing(2.0))
        .child(if shown.saving {
            "Saving".to_owned()
        } else if shown.dirty {
            "Unsaved edits".to_owned()
        } else {
            "Ready to save".to_owned()
        });
    let eyebrow = div()
        .flex()
        .items_center()
        .gap(theme.spacing(8.0))
        .child(
            styles::text(theme, TextRole::Eyebrow)
                .apply(div())
                .child("Install review"),
        )
        .child(chip)
        .into_any_element();
    let cancel_screen = weak.clone();
    let cancel = dialogs::button(
        mcx,
        focus,
        CANCEL,
        "Cancel",
        ButtonVariant::Secondary,
        !shown.saving,
        move |_, cx| {
            cancel_screen
                .update(cx, super::InstallScreen::review_close_requested)
                .ok();
        },
        window,
        cx,
    );
    let save_screen = weak.clone();
    let save = dialogs::button(
        mcx,
        focus,
        SAVE,
        if shown.saving { "Saving..." } else { "Save" },
        ButtonVariant::Primary,
        shown.can_save,
        move |_, cx| {
            save_screen
                .update(cx, super::InstallScreen::review_save)
                .ok();
        },
        window,
        cx,
    );
    let mut body = vec![
        eyebrow,
        dialogs::paragraph(theme, description),
        name_field,
        executable_field,
        row(theme, "Working directory", &shown.working_directory),
        row(theme, "Installer log", &shown.log_path),
    ];
    if let Some(candidates) = candidates {
        body.push(
            styles::text(theme, TextRole::Caption)
                .apply(div())
                .child(format!(
                    "Discovered executables ({}; the first one is recommended)",
                    shown.candidates.len()
                ))
                .into_any_element(),
        );
        body.push(candidates);
    }
    // The rest of the profile (Classic `ProfileFormSections`).
    body.extend(sections);
    if let Some(error) = &shown.save_error {
        body.push(
            Region::Alert
                .named(
                    styles::text(theme, TextRole::Body)
                        .apply(div().id("install.review.save-error"))
                        .text_color(theme.color(ColorToken::Danger))
                        .child(error.clone()),
                    error.clone(),
                    cx,
                )
                .into_any_element(),
        );
    }
    dialogs::frame(theme, TITLE, body, vec![cancel, save])
}

fn row(theme: &Theme, label: &str, value: &str) -> AnyElement {
    div()
        .flex()
        .gap(theme.spacing(12.0))
        .child(
            styles::text(theme, TextRole::Caption)
                .apply(div())
                .min_w(theme.spacing(150.0))
                .child(label.to_owned()),
        )
        .child(
            div()
                .overflow_hidden()
                .child(crate::screens::profiles::review::shown_value(value)),
        )
        .into_any_element()
}
