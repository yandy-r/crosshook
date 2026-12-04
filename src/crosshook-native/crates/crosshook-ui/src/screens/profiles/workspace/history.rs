//! Opens history on the editor's saved profile and coordinates restore with
//! its autosave. The normal ProfilesChanged subscription reloads the editor.

use std::rc::Rc;

use gpui::{AppContext as _, Context};

use super::{Busy, ProfileWorkspaceView, UNSAVED};
use crate::bridge::profile_history::ProfileHistoryPort;
use crate::platform::clipboard::SystemClipboard;
use crate::screens::profiles::history::{open_dialog, BeginRestore, HistoryPanel};

impl ProfileWorkspaceView {
    pub(crate) fn attach_history(&mut self, port: impl ProfileHistoryPort + 'static) {
        self.history = Some(Rc::new(port));
    }

    pub(super) fn request_history(&mut self, cx: &mut Context<Self>) {
        let Some(name) = self.actionable(cx) else {
            return;
        };
        let Some(port) = self.history.clone() else {
            return;
        };
        let weak = cx.weak_entity();
        self.leave_then(cx, move |saved, cx| {
            _ = weak.update(cx, |view, cx| {
                if !saved {
                    view.toast_error(UNSAVED.to_owned(), cx);
                    return;
                }
                if view.actionable(cx).as_deref() != Some(&name) || view.overlays.depth(cx) != 0 {
                    return;
                }
                let begin_restore = view.history_restore_guard(cx);
                let overlays = view.overlays.clone();
                let panel = cx.new(|cx| {
                    HistoryPanel::new(
                        name,
                        port,
                        overlays.clone(),
                        Rc::new(SystemClipboard),
                        begin_restore,
                        cx,
                    )
                });
                open_dialog(panel, &overlays, cx);
            });
        });
    }

    /// Shared with any history view mounted alongside this editor.
    pub(crate) fn history_restore_guard(&self, cx: &Context<Self>) -> BeginRestore {
        let weak = cx.weak_entity();
        Rc::new(move |name, cx| {
            let locked = weak
                .update(cx, |view, cx| {
                    if view.actionable(cx).as_deref() != Some(name)
                        || view.editor.read(cx).has_unsaved_changes()
                    {
                        return false;
                    }
                    view.set_busy(Some(Busy::Restoring), cx);
                    true
                })
                .unwrap_or(false);
            if !locked {
                return None;
            }
            let weak = weak.clone();
            Some(Box::new(move |cx| {
                _ = weak.update(cx, |view, cx| view.set_busy(None, cx));
            }))
        })
    }
}
