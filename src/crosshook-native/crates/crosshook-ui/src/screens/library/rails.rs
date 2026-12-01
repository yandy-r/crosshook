//! Rail data follows the Library selection and app events. No timer is needed.

use std::rc::Rc;

use crosshook_view_model::library::selection::{Intent, Selection};
use gpui::{Context, ScrollHandle};

use super::LibraryScreen;
use crate::bridge::{self, EffectRunner, UiEvent};

pub(super) struct Rails {
    pub selection: Selection,
    pub inspector_scroll: ScrollHandle,
    pub context_scroll: ScrollHandle,
    inspector_visible: bool,
    context_visible: bool,
    runner: Option<Rc<dyn EffectRunner<Selection>>>,
}

impl Rails {
    pub(super) fn new(runner: Option<Rc<dyn EffectRunner<Selection>>>) -> Self {
        Self {
            selection: Selection::default(),
            inspector_scroll: ScrollHandle::new(),
            context_scroll: ScrollHandle::new(),
            inspector_visible: false,
            context_visible: false,
            runner,
        }
    }
}

impl LibraryScreen {
    pub(crate) fn rail_visibility_changed(&self, inspector: bool, context: bool) -> bool {
        self.rails.inspector_visible != inspector || self.rails.context_visible != context
    }

    pub(crate) fn set_rail_visibility(
        &mut self,
        inspector: bool,
        context: bool,
        cx: &mut Context<Self>,
    ) {
        self.rails.inspector_visible = inspector;
        self.rails.context_visible = context;
        self.sync_inspector(cx);
        if context {
            self.send_rail(Intent::ContextShown, cx);
        }
    }

    pub(super) fn sync_inspector(&mut self, cx: &mut Context<Self>) {
        let picked = self.vm.selected().map(|card| card.name.as_str());
        let name = if self.rails.inspector_visible || self.rails.context_visible {
            picked
        } else {
            None
        };
        if self.rails.selection.name() != name {
            self.rails
                .inspector_scroll
                .set_offset(gpui::point(gpui::px(0.), gpui::px(0.)));
            self.send_rail(Intent::Select(name.map(str::to_owned)), cx);
        }
    }

    fn send_rail(&mut self, intent: Intent, cx: &mut Context<Self>) {
        if let Some(runner) = self.rails.runner.clone() {
            bridge::dispatch(self, intent, |view| &mut view.rails.selection, &runner, cx);
        }
    }

    pub(crate) fn rail_event(&mut self, event: &UiEvent, cx: &mut Context<Self>) {
        if self.rails.selection.name().is_none() {
            return;
        }
        match event {
            UiEvent::GameExited { profile, .. } if self.rails.selection.name() == Some(profile) => {
                self.send_rail(Intent::SessionExited(profile.clone()), cx);
            }
            UiEvent::Resync => self.send_rail(Intent::Resync, cx),
            UiEvent::ProfilesChanged {
                names,
                favorite_only: false,
            } if names.is_empty()
                || self
                    .rails
                    .selection
                    .name()
                    .is_some_and(|name| names.iter().any(|changed| changed == name)) =>
            {
                self.send_rail(Intent::RefreshDetails, cx);
            }
            _ => {}
        }
    }
}
