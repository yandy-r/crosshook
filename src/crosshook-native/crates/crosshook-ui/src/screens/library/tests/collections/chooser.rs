//! A scripted file chooser for the collection export and import tests: it answers each pick
//! with the next queued outcome and records every request.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;

use crosshook_view_model::file_dialog::TypedPath;
use gpui::App;

use crate::bridge::LocalFuture;
use crate::platform::dialogs::{
    FileDialogRequest, FileDialogs, PickOutcome, PickedFile, RecentList, TypedPathError,
};

#[derive(Default)]
pub(super) struct ScriptedChooser {
    pub(super) outcomes: RefCell<VecDeque<PickOutcome>>,
    pub(super) requests: RefCell<Vec<FileDialogRequest>>,
}

impl ScriptedChooser {
    /// A chooser whose next pick returns `path`.
    pub(super) fn picking(path: impl Into<PathBuf>) -> Self {
        let chooser = Self::default();
        chooser
            .outcomes
            .borrow_mut()
            .push_back(PickOutcome::Picked(vec![PickedFile::from(path.into())]));
        chooser
    }

    /// A chooser whose next pick is cancelled.
    pub(super) fn cancelling() -> Self {
        let chooser = Self::default();
        chooser
            .outcomes
            .borrow_mut()
            .push_back(PickOutcome::Cancelled);
        chooser
    }
}

impl FileDialogs for ScriptedChooser {
    fn pick(&self, request: FileDialogRequest, _: &mut App) -> LocalFuture<PickOutcome> {
        self.requests.borrow_mut().push(request);
        let outcome = self
            .outcomes
            .borrow_mut()
            .pop_front()
            .unwrap_or(PickOutcome::Cancelled);
        Box::pin(std::future::ready(outcome))
    }

    fn resolve_typed(
        &self,
        _: FileDialogRequest,
        _: String,
    ) -> LocalFuture<Result<TypedPath, TypedPathError>> {
        unreachable!("the scripted portal returns resolved paths")
    }

    fn remember(&self, _: RecentList, _: Vec<PathBuf>) {}
}
