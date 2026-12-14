//! Per-profile launch history and the shared configuration history body.

use std::rc::Rc;

use crosshook_view_model::{hero::HeroTab, library::SessionEvent, ServiceError, ServiceErrorKind};
use crosshook_widgets::focus::{FocusLayer, Zone};
use crosshook_widgets::r#virtual::{Layout, VirtualList, VirtualListState};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, prelude::FluentBuilder as _, px, AnyElement, App, AppContext as _, Context, Entity,
    InteractiveElement as _, IntoElement as _, ParentElement as _, StatefulInteractiveElement,
    Styled as _, Task, Window,
};

use super::{muted, section, HeroScreen};
use crate::bridge::profile_history::ProfileHistoryPort;
use crate::bridge::{call, LaunchRow, RecentLaunches, UiEvent};
use crate::platform::clipboard::SystemClipboard;
use crate::screens::profiles::history::{BeginRestore, HistoryPanel};

/// Services needed by the Hero History tab.
#[derive(Clone)]
pub struct HistoryHost {
    pub(crate) launches: RecentLaunches,
    pub(crate) config: Rc<dyn ProfileHistoryPort>,
}

pub(super) struct HistoryTab {
    profile: String,
    launches: RecentLaunches,
    rows: Option<Result<Rc<[LaunchRow]>, ServiceError>>,
    list: VirtualListState,
    task: Option<Task<()>>,
    config: Entity<HistoryPanel>,
}

impl HeroScreen {
    pub(super) fn sync_history(&mut self, cx: &mut Context<Self>) {
        let profile = self
            .vm
            .active_profile()
            .filter(|_| self.vm.tab() == Some(HeroTab::History));
        if profile
            == self
                .history
                .as_ref()
                .map(|tab| tab.read(cx).profile.as_str())
        {
            return;
        }
        self.history = None;
        self.history_observer = None;
        if let (Some(profile), Some(host), Some(overlays)) = (
            profile,
            self.history_host.as_ref(),
            self.history_overlays.clone(),
        ) {
            let profile = profile.to_owned();
            let begin_restore = self.history_restore_guard(cx);
            let config = cx.new(|cx| {
                HistoryPanel::new(
                    profile.clone(),
                    host.config.clone(),
                    overlays,
                    Rc::new(SystemClipboard),
                    begin_restore,
                    cx,
                )
            });
            let tab = cx.new(|cx| {
                let mut tab = HistoryTab {
                    profile,
                    launches: host.launches.clone(),
                    rows: None,
                    list: VirtualListState::new(Layout::Rows { height: px(72.) }, 0),
                    task: None,
                    config: config.clone(),
                };
                cx.observe(&config, |_, _, cx| cx.notify()).detach();
                tab.reload_launches(cx);
                tab
            });
            self.history_observer = Some(cx.observe(&tab, |_, _, cx| cx.notify()));
            self.history = Some(tab);
        }
    }

    pub(super) fn update_history(&self, event: &UiEvent, cx: &mut Context<Self>) {
        if let Some(tab) = &self.history {
            tab.update(cx, |tab, cx| match event {
                UiEvent::Resync => {
                    tab.reload_launches(cx);
                    tab.config.update(cx, HistoryPanel::reload);
                }
                UiEvent::GameExited { profile, .. } if *profile == tab.profile => {
                    tab.reload_launches(cx);
                }
                // Trainer exits share the unscoped session event. Refresh the
                // mounted list since it can include one of those launches.
                UiEvent::Session(SessionEvent::Exited { .. }) => tab.reload_launches(cx),
                UiEvent::ProfilesChanged {
                    names,
                    favorite_only: false,
                } if names.is_empty() || names.contains(&tab.profile) => {
                    tab.config.update(cx, HistoryPanel::reload);
                }
                _ => {}
            });
        }
    }

    /// Keep the editor and this tab from writing over one another. A restore
    /// also holds navigation until the writer finishes, including on a first
    /// visit when there is no workspace to lock yet.
    fn history_restore_guard(&self, cx: &Context<Self>) -> BeginRestore {
        let hero = cx.weak_entity();
        Rc::new(move |profile, cx| {
            let screen = hero.upgrade()?;
            let screen = screen.read(cx);
            if screen.vm.tab() != Some(HeroTab::History)
                || screen.vm.active_profile() != Some(profile)
            {
                return None;
            }
            if let Some(workspace) = screen
                .workspace
                .clone()
                .filter(|_| screen.editor_profile.as_deref() == Some(profile))
            {
                let guard = workspace.update(cx, |view, cx| view.history_restore_guard(cx));
                guard(profile, cx)
            } else {
                Some(Box::new(|_| {}))
            }
        })
    }

    /// The configuration history panel, while the History tab is mounted.
    pub(crate) fn history_panel(&self, cx: &App) -> Option<Entity<HistoryPanel>> {
        self.history.as_ref().map(|tab| tab.read(cx).config.clone())
    }

    pub(crate) fn history_writing(&self, cx: &App) -> bool {
        self.history
            .as_ref()
            .is_some_and(|tab| tab.read(cx).config.read(cx).is_writing())
    }

    pub(super) fn reload_config_history(&self, profile: &str, cx: &mut Context<Self>) {
        if let Some(tab) = self.history.as_ref().map(|tab| tab.read(cx)) {
            if tab.profile == profile {
                tab.config.clone().update(cx, HistoryPanel::reload);
            }
        }
    }
}

impl HistoryTab {
    fn reload_launches(&mut self, cx: &mut Context<Self>) {
        self.task = Some(call(
            cx,
            (self.launches)(self.profile.clone()),
            |tab: &mut Self, rows, cx| {
                let rows: Result<Rc<[LaunchRow]>, _> = rows.map(Into::into);
                tab.list
                    .set_count(rows.as_deref().unwrap_or_default().len());
                tab.rows = Some(rows);
                cx.notify();
            },
        ));
    }
}

pub(super) fn build(
    tab: Option<Entity<HistoryTab>>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let mut launches = section(theme, "Recent launches").min_w_0();
    let mut config = section(theme, "Configuration history").min_w_0();
    if let Some(tab) = tab {
        let state = tab.read(cx);
        let panel = state.config.clone();
        let recent = match &state.rows {
            None => muted(theme, "Loading recent launches…").into_any_element(),
            Some(Err(error)) if error.kind == ServiceErrorKind::Unavailable => {
                const MESSAGE: &str =
                    "Recent launches are unavailable because the metadata store is inaccessible.";
                let line = div()
                    .id("hero.history.launch-unavailable")
                    .debug_selector(|| "hero.history.launch-unavailable".into())
                    .child(MESSAGE);
                crosshook_widgets::a11y::Region::Status
                    .named(line, MESSAGE, cx)
                    .into_any_element()
            }
            Some(Err(_)) => {
                const MESSAGE: &str = "Could not load recent launches.";
                let line = div().id("hero.history.launch-error").child(MESSAGE);
                crosshook_widgets::a11y::Region::Alert
                    .named(line, MESSAGE, cx)
                    .into_any_element()
            }
            Some(Ok(rows)) if rows.is_empty() => {
                muted(theme, "No recent launches recorded for this profile.")
                    .debug_selector(|| "hero.history.launch-empty".into())
                    .into_any_element()
            }
            Some(Ok(rows)) => {
                let rows = rows.clone();
                let theme = theme.clone();
                let height = theme.scaled(72.);
                state.list.set_row_height(height);
                let viewport = height * rows.len().min(3) as f32;
                let list = VirtualList::new(
                    "hero.history.launches",
                    "Recent launches",
                    &state.list,
                    move |item, _, _cx| {
                        let row = &rows[item.index];
                        let element = div()
                            .id(("hero.history.launch", item.index))
                            .debug_selector(move || format!("hero.history.launch.{}", item.index))
                            .role(gpui::Role::ListItem)
                            .aria_label(
                                [&row.headline, &row.details, &row.diagnostics]
                                    .into_iter()
                                    .filter(|part| !part.is_empty())
                                    .map(String::as_str)
                                    .collect::<Vec<_>>()
                                    .join(" · "),
                            )
                            .aria_position_in_set(item.index + 1)
                            .aria_size_of_set(rows.len())
                            .when(
                                item.focused,
                                StatefulInteractiveElement::aria_active_descendant,
                            )
                            .h(height)
                            .flex()
                            .flex_col()
                            .justify_center()
                            .child(div().truncate().child(row.headline.clone()))
                            .child(muted(&theme, row.details.clone()).truncate())
                            .when(!row.diagnostics.is_empty(), |el| {
                                el.child(muted(&theme, row.diagnostics.clone()).truncate())
                            });
                        #[cfg(test)]
                        if _cx
                            .try_global::<crosshook_widgets::a11y::snapshot::Recorder>()
                            .is_some()
                        {
                            crosshook_widgets::a11y::snapshot::record_element(
                                format!("hero.history.launch.{}", item.index),
                                Some("hero.history.launches".to_owned()),
                                &element,
                                item.focused,
                                _cx,
                            );
                        }
                        element.into_any_element()
                    },
                )
                .zone(Zone::Content)
                .build(focus, window, cx);
                div().h(viewport).child(list).into_any_element()
            }
        };
        launches = launches.child(recent);
        config = config.child(panel.update(cx, |panel, cx| panel.build_body(focus, window, cx)));
    } else {
        launches = launches.child(muted(theme, "Recent launches are unavailable."));
        config = config.child(muted(theme, "Configuration history is unavailable."));
    }

    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(12.))
        .child(launches)
        .child(config)
        .into_any_element()
}
