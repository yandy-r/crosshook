//! The Install page renderer: the form fields from the `InstallField`
//! catalogue (conditional on the runner), the required-field hint, the status
//! card with the streamed installer output, and the actions. All dynamic text
//! comes from the pure model or the sanitized service stream.

use crosshook_view_model::install::launch_draft::PRESET_SECTION_TITLE;
use crosshook_view_model::install::{InstallField, InstallIntent, InstallStage};
use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::profile::editor::{launch_method_id, LAUNCH_METHOD_OPTIONS};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::form::{Select, SelectOption};
use crosshook_widgets::theme::styles::{ButtonVariant, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, AnyElement, App, Entity, InteractiveElement as _, IntoElement as _, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window,
};

use super::field_rows::{action_button, proton_row, status_card, ProtonRow, Row, Status};
use super::render::{scroll_body, section};
use super::{Flow, InstallScreen, INSTALL_PREFIX};

const HERO_COPY: &str = "Install a game from its Windows installer through Proton, then review the generated profile before it joins your Library.";
const CANCEL_WARNING: &str = "Cancel sends SIGTERM so the installer can clean up, then SIGKILL after the grace period, and sweeps every Wine helper that references the prefix.";
const LOG_TITLE: &str = "Installer output";
const LOG_ID: &str = "install.game.log";

pub(super) fn build(
    screen: &Entity<InstallScreen>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let method = screen.read(cx).install_model().form().launch_method();
    let mut children = vec![hero(&theme), hint(screen, cx)];
    children.extend(super::lutris_page::status(screen, &theme, cx));
    children.extend([
        section(&theme, "Identity", identity(screen, focus, window, cx)),
        section(
            &theme,
            "Runtime",
            runtime(screen, method, focus, window, cx),
        ),
        section(
            &theme,
            "Installer media",
            field(screen, InstallField::InstallerPath, focus, window, cx),
        ),
        section(
            &theme,
            PRESET_SECTION_TITLE,
            super::launch_rows::preset(screen, focus, window, cx),
        ),
        section(
            &theme,
            super::launch_rows::ENV_TITLE,
            super::launch_rows::env_table(screen, &theme, focus, window, cx),
        ),
        section(
            &theme,
            "Optional details",
            optional(screen, method, focus, window, cx),
        ),
        status(screen, &theme, focus, window, cx),
        actions(screen, &theme, focus, window, cx),
    ]);
    scroll_body(screen, &theme, children, cx)
}

use crosshook_widgets::theme::styles;

fn hero(theme: &Theme) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(6.0))
        .child(
            styles::text(theme, TextRole::Eyebrow)
                .apply(div())
                .child("Install game"),
        )
        .child(
            styles::text(theme, TextRole::Muted)
                .apply(div())
                .child(HERO_COPY),
        )
        .into_any_element()
}

/// The required-field hint (Classic `installRequiredHintId`), or nothing once
/// the gate is ready.
fn hint(screen: &Entity<InstallScreen>, cx: &App) -> AnyElement {
    let hint = screen.read(cx).install_model().required_fields().hint();
    div()
        .children((!hint.is_empty()).then(|| {
            styles::text(&Theme::global(cx).clone(), TextRole::Muted)
                .apply(
                    div()
                        .id("install.game.required-hint")
                        .role(gpui::Role::Status),
                )
                .child(hint)
        }))
        .into_any_element()
}

fn identity(
    screen: &Entity<InstallScreen>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let name = field(screen, InstallField::ProfileName, focus, window, cx);
    let game = field(screen, InstallField::DisplayName, focus, window, cx);
    let runner = runner_select(screen, focus, window, cx);
    let theme = Theme::global(cx).clone();
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(14.0))
        .child(name)
        .child(game)
        .child(runner)
        .into_any_element()
}

/// Classic's install runner choices: Native is not offered because the
/// installer always runs through Proton (its validation requires Proton and a
/// prefix, and Classic passes `hideNative`).
fn runner_options() -> Vec<SelectOption<String>> {
    LAUNCH_METHOD_OPTIONS
        .iter()
        .filter(|(method, _)| *method != LaunchMethod::Native)
        .map(|(method, label)| SelectOption::new(launch_method_id(*method).to_owned(), *label))
        .collect()
}

fn runner_select(
    screen: &Entity<InstallScreen>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (selected, editable, select) = {
        let screen = screen.read(cx);
        (
            launch_method_id(screen.install_model().form().launch_method()).to_owned(),
            screen.install_model().form_editable(),
            screen.install.runner_select.clone(),
        )
    };
    let options = runner_options();
    let weak = screen.downgrade();
    let select = Select::new(
        format!("{INSTALL_PREFIX}runner_method"),
        &select,
        options,
        Some(&selected),
    )
    .label("Runner Method")
    .placeholder("Choose the runner")
    .disabled(!editable)
    .on_change(move |method: &String, _, cx| {
        weak.update(cx, |screen, cx| {
            screen.send_install(
                InstallIntent::SetField {
                    field: InstallField::RunnerMethod,
                    value: method.clone(),
                },
                cx,
            );
        })
        .ok();
    })
    .build(focus, window, cx);
    crosshook_widgets::form::Field::new(format!("{INSTALL_PREFIX}runner_method"), "Runner Method")
        .help("The runner decides which runtime fields are required; the install never offers a native prefix.")
        .status(crosshook_widgets::form::FieldStatus {
            error: None,
            dirty: false,
        })
        .child(select)
        .into_any_element()
}

fn runtime(
    screen: &Entity<InstallScreen>,
    method: LaunchMethod,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let mut rows: Vec<AnyElement> = Vec::new();
    match method {
        LaunchMethod::ProtonRun => {
            rows.push(proton(screen, focus, window, cx));
            rows.push(field(screen, InstallField::PrefixPath, focus, window, cx));
        }
        LaunchMethod::SteamApplaunch => {
            rows.push(field(screen, InstallField::SteamAppId, focus, window, cx));
            rows.push(field(screen, InstallField::PrefixPath, focus, window, cx));
            rows.push(proton(screen, focus, window, cx));
        }
        LaunchMethod::Native => {
            rows.push(
                styles::text(&theme, TextRole::Muted)
                    .apply(div())
                    .child("A native install needs no Proton or prefix; the suggested default prefix path is still resolved for the generated profile.")
                    .into_any_element(),
            );
        }
    }
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(14.0))
        .children(rows)
        .into_any_element()
}

/// The Proton discovery select and the Proton path field.
fn proton(
    screen: &Entity<InstallScreen>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (row, select) = {
        let screen = screen.read(cx);
        (
            ProtonRow::new(
                "install.game.proton_path",
                screen.install_model().form_editable(),
                &screen.install.proton,
                screen.install_model().field_text(InstallField::ProtonPath),
            ),
            screen.install.proton_select.clone(),
        )
    };
    let theme = Theme::global(cx).clone();
    let detected = proton_row(
        screen,
        row,
        &select,
        |screen, path, cx| {
            screen.send_install(
                InstallIntent::SetField {
                    field: InstallField::ProtonPath,
                    value: path,
                },
                cx,
            );
        },
        |screen, cx| screen.reload_proton(Flow::Install, cx),
        focus,
        window,
        cx,
    );
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(14.0))
        .child(detected)
        .child(field(screen, InstallField::ProtonPath, focus, window, cx))
        .into_any_element()
}

fn optional(
    screen: &Entity<InstallScreen>,
    method: LaunchMethod,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let mut fields = vec![
        InstallField::InstalledGameExecutablePath,
        InstallField::WorkingDirectory,
    ];
    if method != LaunchMethod::Native {
        fields.push(InstallField::TrainerPath);
    }
    fields.extend([
        InstallField::LauncherIconPath,
        InstallField::CustomCoverArtPath,
        InstallField::CustomPortraitArtPath,
        InstallField::CustomBackgroundArtPath,
    ]);
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(14.0))
        .children(
            fields
                .into_iter()
                .map(|each| field(screen, each, focus, window, cx)),
        )
        .into_any_element()
}

/// One form field row from the catalogue.
fn field(
    screen: &Entity<InstallScreen>,
    field: InstallField,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let row = {
        let screen = screen.read(cx);
        let model = screen.install_model();
        let help = match field {
            InstallField::PrefixPath if model.form().launch_method() == LaunchMethod::SteamApplaunch => {
                "The Steam compatdata directory for this game; the suggested default prefix fills it while it is empty."
            }
            other => other.help(),
        };
        Row {
            id: format!("{INSTALL_PREFIX}{}", field.id()),
            label: field.label(),
            placeholder: field.placeholder(),
            help,
            value: model.field_text(field).to_owned(),
            error: model.field_error(field).map(str::to_owned),
            editable: model.form_editable(),
            picker: field.picker(),
            input: screen
                .install
                .texts
                .get(&field)
                .cloned()
                .expect("a text input per field"),
        }
    };
    super::field_rows::text_row(
        screen,
        row,
        move |screen, value, cx| screen.send_install(InstallIntent::SetField { field, value }, cx),
        move |screen, cx| screen.send_install(InstallIntent::Browse(field), cx),
        focus,
        window,
        cx,
    )
}

fn status(
    screen: &Entity<InstallScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (status, pills, errors, rows, log_visible, has_output, can_cancel, log, clipboard) = {
        let screen = screen.read(cx);
        let model = screen.install_model();
        let review = model.review();
        (
            (model.stage_label(), model.stage() == InstallStage::Failed),
            vec![
                model.prefix_state_label().to_owned(),
                format!("Candidates: {}", review.candidates().len()),
            ],
            [
                model.error().map(str::to_owned),
                model.general_error().map(str::to_owned),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>(),
            vec![
                (
                    "Installer log path",
                    model.helper_log_path().unwrap_or_default().to_owned(),
                ),
                ("Suggested prefix", model.default_prefix_path().to_owned()),
            ],
            model.log_visible(),
            model.has_output(),
            model.can_cancel(),
            &screen.install.log,
            screen.host.clipboard.clone(),
        )
    };
    let card = status_card(
        theme,
        Status {
            stage: status,
            pills,
            status: screen.read(cx).install_model().status_text(),
            hint: screen.read(cx).install_model().hint_text(),
            errors,
            rows,
            log: log_visible.then(|| {
                (
                    LOG_ID,
                    LOG_TITLE,
                    log.clone(),
                    has_output,
                    clipboard.clone(),
                )
            }),
            cancel_warning: can_cancel.then_some(CANCEL_WARNING),
        },
        focus,
        window,
        cx,
    );
    div().child(card).into_any_element()
}

fn actions(
    screen: &Entity<InstallScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (action_label, can_start, can_cancel, can_review, stage_label, failed) = {
        let model = screen.read(cx).install_model();
        (
            model.action_label().to_owned(),
            model.can_start(),
            model.can_cancel(),
            model.can_review(),
            model.stage_label(),
            model.stage() == InstallStage::Failed,
        )
    };
    let lutris = super::lutris_page::action(screen, focus, window, cx);
    let start = action_button(
        screen,
        format!("{INSTALL_PREFIX}start"),
        action_label,
        ButtonVariant::Primary,
        can_start,
        None,
        |screen, cx| screen.send_install(InstallIntent::InstallPressed, cx),
        focus,
        window,
        cx,
    );
    let cancel = action_button(
        screen,
        format!("{INSTALL_PREFIX}cancel"),
        "Cancel".to_owned(),
        ButtonVariant::Secondary,
        can_cancel,
        Some(CANCEL_WARNING),
        |screen, cx| screen.send_install(InstallIntent::Cancel, cx),
        focus,
        window,
        cx,
    );
    let review = action_button(
        screen,
        format!("{INSTALL_PREFIX}review"),
        "Open Review".to_owned(),
        ButtonVariant::Secondary,
        can_review,
        None,
        |screen, cx| screen.send_install(InstallIntent::OpenReviewPressed, cx),
        focus,
        window,
        cx,
    );
    let reset = action_button(
        screen,
        format!("{INSTALL_PREFIX}reset"),
        "Reset Form".to_owned(),
        ButtonVariant::Secondary,
        true,
        None,
        super::InstallScreen::reset_install,
        focus,
        window,
        cx,
    );
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(theme.spacing(8.0))
        .child(lutris)
        .child(start)
        .child(cancel)
        .child(review)
        .child(reset)
        .child(
            styles::text(theme, TextRole::Caption)
                .apply(div())
                .text_color(if failed {
                    theme.color(ColorToken::Danger)
                } else {
                    theme.color(ColorToken::TextSubtle)
                })
                .child(stage_label),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_is_not_an_install_runner_choice() {
        let options = runner_options();
        assert_eq!(options.len(), 2);
        assert!(options.iter().all(|option| option.value != "native"));
        assert!(options.iter().any(|option| option.value == "proton_run"));
        assert!(options
            .iter()
            .any(|option| option.value == "steam_applaunch"));
    }
}
