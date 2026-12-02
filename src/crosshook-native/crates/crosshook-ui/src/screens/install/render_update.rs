//! The Update page renderer: the target profile select, the updater and
//! runtime path fields, the status card with the streamed updater output and
//! the actions. All dynamic text comes from the pure model or the sanitized
//! service stream.

use crosshook_view_model::install::{UpdateField, UpdateIntent, UpdateStage};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::form::{Field, FieldStatus, Select, SelectOption};
use crosshook_widgets::theme::styles::{self, ButtonVariant, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, AnyElement, App, Entity, IntoElement as _, ParentElement as _, SharedString, Styled as _,
    Window,
};

use super::field_rows::{action_button, proton_row, status_card, ProtonRow, Row, Status};
use super::render::{scroll_body, section};
use super::{Flow, InstallScreen, UPDATE_PREFIX};

const HERO_COPY: &str = "Run a Windows update executable against an existing Proton prefix. Select a profile to auto-fill the prefix and Proton paths.";
const CANCEL_WARNING: &str = "Cancel sends SIGTERM so the updater can clean up, then SIGKILL after the grace period, and sweeps every Wine helper that references the prefix.";
const LOG_TITLE: &str = "Updater output";
const LOG_ID: &str = "install.update.log";

pub(super) fn build(
    screen: &Entity<InstallScreen>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let children = vec![
        hero(screen, &theme, cx),
        section(&theme, "Profile", profile_select(screen, focus, window, cx)),
        section(
            &theme,
            "Update media",
            field(screen, UpdateField::UpdaterPath, focus, window, cx),
        ),
        section(&theme, "Runtime", runtime(screen, focus, window, cx)),
        status(screen, &theme, focus, window, cx),
        actions(screen, &theme, focus, window, cx),
    ];
    scroll_body(screen, &theme, children, cx)
}

/// The intro names the selected profile and its cover source (Classic's
/// hero), or the generic copy before one is selected.
fn hero(screen: &Entity<InstallScreen>, theme: &Theme, cx: &App) -> AnyElement {
    let model = screen.read(cx).update_model();
    let (selected, cover) = (
        model.selected_profile().to_owned(),
        model.cover_source().cloned(),
    );
    let mut hero = div().flex().flex_col().gap(theme.spacing(6.0)).child(
        styles::text(theme, TextRole::Eyebrow)
            .apply(div())
            .child("Update game"),
    );
    if selected.is_empty() {
        hero = hero.child(
            styles::text(theme, TextRole::Muted)
                .apply(div())
                .child(HERO_COPY),
        );
    } else {
        hero = hero
            .child(
                styles::text(theme, TextRole::Heading)
                    .apply(div())
                    .child(selected),
            )
            .child(
                styles::text(theme, TextRole::Muted)
                    .apply(div())
                    .child(HERO_COPY),
            )
            .children(cover.map(|cover| {
                let steam = cover
                    .steam_app_id
                    .map(|id| format!("Steam App ID {id}"))
                    .unwrap_or_else(|| "No Steam App ID".to_owned());
                let art = if cover.custom_cover_art_path.is_empty() {
                    "no custom cover art".to_owned()
                } else {
                    "custom cover art".to_owned()
                };
                styles::text(theme, TextRole::Caption)
                    .apply(div())
                    .child(format!("{steam}, {art}"))
            }));
    }
    hero.into_any_element()
}

fn profile_select(
    screen: &Entity<InstallScreen>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (names, selected, placeholder, editable, error, select) = {
        let screen = screen.read(cx);
        let model = screen.update_model();
        (
            model.profiles().to_vec(),
            {
                let name = model.selected_profile().to_owned();
                (!name.is_empty()).then_some(name)
            },
            model.profile_placeholder(),
            model.form_editable(),
            model.profiles_error().map(str::to_owned),
            screen.update.profile_select.clone(),
        )
    };
    let options: Vec<SelectOption<String>> = names
        .iter()
        .map(|name| SelectOption::new(name.clone(), name.clone()))
        .collect();
    let weak = screen.downgrade();
    let select = Select::new(
        format!("{UPDATE_PREFIX}profile"),
        &select,
        options,
        selected.as_ref(),
    )
    .label("Target Profile")
    .placeholder(placeholder)
    .disabled(!editable)
    .on_change(move |name: &String, _, cx| {
        weak.update(cx, |screen, cx| {
            screen.send_update(UpdateIntent::SelectProfile { name: name.clone() }, cx);
        })
        .ok();
    })
    .build(focus, window, cx);
    let field = Field::new(format!("{UPDATE_PREFIX}profile"), "Target Profile")
        .help("Only profiles that launch with Proton runtime can be updated.")
        .status(FieldStatus {
            error: error.clone().map(SharedString::from),
            dirty: false,
        })
        .child(select);
    field.into_any_element()
}

fn runtime(
    screen: &Entity<InstallScreen>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (row, select) = {
        let screen = screen.read(cx);
        (
            ProtonRow::new(
                "install.update.proton_path",
                screen.update_model().form_editable(),
                &screen.update.proton,
                screen.update_model().field_text(UpdateField::ProtonPath),
            ),
            screen.update.proton_select.clone(),
        )
    };
    let theme = Theme::global(cx).clone();
    let proton = proton_row(
        screen,
        row,
        &select,
        |screen, path, cx| {
            screen.send_update(
                UpdateIntent::SetField {
                    field: UpdateField::ProtonPath,
                    value: path,
                },
                cx,
            );
        },
        |screen, cx| screen.reload_proton(Flow::Update, cx),
        focus,
        window,
        cx,
    );
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(14.0))
        .child(proton)
        .child(field(screen, UpdateField::ProtonPath, focus, window, cx))
        .child(field(screen, UpdateField::PrefixPath, focus, window, cx))
        .into_any_element()
}

fn field(
    screen: &Entity<InstallScreen>,
    field: UpdateField,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let row = {
        let screen = screen.read(cx);
        let model = screen.update_model();
        Row {
            id: format!("{UPDATE_PREFIX}{}", field.id()),
            label: field.label(),
            placeholder: field.placeholder(),
            help: field.help(),
            value: model.field_text(field).to_owned(),
            error: model.field_error(field).map(str::to_owned),
            editable: model.form_editable(),
            picker: field.picker(),
            input: screen
                .update
                .texts
                .get(&field)
                .cloned()
                .expect("a text input per field"),
        }
    };
    super::field_rows::text_row(
        screen,
        row,
        move |screen, value, cx| screen.send_update(UpdateIntent::SetField { field, value }, cx),
        move |screen, cx| screen.send_update(UpdateIntent::Browse(field), cx),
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
    let (stage, errors, rows, log_visible, has_output, can_cancel, log, clipboard, status, hint) = {
        let screen = screen.read(cx);
        let model = screen.update_model();
        (
            (model.stage_label(), model.stage() == UpdateStage::Failed),
            [
                model.error().map(str::to_owned),
                model.general_error().map(str::to_owned),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>(),
            vec![(
                "Update log path",
                model.helper_log_path().unwrap_or_default().to_owned(),
            )],
            model.log_visible(),
            model.has_output(),
            model.can_cancel(),
            screen.update.log.clone(),
            screen.host.clipboard.clone(),
            model.status_text(),
            model.hint_text(),
        )
    };
    status_card(
        theme,
        Status {
            stage,
            pills: Vec::new(),
            status,
            hint: hint.to_owned(),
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
    )
}

fn actions(
    screen: &Entity<InstallScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (action_label, can_start, can_cancel, stage_label, failed) = {
        let model = screen.read(cx).update_model();
        (
            model.action_label().to_owned(),
            model.can_start(),
            model.can_cancel(),
            model.stage_label(),
            model.stage() == UpdateStage::Failed,
        )
    };
    let start = action_button(
        screen,
        format!("{UPDATE_PREFIX}start"),
        action_label,
        ButtonVariant::Primary,
        can_start,
        None,
        |screen, cx| screen.send_update(UpdateIntent::StartPressed, cx),
        focus,
        window,
        cx,
    );
    let cancel = action_button(
        screen,
        format!("{UPDATE_PREFIX}cancel"),
        "Cancel".to_owned(),
        ButtonVariant::Secondary,
        can_cancel,
        Some(CANCEL_WARNING),
        |screen, cx| screen.send_update(UpdateIntent::Cancel, cx),
        focus,
        window,
        cx,
    );
    let reset = action_button(
        screen,
        format!("{UPDATE_PREFIX}reset"),
        "Reset".to_owned(),
        ButtonVariant::Secondary,
        true,
        None,
        |screen, cx| screen.send_update(UpdateIntent::Reset, cx),
        focus,
        window,
        cx,
    );
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(theme.spacing(8.0))
        .child(start)
        .child(cancel)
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
