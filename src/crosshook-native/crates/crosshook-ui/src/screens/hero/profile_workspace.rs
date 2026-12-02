//! The active Hero profile and its embedded editing session.

use crosshook_view_model::hero::{HeroIntent, HeroTab};
use crosshook_view_model::profile::editor::{LoadState, OpenTarget};
use gpui::{Context, Entity};

use super::HeroScreen;
use crate::screens::profiles::workspace::{ProfileWorkspaceView, WorkspaceEvent};

impl HeroScreen {
    /// The workspace while its tab is selected.
    pub(crate) fn profile_workspace(&self) -> Option<&Entity<ProfileWorkspaceView>> {
        self.workspace
            .as_ref()
            .filter(|_| self.vm.tab() == Some(HeroTab::Profiles))
    }

    /// The shell creates the workspace on the first visit and retains it across routes.
    pub(crate) fn install_profile_workspace(
        &mut self,
        workspace: Entity<ProfileWorkspaceView>,
        cx: &mut Context<Self>,
    ) {
        workspace.update(cx, |workspace, _| workspace.host_selects_profile());
        let subscription = cx.subscribe(&workspace, Self::on_workspace_event);
        self._subscriptions.push(subscription);
        self.workspace = Some(workspace);
        self.sync_editor(cx);
    }

    pub(crate) fn sync_editor(&mut self, cx: &mut Context<Self>) {
        let (Some(workspace), Some(name)) = (self.profile_workspace(), self.vm.active_profile())
        else {
            return;
        };
        if self.editor_profile.as_deref() == Some(name) {
            return;
        }
        let workspace = workspace.clone();
        let name = name.to_owned();
        self.editor_profile = Some(name.clone());
        workspace.update(cx, |workspace, cx| {
            workspace.open(OpenTarget::Existing(name), cx);
        });
    }

    pub(super) fn retry_profile_load(&mut self, intent: &HeroIntent, cx: &Context<Self>) {
        let HeroIntent::SelectProfile(name) = intent else {
            return;
        };
        if self.vm.active_profile() == Some(name)
            && self.profile_workspace().is_some_and(|workspace| {
                let editor = workspace.read(cx).editor().read(cx);
                matches!(editor.editor().load_state(), LoadState::Failed(_))
            })
        {
            self.editor_profile = None;
        }
    }

    pub(super) fn profile_intent_departs(&self, intent: &HeroIntent) -> bool {
        match intent {
            HeroIntent::SelectTab(tab) => *tab != HeroTab::Profiles,
            HeroIntent::CycleTab(_) | HeroIntent::Launch => true,
            HeroIntent::SelectProfile(name) => self.vm.active_profile() != Some(name),
            _ => false,
        }
    }

    fn on_workspace_event(
        &mut self,
        _: Entity<ProfileWorkspaceView>,
        event: &WorkspaceEvent,
        cx: &mut Context<Self>,
    ) {
        let (from, to) = match event {
            WorkspaceEvent::Renamed { from, to } => {
                self.send(
                    HeroIntent::ProfileRenamed {
                        from: from.clone(),
                        to: to.clone(),
                    },
                    cx,
                );
                cx.emit(super::HeroEvent::ProfileRenamed {
                    from: from.clone(),
                    to: to.clone(),
                });
                return;
            }
            WorkspaceEvent::Duplicated { source, copy } => (source, copy),
            WorkspaceEvent::Deleted { name, .. } => {
                self.editor_profile = None;
                match self.vm.game() {
                    Some(game) if game != name => {
                        self.send(HeroIntent::SelectProfile(game.to_owned()), cx);
                    }
                    Some(_) => cx.emit(super::HeroEvent::GameDeleted),
                    None => {}
                }
                return;
            }
            WorkspaceEvent::ToggleFavorite(name) => {
                cx.emit(super::HeroEvent::ToggleFavorite(name.clone()));
                return;
            }
        };
        if self.vm.active_profile() == Some(from) {
            // Duplicate already opened the copy in the editor.
            self.editor_profile = Some(to.clone());
            self.send(HeroIntent::SelectProfile(to.clone()), cx);
        }
    }
}
