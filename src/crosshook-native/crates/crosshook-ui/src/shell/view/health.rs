//! Mounting the native Health dashboard on its route.

use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement as _,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window,
};

use super::Shell;
use std::rc::Rc;

use gpui::WeakEntity;

use crate::screens::health::{self, HealthLinks, HealthScreen};
use crate::screens::library::DetailTab;
use crate::shell::Route;

/// Fix opens the profile's editor in Hero Detail (Classic `handleFixNavigation`); the
/// other links switch routes.
fn health_links(shell: WeakEntity<Shell>) -> HealthLinks {
    let open = shell.clone();
    HealthLinks {
        open_profile: Rc::new(move |name, window, cx| {
            open.update(cx, |shell, cx| {
                let shown = shell.hero.is_some() && shell.hero_card(name, cx).is_some();
                if shown {
                    shell.open_hero(name, DetailTab::Profiles, window, cx);
                }
                shown
            })
            .unwrap_or(false)
        }),
        navigate: Rc::new(move |route, window, cx| {
            _ = shell.update(cx, |shell, cx| shell.navigate(route, window, cx));
        }),
    }
}

impl Shell {
    /// The Health page, when it is the current route and its host was given.
    pub(crate) fn health_page(&self) -> Option<&Entity<HealthScreen>> {
        (self.route() == Route::Health)
            .then_some(self.health.as_ref())
            .flatten()
    }

    /// Builds the Health page the first time its route is shown.
    pub(super) fn ensure_health(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.route() != Route::Health || self.health.is_some() {
            return;
        }
        if let Some(host) = self.host.health.clone() {
            let overlays = self.overlays.clone();
            let screen = cx.new(|cx| HealthScreen::new(host, overlays, window, cx));
            let links = health_links(cx.entity().downgrade());
            screen.update(cx, |screen, _| screen.set_links(links));
            cx.observe(&screen, |shell, _, cx| {
                if shell.route() == Route::Health {
                    cx.notify();
                }
            })
            .detach();
            self.health = Some(screen);
        }
    }

    pub(super) fn build_health(
        &mut self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let screen = self.health_page()?.clone();
        self.focus.track_scroll(&self.page_scroll, |id| {
            id.as_str().starts_with(health::FOCUS_PREFIX)
        });
        let page = health::build(&screen, &mut self.focus, window, cx);
        Some(
            div()
                .id("health.page")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&self.page_scroll)
                .p(theme.spacing(16.0))
                .flex()
                .flex_col()
                .gap(theme.spacing(12.0))
                .child(page)
                .children(
                    self.handoff_error
                        .clone()
                        .map(|error| super::panels::handoff_error(theme, error)),
                )
                .into_any_element(),
        )
    }
}
