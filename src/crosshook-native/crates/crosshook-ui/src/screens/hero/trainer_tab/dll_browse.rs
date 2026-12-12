//! Browse for a DLL hook's path (see `super`). The chooser remembers a
//! confirmed pick in the DLL recent-files list (`DLL_PICKER`).

use std::rc::Rc;

use crosshook_view_model::hero::DLL_PICKER;
use gpui::Context;

use super::TrainerTab;
use crate::bridge::{call, FileChooser};

impl TrainerTab {
    /// Gives the tab the chooser its DLL hook Browse buttons use; `None`
    /// hides them.
    pub fn set_dll_chooser(&mut self, chooser: Option<Rc<dyn FileChooser>>) {
        self.dll_chooser = chooser;
    }

    /// Whether DLL hook rows offer Browse.
    pub(super) fn can_browse_dll(&self) -> bool {
        self.dll_chooser.is_some()
    }

    /// Why the last DLL Browse failed, if it did.
    pub(super) fn dll_browse_error(&self) -> Option<&str> {
        self.dll_browse_error.as_deref()
    }

    /// Opens the DLL chooser for the hook `id` and writes a confirmed pick
    /// to its path. A cancelled pick changes nothing.
    pub(super) fn browse_hook_dll(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(chooser) = self.dll_chooser.clone() else {
            return;
        };
        self.dll_browse_error = None;
        call(cx, chooser.choose(DLL_PICKER), move |tab, result, cx| {
            match result {
                Ok(Some(path)) => {
                    let Some(hook) = tab.draft.as_mut().and_then(|draft| {
                        draft.injection.loaded_hooks.iter_mut().find(|h| h.id == id)
                    }) else {
                        // The hook was removed while the chooser was open.
                        return;
                    };
                    hook.path = path;
                    tab.edited(cx);
                }
                Ok(None) => {}
                Err(error) => {
                    tab.dll_browse_error = Some(error.message);
                    cx.notify();
                }
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests;
