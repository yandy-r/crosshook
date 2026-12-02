//! Runs the existing lifecycle flows for a saved profile chosen outside the workspace.

use crosshook_view_model::profile::editor::{LoadState, OpenTarget};
use gpui::{Context, Entity};

use super::ProfileWorkspaceView;
use crate::screens::profiles::editor::ProfileEditorView;

#[derive(Debug, Clone, Copy)]
pub enum ProfileAction {
    Rename,
    Duplicate,
    Delete,
}

impl ProfileWorkspaceView {
    pub fn accepts_library_action(&self) -> bool {
        self.library_action.is_none() && self.busy.is_none() && self.rename.borrow().is_none()
    }

    pub fn request_for_profile(
        &mut self,
        name: String,
        action: ProfileAction,
        cx: &mut Context<Self>,
    ) {
        if !self.accepts_library_action() {
            return;
        }
        if self.actionable(cx).as_deref() == Some(&name) {
            self.run_library_action(action, cx);
            return;
        }
        self.library_action = Some((name.clone(), action));
        self.open(OpenTarget::Existing(name), cx);
    }

    pub(super) fn on_editor_changed(
        &mut self,
        editor: Entity<ProfileEditorView>,
        cx: &mut Context<Self>,
    ) {
        cx.notify();
        let Some((name, action)) = &self.library_action else {
            return;
        };
        let state = editor.read(cx).editor();
        if matches!(state.load_state(), LoadState::Failed(_)) {
            self.library_action = None;
            self.toast_error("Could not open the profile.".into(), cx);
        } else if self.actionable(cx).as_ref() == Some(name) {
            let action = *action;
            self.library_action = None;
            self.run_library_action(action, cx);
        }
    }

    fn run_library_action(&mut self, action: ProfileAction, cx: &mut Context<Self>) {
        match action {
            ProfileAction::Rename => self.request_rename(cx),
            ProfileAction::Duplicate => self.request_duplicate(cx),
            ProfileAction::Delete => self.request_library_delete(cx),
        }
    }
}
