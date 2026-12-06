use crosshook_view_model::community::wizard::{Effect, Intent, Step};
use crosshook_view_model::launch::preview::Severity;
use crosshook_view_model::profile::editor::{
    AutoPopulateResult, CardState, EditorSection, ProfileField,
};
use crosshook_widgets::a11y::Region;
use crosshook_widgets::focus::{A11y, FocusLayer, ModalZone, Role};
use crosshook_widgets::form::{Field, TextInput};
use crosshook_widgets::overlay::ModalCx;
use crosshook_widgets::text::sanitize;
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, TextRole, Tone};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, InteractiveElement as _, IntoElement as _,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, WeakEntity, Window,
};

use super::ImportWizard;

const DIGEST_FIELD: &str = "community.import.trainer-digest";
const DIGEST_LABEL: &str = "Trainer SHA-256 (optional)";

pub(super) fn build(
    target: &WeakEntity<ImportWizard>,
    modal: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let Some(wizard) = target.upgrade() else {
        return div().into_any_element();
    };
    let model = &wizard.read(cx).model;
    let theme = Theme::global(cx).clone();
    let step = model.step;
    let busy = model.busy;
    let resolved_count = model.resolved_count;
    let resolution = (step == Step::Resolve)
        .then(|| model.resolution.clone())
        .flatten();
    let validation = model.validation.clone();
    let error = model.error.as_ref().map(|error| error.message.clone());
    let next = wizard.read(cx).next(cx);
    let editor = wizard.read(cx).editor.clone();
    let review = wizard.read(cx).review.clone();
    let scroll = wizard.read(cx).scroll.clone();
    let can_next = if step == Step::Validate {
        model.can_continue_from_validation()
    } else {
        matches!(next, Intent::Next { ready: true, .. })
    };
    let can_resolve = matches!(
        next,
        Intent::Next {
            can_resolve: true,
            ..
        }
    );
    let body = match step {
        Step::Details => {
            let (name, digest) = focus.with_modal_scope(ModalZone::Overlay, modal.layer, |focus| {
                let name = editor.update(cx, |view, cx| view.build_name_field(focus, window, cx));
                let (digest_input, trainer_digest) = {
                    let wizard = wizard.read(cx);
                    (wizard.digest_input.clone(), wizard.trainer_digest.clone())
                };
                let target = target.clone();
                let digest = TextInput::new(DIGEST_FIELD, &digest_input, trainer_digest)
                    .label(DIGEST_LABEL)
                    .on_change(move |value, _, cx| {
                        _ = target.update(cx, |wizard, cx| {
                            wizard.trainer_digest = value;
                            cx.notify();
                        });
                    })
                    .build(focus, window, cx);
                (name, digest)
            });
            div()
                .flex()
                .flex_col()
                .gap(theme.spacing(12.0))
                .children(
                    review
                        .details()
                        .into_iter()
                        .map(|(label, value)| fact(label, &value)),
                )
                .child(name)
                .child(Field::new(DIGEST_FIELD, DIGEST_LABEL).child(digest))
                .when(!review.reset_settings().is_empty(), |view| {
                    let label = format!(
                        "The import uses defaults for these settings. {}",
                        review.reset_settings().join(", ")
                    );
                    view.child(
                        Region::Status.named(
                            styles::tone(&theme, Tone::Warning)
                                .apply(div().id("community.import.reset-settings"))
                                .debug_selector(|| "community.import.reset-settings".to_owned())
                                .flex()
                                .flex_col()
                                .p(theme.spacing(10.0))
                                .child("The import uses defaults for these settings.")
                                .children(
                                    review
                                        .reset_settings()
                                        .iter()
                                        .map(|setting| div().child(*setting)),
                                ),
                            label,
                            cx,
                        ),
                    )
                })
                .when(!review.prefix_dependencies().is_empty(), |view| {
                    view.child(prefix_warning(review.prefix_dependencies(), &theme, cx))
                })
                .into_any_element()
        }
        Step::Resolve => {
            let status = if busy == Some(Effect::Resolve) {
                "Looking for Steam App ID, compatdata, and Proton…".to_owned()
            } else if resolved_count == 0 {
                "No missing Steam fields have been filled.".to_owned()
            } else {
                format!("{resolved_count} missing fields filled")
            };
            let retry = control(
                target,
                modal,
                &theme,
                "resolve",
                "Auto-resolve",
                Intent::Resolve,
                !can_resolve || busy.is_some(),
                focus,
                window,
                cx,
            );
            div()
                .flex()
                .flex_col()
                .gap(theme.spacing(12.0))
                .child(status)
                .children(resolution.as_ref().map(resolution_report))
                .child(retry)
                .into_any_element()
        }
        Step::Adjust => focus.with_modal_scope(ModalZone::Overlay, modal.layer, |focus| {
            editor.update(cx, |view, cx| {
                view.build_sections(
                    &[
                        EditorSection::Identity,
                        EditorSection::Runtime,
                        EditorSection::Trainer,
                    ],
                    &[
                        ProfileField::WorkingDirectory,
                        ProfileField::NetworkIsolation,
                        ProfileField::TrainerGamescope,
                    ],
                    focus,
                    window,
                    cx,
                )
            })
        }),
        Step::Validate => {
            let status = match (busy, validation.as_ref(), error.as_ref()) {
                (Some(Effect::Validate), _, _) => "Checking launch settings…",
                (_, Some(result), _) if result.issues.is_empty() => "Launch validation passed",
                (_, Some(_), _) => "Review the launch validation results below.",
                (_, None, Some(_)) => "Launch validation could not complete.",
                _ => "Run launch validation to continue.",
            };
            let retry = control(
                target,
                modal,
                &theme,
                "validate",
                "Validate again",
                Intent::Validate,
                busy.is_some(),
                focus,
                window,
                cx,
            );
            let issues = validation
                .into_iter()
                .flat_map(|result| result.issues)
                .map(|issue| {
                    let tone = match issue.severity {
                        Severity::Fatal => Tone::Danger,
                        Severity::Warning => Tone::Warning,
                        Severity::Info => Tone::Neutral,
                    };
                    styles::tone(&theme, tone)
                        .apply(div())
                        .p(theme.spacing(8.0))
                        .child(issue.message)
                });
            div()
                .flex()
                .flex_col()
                .gap(theme.spacing(8.0))
                .child(status)
                .children(issues)
                .child(retry)
                .into_any_element()
        }
        Step::Summary => {
            let draft = editor.read(cx).editor().draft();
            let text = |field| draft.text(field).unwrap_or_default();
            let missing = [
                ProfileField::ExecutablePath,
                ProfileField::SteamAppId,
                ProfileField::SteamCompatdataPath,
                ProfileField::SteamProtonPath,
                ProfileField::RuntimePrefixPath,
            ]
            .into_iter()
            .filter(|field| text(*field).trim().is_empty())
            .count();
            div()
                .flex()
                .flex_col()
                .gap(theme.spacing(8.0))
                .child(fact("Profile name", text(ProfileField::ProfileName)))
                .child(fact("Game", text(ProfileField::GameName)))
                .child(fact("Executable", text(ProfileField::ExecutablePath)))
                .child(fact("Prefix", text(ProfileField::RuntimePrefixPath)))
                .child(format!("Auto-resolved fields: {resolved_count}"))
                .child(format!("Unresolved paths and Steam fields: {missing}"))
                .into_any_element()
        }
    };
    let cancel = control(
        target,
        modal,
        &theme,
        "cancel",
        "Cancel",
        Intent::Cancel,
        busy == Some(Effect::Save),
        focus,
        window,
        cx,
    );
    let back = (step != Step::Details).then(|| {
        control(
            target,
            modal,
            &theme,
            "back",
            "Back",
            Intent::Back,
            busy.is_some(),
            focus,
            window,
            cx,
        )
    });
    let advance = if step == Step::Summary {
        control(
            target,
            modal,
            &theme,
            "save",
            "Save imported profile",
            Intent::Save,
            busy.is_some(),
            focus,
            window,
            cx,
        )
    } else {
        control(
            target,
            modal,
            &theme,
            "next",
            "Next",
            next,
            !can_next || busy.is_some(),
            focus,
            window,
            cx,
        )
    };
    let fixed = ["cancel", "back", "next", "save"].map(|suffix| modal.focus_id(suffix));
    focus.track_scroll_on_layer(&scroll, modal.layer, move |id| !fixed.contains(id));
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(12.0))
        .p(theme.spacing(16.0))
        .child(
            styles::text(&theme, TextRole::Heading)
                .apply(div())
                .child(step.title()),
        )
        .child(format!("Step {} of 5", step.number()))
        .child(
            div()
                .id("community.import.step")
                .max_h(window.viewport_size().height * 0.55)
                .overflow_y_scroll()
                .track_scroll(&scroll)
                .child(body),
        )
        .when_some(error, |view, error| {
            view.child(validation_message(error, &theme, cx))
        })
        .child(
            div()
                .flex()
                .gap(theme.spacing(8.0))
                .child(cancel)
                .children(back)
                .child(advance),
        )
        .into_any_element()
}

fn fact(label: &str, value: &str) -> AnyElement {
    let value = sanitize(value, 200, "—");
    div().child(format!("{label} · {value}")).into_any_element()
}

fn prefix_warning(dependencies: &[String], theme: &Theme, cx: &App) -> AnyElement {
    let dependencies = dependencies
        .iter()
        .map(|item| sanitize(item, 72, "Unknown dependency"))
        .collect::<Vec<_>>()
        .join(", ");
    let description = "This profile requires packages in your Wine prefix. Import profiles only from sources you trust.";
    let label = format!("Required prefix dependencies. {description} {dependencies}");
    Region::Alert
        .named(
            styles::tone(theme, Tone::Warning)
                .apply(div().id("community.import.prefix-dependencies"))
                .p(theme.spacing(10.0))
                .debug_selector(|| "community.import.prefix-dependencies".to_owned())
                .flex()
                .flex_col()
                .gap(theme.spacing(6.0))
                .child("Required prefix dependencies")
                .child(description)
                .child(dependencies),
            label,
            cx,
        )
        .into_any_element()
}

fn validation_message(message: String, theme: &Theme, cx: &App) -> AnyElement {
    let message = sanitize(&message, 240, "The import could not continue.");
    let alert = styles::tone(theme, Tone::Danger)
        .apply(div().id("community.import.error"))
        .p(theme.spacing(8.0))
        .child(message.clone());
    crosshook_widgets::parts::observed(Region::Alert.named(alert, message, cx))
}

fn resolution_report(scan: &AutoPopulateResult) -> AnyElement {
    let found = [
        ("Steam App ID", scan.app_id.state),
        ("Compatdata", scan.compatdata_path.state),
        ("Proton", scan.proton_path.state),
    ];
    div()
        .flex()
        .flex_col()
        .children(found.map(|(label, state)| fact(label, CardState::Discovered(state).label())))
        .children(
            scan.manual_hints
                .iter()
                .map(|hint| div().child(sanitize(hint, 240, ""))),
        )
        .into_any_element()
}

fn control(
    target: &WeakEntity<ImportWizard>,
    modal: &ModalCx,
    theme: &Theme,
    suffix: &str,
    label: &'static str,
    intent: Intent,
    disabled: bool,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let target = target.clone();
    let face = styles::button(theme, ButtonVariant::Secondary, ButtonSize::Compact)
        .apply(div().id("button-face"), !disabled)
        .flex()
        .items_center()
        .when(disabled, |el| el.opacity(0.5))
        .child(label);
    modal
        .focusable(suffix, A11y::new(Role::Button, label), face)
        .disabled(disabled)
        .on_activate(move |_, cx| {
            _ = target.update(cx, |wizard, cx| wizard.send(intent.clone(), cx));
        })
        .build(focus, window, cx)
}
