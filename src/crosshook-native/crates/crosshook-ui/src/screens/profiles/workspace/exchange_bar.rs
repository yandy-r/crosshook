//! The exchange group of the actions bar: Favorite (when the host supplies
//! favorites), Export TOML, Community Export, Mark Known-Good and Import
//! Legacy. A disabled action explains why in a tooltip and its accessible
//! description (Classic's text for known-good without metadata).

use crosshook_view_model::profile::exchange::ExchangeAction;
use crosshook_widgets::focus::{A11y, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::overlay::Tooltip;
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, InteractiveElement as _, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, WeakEntity, Window,
};

use super::actions::action_id;
use super::ProfileWorkspaceView;

/// Shown on the favorite toggle when the metadata store is off (the
/// Library's text).
pub const FAVORITES_UNAVAILABLE: &str =
    "Favorites need the metadata database, which is unavailable";

/// Focus suffix of each exchange action.
pub fn exchange_id(action: ExchangeAction) -> &'static str {
    match action {
        ExchangeAction::ExportToml => "export-toml",
        ExchangeAction::ExportCommunity => "export-community",
        ExchangeAction::ImportLegacy => "import-legacy",
        ExchangeAction::MarkKnownGood => "mark-known-good",
    }
}

/// Focus suffix of the favorite toggle.
pub const FAVORITE: &str = "favorite";

const ORDER: [ExchangeAction; 4] = [
    ExchangeAction::ExportToml,
    ExchangeAction::ExportCommunity,
    ExchangeAction::MarkKnownGood,
    ExchangeAction::ImportLegacy,
];

/// The group's buttons; empty when no exchange is attached and no favorite
/// state is supplied. `enabled` is the bar's state (an open, idle profile).
pub(super) fn exchange_buttons(
    view: &WeakEntity<ProfileWorkspaceView>,
    enabled: bool,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    let Some(entity) = view.upgrade() else {
        return Vec::new();
    };
    let theme = Theme::global(cx).clone();
    // Drawn inside the editor's render: never read the editor here; the
    // bar's `enabled` already says whether a saved profile is open.
    let (overlays, favorite, model, lifecycle_busy) = {
        let workspace = entity.read(cx);
        (
            workspace.overlays().clone(),
            workspace.favorite(),
            workspace.exchange().cloned(),
            workspace.busy().is_some(),
        )
    };
    let idle = model.as_ref().is_none_or(|m| m.busy().is_none());
    let mut buttons = Vec::new();
    let mut push = |id: String,
                    label: &'static str,
                    pressed: Option<bool>,
                    disabled: bool,
                    reason: Option<&'static str>,
                    on: Box<
        dyn Fn(&mut ProfileWorkspaceView, &mut gpui::Context<ProfileWorkspaceView>),
    >,
                    focus: &mut FocusLayer,
                    cx: &mut App| {
        let face = styles::button(&theme, ButtonVariant::Secondary, ButtonSize::Compact)
            .apply(div().id("button-face"), !disabled)
            .flex()
            .items_center()
            .justify_center()
            .when(disabled, |face| face.opacity(0.5))
            .child(label);
        let view = view.clone();
        let mut control = Focusable::new(
            id.clone(),
            Zone::Content,
            A11y::new(Role::Button, label),
            face,
        )
        .disabled(disabled)
        .on_activate(move |_, cx| {
            view.update(cx, |view, cx| on(view, cx)).ok();
        });
        if let Some(pressed) = pressed {
            control = control.aria(move |el| {
                el.aria_toggled(if pressed {
                    gpui::Toggled::True
                } else {
                    gpui::Toggled::False
                })
            });
        }
        if let Some(reason) = reason {
            control = control.description(reason.into());
        }
        let element = control.build(focus, window, cx);
        buttons.push(match reason {
            Some(reason) => Tooltip::new(format!("{id}.tooltip"), reason).wrap(&overlays, element),
            None => element,
        });
    };

    if let Some(state) = favorite {
        let reason = (!state.available).then_some(FAVORITES_UNAVAILABLE);
        push(
            action_id(FAVORITE),
            if state.is_favorite {
                "Unfavorite"
            } else {
                "Favorite"
            },
            Some(state.is_favorite),
            reason.is_some() || !(enabled && idle),
            reason,
            Box::new(ProfileWorkspaceView::request_toggle_favorite),
            focus,
            cx,
        );
    }
    let Some(model) = model else {
        return buttons;
    };
    for action in ORDER {
        // Only a lasting reason (no metadata, no saved profile) gets a
        // tooltip; a busy bar is disabled silently, like Duplicate.
        let reason = model.disabled_reason(action, enabled);
        // Import needs no open profile but still waits for an idle bar.
        let blocked = match action {
            ExchangeAction::ImportLegacy => !idle || lifecycle_busy,
            _ => !(enabled && idle),
        };
        push(
            action_id(exchange_id(action)),
            model.label(action),
            None,
            blocked || reason.is_some(),
            reason.filter(|_| idle && !lifecycle_busy),
            Box::new(move |view, cx| view.request_exchange(action, cx)),
            focus,
            cx,
        );
    }
    buttons
}
