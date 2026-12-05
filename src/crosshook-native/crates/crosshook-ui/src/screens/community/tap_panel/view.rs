use crosshook_view_model::community::taps::{Intent, Operation, SyncResult, Tap, TapModel};
use crosshook_view_model::ServiceErrorKind;
use crosshook_widgets::focus::{A11y, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::form::{Field, FieldStatus, TextInput};
use crosshook_widgets::text::sanitize;
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, TextRole, Tone};
use crosshook_widgets::theme::{LengthToken, Theme};
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, Entity, InteractiveElement as _,
    IntoElement, ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    Window,
};

use super::TapPanel;

const URL: &str = "community.tap.url";
const BRANCH: &str = "community.tap.branch";
const ADD: &str = "community.tap.add";
const SYNC: &str = "community.tap.sync";
const CANCEL: &str = "community.tap.cancel";

/// Draw tap controls inside the Browse route's content focus zone.
pub fn build_taps(
    panel: &Entity<TapPanel>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let state = panel.read(cx);
    let tap_error = state
        .model
        .error
        .as_ref()
        .filter(|error| matches!(error.kind, ServiceErrorKind::Validation { field: "tap" }));
    let url_error = tap_error.map(|error| SharedString::from(error.message.clone()));
    let edit = state.model.can_edit();
    let can_sync = state.model.can_sync();
    let cancellable = matches!(
        state.model.operation,
        Operation::StartingSync | Operation::Syncing(_)
    );
    let offline = state
        .model
        .snapshot
        .as_ref()
        .is_some_and(|snapshot| snapshot.offline);
    let degraded = state
        .model
        .snapshot
        .as_ref()
        .is_some_and(|snapshot| !snapshot.catalog_available);
    let retry = state.model.snapshot.is_none() && state.model.error.is_some();
    let status = status(&state.model);
    let error = state
        .model
        .error
        .as_ref()
        .filter(|_| tap_error.is_none())
        .map(|e| e.message.clone());
    let taps = state
        .model
        .snapshot
        .as_ref()
        .map(|snapshot| snapshot.taps.clone())
        .unwrap_or_default();
    let url = TextInput::new(URL, &state.url_input, state.url.clone())
        .label("Repository URL")
        .disabled(!edit)
        .invalid(url_error.is_some())
        .on_change({
            let panel = panel.downgrade();
            move |value, _, cx| {
                _ = panel.update(cx, |panel, cx| {
                    panel.url = value;
                    cx.notify();
                });
            }
        })
        .on_submit({
            let panel = panel.downgrade();
            move |_, cx| _ = panel.update(cx, TapPanel::submit)
        });
    let branch = TextInput::new(BRANCH, &state.branch_input, state.branch.clone())
        .label("Branch (optional)")
        .placeholder("Repository default")
        .disabled(!edit)
        .on_change({
            let panel = panel.downgrade();
            move |value, _, cx| {
                _ = panel.update(cx, |panel, cx| {
                    panel.branch = value;
                    cx.notify();
                });
            }
        })
        .on_submit({
            let panel = panel.downgrade();
            move |_, cx| _ = panel.update(cx, TapPanel::submit)
        });
    let url = Field::new(URL, "Repository URL")
        .required(true)
        .status(FieldStatus {
            error: url_error,
            dirty: false,
        })
        .child(url.build(focus, window, cx));
    let branch = Field::new(BRANCH, "Branch (optional)").child(branch.build(focus, window, cx));
    let add = button(&theme, ADD, "Add tap", edit)
        .on_activate({
            let panel = panel.downgrade();
            move |_, cx| _ = panel.update(cx, TapPanel::submit)
        })
        .build(focus, window, cx);
    let action = if cancellable {
        intent_button(&theme, panel, CANCEL, "Cancel sync", true, Intent::Cancel)
    } else {
        intent_button(&theme, panel, SYNC, "Sync taps", can_sync, Intent::Sync)
    }
    .build(focus, window, cx);
    let chips: Vec<_> = taps
        .into_iter()
        .enumerate()
        .map(|(index, tap)| chip(&theme, panel, index, tap, edit).build(focus, window, cx))
        .collect();
    let retry = retry.then(|| {
        intent_button(
            &theme,
            panel,
            "community.tap.retry",
            "Retry loading taps",
            true,
            Intent::Load,
        )
        .build(focus, window, cx)
    });

    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(8.0))
        .child(
            styles::text(&theme, TextRole::Heading)
                .apply(div())
                .child("Community taps"),
        )
        .when(degraded, |view| {
            view.child(banner(
                &theme,
                "The indexed catalog is unavailable",
                Tone::Warning,
            ))
        })
        .when(offline, |view| {
            view.child(banner(
                &theme,
                "Sync is disabled in Offline Mode",
                Tone::Neutral,
            ))
        })
        .when_some(error, |view, why| {
            view.child(banner(&theme, why, Tone::Danger))
        })
        .children(retry)
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(theme.spacing(6.0))
                .children(chips),
        )
        .child(
            div()
                .flex()
                .items_start()
                .gap(theme.spacing(8.0))
                .child(div().flex_1().min_w_0().child(url))
                .child(div().flex_1().min_w_0().child(branch)),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(theme.spacing(8.0))
                .child(add)
                .child(action),
        )
        .when_some(status, |view, status| view.child(sync_status(status)))
        .into_any_element()
}

fn chip(
    theme: &Theme,
    panel: &Entity<TapPanel>,
    index: usize,
    tap: Tap,
    editable: bool,
) -> Focusable {
    let url = sanitize(&tap.url, 140, "Unknown repository");
    let branch = tap
        .branch
        .as_ref()
        .map(|branch| sanitize(branch, 80, "Unknown branch"));
    let pin = tap
        .pinned_commit
        .as_ref()
        .map(|pin| sanitize(pin, 12, "Unknown commit"));
    let description = [Some(url.clone()), branch, pin]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
    let id = format!("community.tap.remove.{index}");
    let face = styles::tone(theme, Tone::Neutral)
        .apply(div())
        .flex()
        .items_center()
        .gap(theme.spacing(8.0))
        .px(theme.spacing(8.0))
        .rounded(theme.length(LengthToken::RadiusMd))
        .min_h(theme.length(LengthToken::TouchTargetMin))
        .child(description)
        .child("Remove");
    let panel = panel.downgrade();
    Focusable::new(
        id,
        Zone::Content,
        A11y::new(Role::Button, format!("Remove tap {url}")),
        face,
    )
    .disabled(!editable)
    .on_activate(move |_, cx| {
        _ = panel.update(cx, |panel, cx| panel.send(Intent::Remove(tap.clone()), cx));
    })
}

fn button(theme: &Theme, id: &str, label: &str, enabled: bool) -> Focusable {
    let face = styles::button(theme, ButtonVariant::Secondary, ButtonSize::Compact)
        .apply(div().id("button-face"), enabled)
        .flex()
        .items_center()
        .min_h(theme.length(LengthToken::TouchTargetMin))
        .when(!enabled, |face| face.opacity(0.5))
        .child(label.to_owned());
    Focusable::new(
        id.to_owned(),
        Zone::Content,
        A11y::new(Role::Button, label.to_owned()),
        face,
    )
    .disabled(!enabled)
}

fn intent_button(
    theme: &Theme,
    panel: &Entity<TapPanel>,
    id: &str,
    label: &str,
    enabled: bool,
    intent: Intent,
) -> Focusable {
    let panel = panel.downgrade();
    button(theme, id, label, enabled).on_activate(move |_, cx| {
        _ = panel.update(cx, |panel, cx| panel.send(intent.clone(), cx));
    })
}

fn banner(theme: &Theme, text: impl Into<SharedString>, tone: Tone) -> AnyElement {
    styles::tone(theme, tone)
        .apply(div())
        .p(theme.spacing(8.0))
        .rounded(theme.length(LengthToken::RadiusMd))
        .child(text.into())
        .into_any_element()
}

fn status(model: &TapModel) -> Option<String> {
    match &model.operation {
        Operation::Loading => Some("Loading taps".to_owned()),
        Operation::Updating => Some("Updating taps".to_owned()),
        Operation::Cancelling => Some("Cancelling sync".to_owned()),
        Operation::StartingSync | Operation::Syncing(None) => Some("Starting sync".to_owned()),
        Operation::Syncing(Some(progress)) => {
            let message = progress
                .message
                .as_deref()
                .unwrap_or("Syncing community taps");
            Some(match progress.total {
                Some(total) => format!("{message} ({}/{total})", progress.current + 1),
                None => message.to_owned(),
            })
        }
        Operation::Idle if model.error.is_none() => match &model.last_sync {
            Some(SyncResult::Cancelled) => Some("Sync cancelled".to_owned()),
            Some(SyncResult::Complete(cached)) if cached.is_empty() => {
                Some("Sync complete".to_owned())
            }
            Some(SyncResult::Complete(_)) => Some("Sync complete with cached taps".to_owned()),
            None => None,
        },
        Operation::Idle => None,
    }
}

fn sync_status(status: String) -> AnyElement {
    let element = div()
        .id("community.tap.status")
        .role(gpui::Role::Status)
        .aria_label(status.clone())
        .debug_selector(|| "community.tap.status".to_owned());
    #[cfg(feature = "test-support")]
    let element = gpui_base::TestSupportExt::test_support(element);
    element.child(status).into_any_element()
}
