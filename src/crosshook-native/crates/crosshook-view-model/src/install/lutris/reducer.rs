//! Reducer helpers and the `ViewModel` implementation.

use super::*;
use crate::{ServiceError, ServiceErrorKind, ViewModel};
use types::LutrisImportEffect as E;
use types::LutrisImportIntent as I;

/// The error text a failed service answer shows: its message, verbatim, for
/// every kind but `Cancelled` (crate rule: a cancel shows nothing).
fn shown(error: &ServiceError) -> Option<String> {
    (error.kind != ServiceErrorKind::Cancelled).then(|| error.message.clone())
}

impl LutrisImportModel {
    fn next_request(&mut self) -> u64 {
        self.next_request += 1;
        self.next_request
    }

    /// Import from Lutris: a clean page and the automatic prepare.
    fn open(&mut self) -> Vec<LutrisImportEffect> {
        if self.stage != S::Idle {
            return Vec::new();
        }
        self.error = None;
        self.notice = None;
        self.prepare(None, PrepareKind::Automatic)
    }

    fn prepare(&mut self, directory: Option<String>, kind: PrepareKind) -> Vec<LutrisImportEffect> {
        let request = self.next_request();
        self.prepare = Some((request, kind));
        self.stage = S::Preparing;
        vec![E::Prepare { request, directory }]
    }

    fn prepared(
        &mut self,
        request: u64,
        result: Result<LutrisImportPreview, ServiceError>,
    ) -> Vec<LutrisImportEffect> {
        let Some((_, kind)) = self.prepare.filter(|(pending, _)| *pending == request) else {
            return Vec::new();
        };
        self.prepare = None;
        match result {
            Ok(preview) if preview.lutris_root.is_some() => self.show(preview),
            // Only the automatic prepare may ask for a directory; a picked
            // directory that still yields no root is the error.
            Ok(_) if kind == PrepareKind::Automatic => self.pick(),
            Ok(preview) => self.failed_open(Some(preview.missing_root_error())),
            Err(error) => self.failed_open(shown(&error)),
        }
    }

    /// The preview is ready: open the modal with every importable row
    /// selected (Classic `useState(() => importableEntries.map(entryKey))`).
    fn show(&mut self, preview: LutrisImportPreview) -> Vec<LutrisImportEffect> {
        self.importable = indices_where(&preview, true);
        self.skipped = indices_where(&preview, false);
        self.selected = self.importable.iter().copied().collect();
        self.preview = Some(preview);
        self.stage = S::Selecting;
        vec![E::OpenModal]
    }

    fn pick(&mut self) -> Vec<LutrisImportEffect> {
        let request = self.next_request();
        self.pick = Some(request);
        self.stage = S::Picking;
        vec![E::PickDirectory {
            request,
            picker: DIRECTORY_PICKER,
        }]
    }

    fn directory_picked(
        &mut self,
        request: u64,
        result: Result<Option<String>, ServiceError>,
    ) -> Vec<LutrisImportEffect> {
        if self.pick != Some(request) {
            return Vec::new();
        }
        self.pick = None;
        match result {
            Ok(Some(directory)) if !directory.is_empty() => {
                self.prepare(Some(directory), PrepareKind::Directory)
            }
            // A cancelled chooser (or an empty path) is a silent return.
            Ok(_) => self.failed_open(None),
            Err(error) => self.failed_open(shown(&error)),
        }
    }

    /// Back to idle with the modal closed; `error` is the page error.
    fn failed_open(&mut self, error: Option<String>) -> Vec<LutrisImportEffect> {
        self.stage = S::Idle;
        self.preview = None;
        self.error = error;
        Vec::new()
    }

    fn toggle_all(&mut self) {
        if self.selection() == LutrisSelection::All {
            self.selected.clear();
        } else {
            self.selected = self.importable.iter().copied().collect();
        }
    }

    fn confirm_import(&mut self) -> Vec<LutrisImportEffect> {
        if !self.can_import() {
            return Vec::new();
        }
        let request = self.next_request();
        self.import = Some(request);
        self.stage = S::Importing;
        self.error = None;
        self.progress = None;
        self.result = None;
        self.summary = None;
        vec![E::StartImport {
            request,
            indices: self.selected.iter().copied().collect(),
        }]
    }

    fn progressed(
        &mut self,
        request: u64,
        progress: LutrisImportProgress,
    ) -> Vec<LutrisImportEffect> {
        if self.import != Some(request) {
            return Vec::new();
        }
        // Forward only: a snapshot behind the one shown is out of order, and
        // the same snapshot again is a duplicate.
        if self
            .progress
            .as_ref()
            .is_some_and(|shown| progress.current < shown.current || progress == *shown)
        {
            return Vec::new();
        }
        self.progress = Some(progress);
        Vec::new()
    }

    fn import_finished(
        &mut self,
        request: u64,
        result: Result<LutrisImportResult, ServiceError>,
    ) -> Vec<LutrisImportEffect> {
        if self.import != Some(request) {
            return Vec::new();
        }
        self.import = None;
        self.progress = None;
        match result {
            Ok(result) => {
                self.summary = Some(result.summary());
                self.result = Some(result);
                self.stage = S::Results;
            }
            // Back to the selection, unchanged, with the error shown.
            Err(error) => {
                self.stage = S::Selecting;
                self.error = shown(&error);
            }
        }
        Vec::new()
    }

    fn close(&mut self) -> Vec<LutrisImportEffect> {
        if !self.can_close() {
            return Vec::new();
        }
        let effects = vec![E::CloseModal];
        // Classic: a result becomes the page notice. Closing the selection
        // instead keeps an import error as the page error, so it is not
        // cleared here.
        if let Some(result) = self.result.take() {
            self.notice = Some(result.page_notice());
            self.error = None;
        }
        self.summary = None;
        self.preview = None;
        self.importable.clear();
        self.skipped.clear();
        self.selected.clear();
        self.stage = S::Idle;
        effects
    }
}

/// The indices of the rows whose `importable` equals `wanted`.
fn indices_where(preview: &LutrisImportPreview, wanted: bool) -> Vec<usize> {
    preview
        .entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.importable == wanted)
        .map(|(index, _)| index)
        .collect()
}

impl ViewModel for LutrisImportModel {
    type Intent = LutrisImportIntent;
    type Effect = LutrisImportEffect;

    fn reduce(&mut self, intent: LutrisImportIntent) -> Vec<LutrisImportEffect> {
        match intent {
            I::Open => self.open(),
            I::Prepared { request, result } => self.prepared(request, result),
            I::DirectoryPicked { request, result } => self.directory_picked(request, result),
            I::SetRowChecked { index, checked } if self.can_toggle(index) => {
                if checked {
                    self.selected.insert(index);
                } else {
                    self.selected.remove(&index);
                }
                Vec::new()
            }
            I::SetRowChecked { .. } => Vec::new(),
            I::ToggleSelectAll if self.stage == S::Selecting => {
                self.toggle_all();
                Vec::new()
            }
            I::ToggleSelectAll => Vec::new(),
            I::ConfirmImport => self.confirm_import(),
            I::Progress { request, progress } => self.progressed(request, progress),
            I::ImportFinished { request, result } => self.import_finished(request, result),
            I::Close => self.close(),
        }
    }
}
