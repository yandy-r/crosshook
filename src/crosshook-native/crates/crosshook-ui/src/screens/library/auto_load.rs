//! Startup auto-load (Classic `ProfileContext.tsx`): the startup report names the profile to
//! select on start (`auto_load_profile`, set only while the "auto-load last profile" setting is
//! on and the last-used profile exists), and the Library selects it once its profile list has
//! loaded.
//!
//! The report is read once, at mount, through [`LibraryHost::auto_load`](super::LibraryHost).
//! The name is applied only when the loaded list still holds that exact profile, so a profile
//! deleted between the report and the load is ignored without an error, and only while nothing
//! is selected yet, so it never overrides a pick the user made first (Classic's
//! `selectionRequestedRef` guard). It is applied at most once per screen.

use std::rc::Rc;

use crosshook_view_model::library::{LibraryIntent, LoadState};
use gpui::Context;

use super::LibraryScreen;
use crate::bridge::{call, LocalFuture};

/// Reads the startup report's auto-load profile name (`None` when there is none or the report
/// could not be read).
pub type AutoLoadFn = Rc<dyn Fn() -> LocalFuture<Option<String>>>;

/// Where the startup auto-load stands.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) enum AutoLoad {
    /// Applied, skipped or never asked for: nothing left to do.
    #[default]
    Done,
    /// The startup report is being read.
    Reading,
    /// The report named this profile; it is selected once the list has loaded.
    Pending(String),
}

impl LibraryScreen {
    /// Reads the startup report's auto-load name once, when the host can.
    pub(super) fn start_auto_load(&mut self, read: Option<&AutoLoadFn>, cx: &mut Context<Self>) {
        let Some(read) = read else {
            return;
        };
        self.auto_load = AutoLoad::Reading;
        call(cx, read(), Self::auto_load_answered).detach();
    }

    fn auto_load_answered(&mut self, name: Option<String>, cx: &mut Context<Self>) {
        if self.auto_load != AutoLoad::Reading {
            return;
        }
        self.auto_load = match name.filter(|name| !name.trim().is_empty()) {
            Some(name) => AutoLoad::Pending(name),
            None => AutoLoad::Done,
        };
        self.apply_auto_load(cx);
    }

    /// Selects the pending auto-load profile once the list has loaded. Runs after every state
    /// change; it does nothing until both the name and the list are there, then finishes for
    /// good whether or not it selected anything.
    pub(super) fn apply_auto_load(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.auto_load, AutoLoad::Pending(_))
            || self.vm.load_state() != LoadState::Loaded
        {
            return;
        }
        let AutoLoad::Pending(name) = std::mem::take(&mut self.auto_load) else {
            return;
        };
        if self.vm.selected_name().is_some() {
            return;
        }
        if self.vm.profile(&name).is_none() {
            tracing::debug!("the startup auto-load profile is no longer in the library");
            return;
        }
        self.send(LibraryIntent::Select(Some(name)), cx);
    }
}
