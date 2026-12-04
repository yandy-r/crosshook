//! The `ViewModel` implementation of [`SteamImportModel`].

use super::types::{
    SteamImportEffect as E, SteamImportIntent as I, SteamImportResult, SteamImportStage as S,
    SteamScan,
};
use super::SteamImportModel;
use crate::{ServiceError, ServiceErrorKind, ViewModel};

/// The text a failed answer shows: its message, verbatim, for every kind but
/// `Cancelled` (crate rule: a cancel shows nothing).
fn shown(error: &ServiceError) -> Option<String> {
    (error.kind != ServiceErrorKind::Cancelled).then(|| error.message.clone())
}

impl SteamImportModel {
    fn next_request(&mut self) -> u64 {
        self.next_request += 1;
        self.next_request
    }

    fn open(&mut self) -> Vec<E> {
        if self.stage != S::Idle {
            return Vec::new();
        }
        let request = self.next_request();
        self.scan_request = Some(request);
        self.stage = S::Scanning;
        vec![E::Scan { request }]
    }

    fn scanned(&mut self, request: u64, result: Result<SteamScan, ServiceError>) -> Vec<E> {
        if self.scan_request != Some(request) {
            return Vec::new();
        }
        self.scan_request = None;
        self.stage = S::Reviewing;
        match result {
            Ok(scan) => {
                self.selected = scan
                    .games
                    .iter()
                    .filter(|game| game.is_selectable())
                    .map(|game| game.app_id.clone())
                    .collect();
                self.scan = Some(scan);
            }
            Err(error) => self.error = shown(&error),
        }
        Vec::new()
    }

    fn set_checked(&mut self, app_id: String, checked: bool) {
        if !self.can_toggle(&app_id) {
            return;
        }
        if checked {
            self.selected.insert(app_id);
        } else {
            self.selected.remove(&app_id);
        }
    }

    fn select_all(&mut self) {
        if self.stage != S::Reviewing {
            return;
        }
        self.selected = self
            .games()
            .iter()
            .filter(|game| game.is_selectable())
            .map(|game| game.app_id.clone())
            .collect();
    }

    fn confirm_import(&mut self) -> Vec<E> {
        if !self.can_import() {
            return Vec::new();
        }
        let request = self.next_request();
        self.import_request = Some(request);
        self.stage = S::Importing;
        self.error = None;
        vec![E::Import {
            request,
            app_ids: self.selected_ids(),
        }]
    }

    fn imported(
        &mut self,
        request: u64,
        result: Result<SteamImportResult, ServiceError>,
    ) -> Vec<E> {
        if self.import_request != Some(request) {
            return Vec::new();
        }
        self.import_request = None;
        match result {
            Ok(result) => {
                self.result = Some(result);
                self.stage = S::Results;
            }
            // Back to the review, selection kept, with the error shown.
            Err(error) => {
                self.error = shown(&error);
                self.stage = S::Reviewing;
            }
        }
        Vec::new()
    }

    fn close(&mut self) {
        if !self.can_close() {
            return;
        }
        let next_request = self.next_request;
        *self = Self {
            next_request,
            ..Self::default()
        };
    }
}

impl ViewModel for SteamImportModel {
    type Intent = I;
    type Effect = E;

    fn reduce(&mut self, intent: I) -> Vec<E> {
        match intent {
            I::Open => self.open(),
            I::Scanned { request, result } => self.scanned(request, result),
            I::SetChecked { app_id, checked } => {
                self.set_checked(app_id, checked);
                Vec::new()
            }
            I::SelectAll => {
                self.select_all();
                Vec::new()
            }
            I::ClearAll => {
                if self.stage == S::Reviewing {
                    self.selected.clear();
                }
                Vec::new()
            }
            I::ConfirmImport => self.confirm_import(),
            I::Imported { request, result } => self.imported(request, result),
            I::Close => {
                self.close();
                Vec::new()
            }
        }
    }
}
