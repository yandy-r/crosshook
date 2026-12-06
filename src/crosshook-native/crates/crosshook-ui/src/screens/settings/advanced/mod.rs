//! Advanced Settings cards and their event-driven service effects.

mod umu;

use crosshook_view_model::settings::runtime_services::{BackgroundProtection, Intent};
use crosshook_view_model::settings::SettingsSection;
use crosshook_view_model::ViewModel as _;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::theme::styles::{self, SurfaceKind, TextRole};
use crosshook_widgets::theme::Theme;
use gpui::{div, AnyElement, Context, IntoElement as _, ParentElement as _, Styled as _, Window};

use crate::bridge::{self, StartupJob, UiEvent};
use crate::screens::background_protection;

use super::SettingsScreen;

impl SettingsScreen {
    pub(super) fn reload_runtime_services(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.runtime_session.as_ref() else {
            return;
        };
        if self.runtime_events.is_none() {
            self.runtime_events = Some(bridge::app_events(session, cx, |view, event, cx| {
                let intent = match event {
                    UiEvent::Resync
                    | UiEvent::StartupJobFinished(StartupJob::UmuRefresh)
                    | UiEvent::ProfilesChanged {
                        favorite_only: false,
                        ..
                    } => Intent::CoverageChanged,
                    UiEvent::StartupJobFinished(StartupJob::BackgroundPortal)
                    | UiEvent::BackgroundProtectionChanged => Intent::Reload,
                    _ => return,
                };
                view.runtime_intent(intent, cx);
            }));
        }
        self.runtime_intent(Intent::Reload, cx);
    }

    pub(in crate::screens::settings) fn runtime_intent(
        &mut self,
        intent: Intent,
        cx: &mut Context<Self>,
    ) {
        for effect in self.runtime_services.reduce(intent) {
            if let Some(session) = self.runtime_session.as_ref() {
                bridge::call(
                    cx,
                    bridge::runtime_services::run(session, effect),
                    Self::runtime_intent,
                )
                .detach();
            }
        }
        cx.notify();
    }

    pub(super) fn advanced_section(
        &mut self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rows = self.umu_rows(theme, focus, window, cx);
        let umu = self.section_card(
            theme,
            "umu database",
            SettingsSection::Advanced,
            focus,
            window,
            cx,
            rows,
        );
        let background = self.background_card(theme, focus, window, cx);
        div()
            .flex()
            .flex_col()
            .gap(theme.spacing(12.0))
            .child(umu)
            .child(background)
            .into_any_element()
    }

    fn background_card(
        &mut self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let runtime = &self.runtime_services;
        let state = if runtime.retrying_background {
            BackgroundProtection::Pending
        } else if let Some(snapshot) = runtime.snapshot.as_ref() {
            snapshot.background
        } else if runtime.load_error.is_some() {
            BackgroundProtection::Unavailable
        } else {
            BackgroundProtection::Pending
        };
        let can_retry = runtime.can_retry_background();
        let error = runtime.background_error.as_ref().map(ToString::to_string);
        let mut card = styles::surface(theme, SurfaceKind::Card)
            .apply(div())
            .flex()
            .flex_col()
            .gap(theme.spacing(12.0))
            .p(theme.spacing(16.0))
            .child(
                styles::text(theme, TextRole::Heading)
                    .apply(div())
                    .child("Background protection"),
            )
            .child(background_protection::indicator(
                "settings.advanced.background",
                state,
                theme,
                cx,
            ))
            .child(caption(theme, background_protection::explanation(state)));
        if let Some(error) = error {
            card = card.child(caption(theme, error));
        }
        if can_retry {
            card = card.child(div().child(self.command_button(
                "settings.advanced.background-retry",
                "Request again",
                true,
                |view, cx| view.runtime_intent(Intent::RetryBackground, cx),
                focus,
                window,
                cx,
            )));
        }
        card.into_any_element()
    }
}

/// A caption line of explanatory or error text under a card's control.
pub(super) fn caption(theme: &Theme, text: impl Into<gpui::SharedString>) -> AnyElement {
    styles::text(theme, TextRole::Caption)
        .apply(div())
        .child(text.into())
        .into_any_element()
}
