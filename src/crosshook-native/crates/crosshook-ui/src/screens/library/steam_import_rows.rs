//! The Import from Steam dialog's review (error, selection toolbar, game rows, the Skipped and
//! Diagnostics disclosures) and its summary, as Classic `SteamImportModal.tsx` draws them.

use std::cell::Cell;
use std::rc::Rc;

use crosshook_view_model::library::steam_import::{SteamGame, SteamImportIntent, SteamImportModel};
use crosshook_widgets::focus::{A11y, FocusLayer, Role, Zone};
use crosshook_widgets::form::Checkbox;
use crosshook_widgets::overlay::ModalCx;
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{self, ButtonVariant, TextRole};
use crosshook_widgets::theme::{ColorToken, LengthToken, Theme};
use gpui::{
    div, AnyElement, App, ElementId, Entity, InteractiveElement as _, IntoElement as _,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, WeakEntity, Window,
};

use super::steam_import::{row_suffix, sender, CLEAR_ALL, DIAGNOSTICS, SELECT_ALL, SKIPPED};
use super::LibraryScreen;
use crate::screens::profiles::dialogs;

/// The review: the error, then (once a scan answered) the selection toolbar and rows, or the
/// empty note, and the Skipped and Diagnostics disclosures.
pub(super) fn review(
    weak: &WeakEntity<LibraryScreen>,
    screen: &Entity<LibraryScreen>,
    model: &SteamImportModel,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let (skipped_open, diagnostics_open) = screen.read_with(cx, |screen, _| {
        (
            screen.steam_import.skipped_open.clone(),
            screen.steam_import.diagnostics_open.clone(),
        )
    });
    let mut out = div().flex().flex_col().gap(theme.spacing(10.0));
    if let Some(error) = model.error() {
        out = out.child(
            div()
                .id("library.steam-import.error")
                .role(gpui::Role::Alert)
                .child(
                    styles::text(&theme, TextRole::Body)
                        .apply(div())
                        .text_color(theme.color(ColorToken::Danger))
                        .child(one_line(error, 240)),
                ),
        );
    }
    if !model.shows_review() {
        return out.into_any_element();
    }
    if let Some(empty) = model.empty_text() {
        out = out.child(
            styles::text(&theme, TextRole::Muted)
                .apply(div())
                .child(empty),
        );
    }
    if !model.games().is_empty() {
        out = out.child(toolbar(weak, model, mcx, focus, window, cx));
        for game in model.games() {
            out = out.child(row(weak, model, game, mcx, focus, window, cx));
        }
    }
    if !model.skipped().is_empty() {
        let lines = model
            .skipped()
            .iter()
            .map(|app| format!("{} \u{b7} {}", app.name, app.reason.label()))
            .collect();
        let label = model.skipped_label();
        out = out.child(disclosure(
            mcx,
            focus,
            SKIPPED,
            &label,
            lines,
            &skipped_open,
            weak,
            window,
            cx,
        ));
    }
    if !model.diagnostics().is_empty() {
        out = out.child(disclosure(
            mcx,
            focus,
            DIAGNOSTICS,
            "Diagnostics",
            model.diagnostics().to_vec(),
            &diagnostics_open,
            weak,
            window,
            cx,
        ));
    }
    out.into_any_element()
}

/// `2 of 3 selected` with Select all and Clear all.
fn toolbar(
    weak: &WeakEntity<LibraryScreen>,
    model: &SteamImportModel,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let select_all = dialogs::button(
        mcx,
        focus,
        SELECT_ALL,
        "Select all",
        ButtonVariant::Ghost,
        model.can_select_all(),
        sender(weak, SteamImportIntent::SelectAll),
        window,
        cx,
    );
    let clear_all = dialogs::button(
        mcx,
        focus,
        CLEAR_ALL,
        "Clear all",
        ButtonVariant::Ghost,
        model.can_clear_all(),
        sender(weak, SteamImportIntent::ClearAll),
        window,
        cx,
    );
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(theme.spacing(8.0))
        .child(
            div()
                .id("library.steam-import.selected")
                .role(gpui::Role::Status)
                .child(model.selection_text()),
        )
        .child(
            div()
                .flex()
                .gap(theme.spacing(8.0))
                .child(select_all)
                .child(clear_all),
        )
        .into_any_element()
}

/// One game: its checkbox named after the game, the App ID line and either the existing
/// profile or the executable and Proton statuses (also read as the checkbox's description).
fn row(
    weak: &WeakEntity<LibraryScreen>,
    model: &SteamImportModel,
    game: &SteamGame,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let app_id = game.app_id.clone();
    let checked = game.is_selectable() && model.is_checked(&game.app_id);
    let send = weak.clone();
    let checkbox = Checkbox::new(
        mcx.focus_id(&row_suffix(&game.app_id)).as_str().to_owned(),
        one_line(&game.name, 120),
    )
    .checked(checked)
    .disabled(!model.can_toggle(&game.app_id))
    .zone(Zone::Overlay)
    .description(game.description())
    .on_change(move |checked, _, cx| {
        let app_id = app_id.clone();
        send.update(cx, |screen, cx| {
            screen.send_steam_import(SteamImportIntent::SetChecked { app_id, checked }, cx);
        })
        .ok();
    })
    .focusable(&theme)
    .layer(mcx.layer)
    .build(focus, window, cx);

    let meta = |text: String| {
        styles::text(&theme, TextRole::Caption)
            .apply(div())
            .child(text)
    };
    let status = |text: &'static str, ok: bool| {
        styles::text(&theme, TextRole::Caption)
            .apply(div())
            .text_color(theme.color(if ok {
                ColorToken::Success
            } else {
                ColorToken::Warning
            }))
            .child(text)
    };
    let mut details = div()
        .pl(theme.spacing(26.0))
        .flex()
        .flex_wrap()
        .gap(theme.spacing(8.0))
        .child(meta(game.app_id_text()));
    details = match game.existing_text() {
        Some(existing) => details.child(meta(one_line(&existing, 160).to_string())),
        None => details
            .child(status(game.executable_text(), game.has_executable))
            .child(status(game.proton_text(), game.has_proton)),
    };
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(4.0))
        .p(theme.spacing(8.0))
        .rounded(theme.length(LengthToken::RadiusMd))
        .bg(theme.color(ColorToken::Surface))
        .child(checkbox)
        .child(details)
        .into_any_element()
}

/// A collapsed list behind a toggle button (Classic `<details>`), closed on every opening.
#[allow(clippy::too_many_arguments)]
fn disclosure(
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    suffix: &str,
    label: &str,
    lines: Vec<String>,
    open: &Rc<Cell<bool>>,
    weak: &WeakEntity<LibraryScreen>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let expanded = open.get();
    let toggle = open.clone();
    let notify = weak.clone();
    let button = dialogs::button_described(
        mcx,
        focus,
        suffix,
        &format!("{} {label}", if expanded { "\u{25be}" } else { "\u{25b8}" }),
        A11y::new(Role::Button, label.to_owned()).expanded(expanded),
        ButtonVariant::Ghost,
        true,
        move |_, cx| {
            toggle.set(!toggle.get());
            notify.update(cx, |_, cx| cx.notify()).ok();
        },
        window,
        cx,
    );
    let mut out = div()
        .flex()
        .flex_col()
        .gap(theme.spacing(4.0))
        .child(button);
    if expanded {
        for (index, line) in lines.iter().enumerate() {
            out = out.child(
                styles::text(&theme, TextRole::Muted)
                    .apply(div())
                    .pl(theme.spacing(12.0))
                    .child(one_line(line, 240))
                    .id(ElementId::Name(
                        format!("library.steam-import.{suffix}.{index}").into(),
                    )),
            );
        }
    }
    out.into_any_element()
}

/// Classic's summary: the counts line, the created profiles, then the failures.
pub(super) fn summary(theme: &Theme, model: &SteamImportModel) -> AnyElement {
    let Some(summary) = model.summary() else {
        return div().into_any_element();
    };
    let mut out = div().flex().flex_col().gap(theme.spacing(8.0)).child(
        div()
            .id("library.steam-import.summary")
            .role(gpui::Role::Status)
            .child(summary.line),
    );
    for (game, profile) in summary.imported {
        out = out.child(
            div()
                .flex()
                .gap(theme.spacing(4.0))
                .child(one_line(&game, 120))
                .child(
                    styles::text(theme, TextRole::Muted)
                        .apply(div())
                        .child(format!("as {}", one_line(&profile, 120))),
                ),
        );
    }
    for (index, (game, error)) in summary.failed.into_iter().enumerate() {
        out = out.child(
            div()
                .id(ElementId::Name(
                    format!("library.steam-import.failure.{index}").into(),
                ))
                .role(gpui::Role::Alert)
                .text_color(theme.color(ColorToken::Danger))
                .child(one_line(&format!("{game}: {error}"), 240)),
        );
    }
    out.into_any_element()
}
