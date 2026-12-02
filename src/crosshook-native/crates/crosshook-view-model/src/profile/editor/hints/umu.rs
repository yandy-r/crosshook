//! umu coverage hint (`RuntimeSection.tsx` with `useUmuCoverage.ts`): when
//! the profile launches through `umu` and the umu database has no row for
//! its app id, Classic shows an info tooltip by the Runner label and a help
//! line under the select. Both say the same thing: the database only lists
//! titles that need protonfixes.
//!
//! - **App id** ([`RuntimeDraft::umu_app_id`]) is Classic `resolveUmuAppId`:
//!   the trimmed `runtime.umu_game_id`, else `steam.app_id`, else
//!   `runtime.steam_app_id`.
//! - **Effective runner** ([`ProfileEditor::effective_umu_preference`]) is
//!   the per-profile override, else the global default of the context.
//! - **No call per keystroke.** The check runs on load, when the context
//!   loads, when the method or the runner changes and when an app-id field
//!   loses focus. A `(runner, app id)` pair is asked once; a cancelled answer
//!   is asked again on the next trigger.
//! - **Only `proton_run` + `umu` + `Missing` shows the note.** A failed
//!   check is `Unknown`, which hides it, like Classic.
//!
//! [`RuntimeDraft::umu_app_id`]: super::super::sections::RuntimeDraft::umu_app_id

use std::fmt::Debug;

use super::super::intents::{EditorEffect, RequestId};
use super::super::reduce::ProfileEditor;
use super::super::sections::UmuPreference;
use crate::error::{ServiceError, ServiceErrorKind};
use crate::launch::preview::CsvCoverage;
use crate::launch::LaunchMethod;

/// Tooltip by the Runner label, with `{id}` the checked app id (Classic
/// `InfoTooltip`); [`UmuCoverageNote::tooltip`] fills it in.
pub const UMU_COVERAGE_TOOLTIP: &str = "umu has no known entry for Steam app id {id} in the current umu database. The database only tracks titles needing protonfixes \u{2014} most titles work fine without an entry.";
/// Help line under the Runner select (Classic `crosshook-runner-coverage-info__hint`).
pub const UMU_COVERAGE_HINT: &str = "umu has no known entry for this app id in the current umu database. The database only tracks titles needing protonfixes \u{2014} most titles work fine without an entry.";

/// The umu coverage note as the Runtime section shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UmuCoverageNote {
    /// The app id that was checked.
    pub app_id: String,
    /// Tooltip by the Runner label.
    pub tooltip: String,
    /// Help line under the select.
    pub hint: &'static str,
}

impl UmuCoverageNote {
    /// The note for `app_id`.
    pub fn new(app_id: &str) -> Self {
        Self {
            app_id: app_id.to_owned(),
            tooltip: UMU_COVERAGE_TOOLTIP.replace("{id}", app_id),
            hint: UMU_COVERAGE_HINT,
        }
    }
}

/// Runtime state of the umu coverage check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::profile::editor) struct UmuCoverageState {
    /// The `(effective runner, app id)` the coverage was last requested for
    /// or settled under.
    pub(super) key: Option<(UmuPreference, String)>,
    /// The check in flight.
    pub(super) request: Option<RequestId>,
    /// Coverage under `key`: `Unknown` while a check runs and after one
    /// failed.
    pub(super) coverage: CsvCoverage,
}

impl Default for UmuCoverageState {
    fn default() -> Self {
        Self {
            key: None,
            request: None,
            coverage: CsvCoverage::Unknown,
        }
    }
}

impl<B: Clone + Debug + PartialEq> ProfileEditor<B> {
    /// The umu runner this profile launches with: the per-profile override,
    /// else the global default (`Auto` until the context loads).
    pub fn effective_umu_preference(&self) -> UmuPreference {
        self.draft()
            .runtime
            .umu_preference
            .unwrap_or_else(|| self.global_umu_preference())
    }

    /// The coverage known for the current runner and app id: `Found` or
    /// `Missing` once answered for them, `Unknown` before a check, while one
    /// runs and after one failed.
    pub fn umu_coverage(&self) -> CsvCoverage {
        if self.umu_is_current() {
            self.umu.coverage
        } else {
            CsvCoverage::Unknown
        }
    }

    /// The coverage note, only for `proton_run` with the effective `umu`
    /// runner and a `Missing` answer for the current app id.
    pub fn umu_coverage_note(&self) -> Option<UmuCoverageNote> {
        if self.method() != LaunchMethod::ProtonRun || self.umu_coverage() != CsvCoverage::Missing {
            return None;
        }
        Some(UmuCoverageNote::new(self.draft().runtime.umu_app_id()))
    }

    /// Whether the stored coverage was asked for the draft's current runner
    /// and app id.
    fn umu_is_current(&self) -> bool {
        self.umu.key.as_ref().is_some_and(|(runner, id)| {
            *runner == self.effective_umu_preference() && id == self.draft().runtime.umu_app_id()
        })
    }

    /// Asks the coverage of the current runner and app id unless that pair
    /// was already asked; with another runner or no app id there is nothing
    /// to ask and the coverage is unknown.
    pub(in crate::profile::editor) fn sync_umu_coverage(&mut self) -> Vec<EditorEffect<B>> {
        let runner = self.effective_umu_preference();
        let app_id = self.draft().runtime.umu_app_id().to_owned();
        if self
            .umu
            .key
            .as_ref()
            .is_some_and(|(r, id)| *r == runner && id == &app_id)
        {
            return Vec::new();
        }
        self.umu.key = Some((runner, app_id.clone()));
        self.umu.request = None;
        self.umu.coverage = CsvCoverage::Unknown;
        if runner != UmuPreference::Umu || app_id.is_empty() {
            return Vec::new();
        }
        let request = self.request_id();
        self.umu.request = Some(request);
        vec![EditorEffect::CheckUmuCoverage { request, app_id }]
    }

    /// Records the answer to [`EditorEffect::CheckUmuCoverage`]; a stale one
    /// changes nothing. A failed check is unknown (and asked again on the
    /// next trigger when it was cancelled).
    pub(in crate::profile::editor) fn umu_coverage_loaded(
        &mut self,
        request: RequestId,
        result: Result<CsvCoverage, ServiceError>,
    ) {
        if self.umu.request != Some(request) {
            return;
        }
        self.umu.request = None;
        match result {
            Ok(coverage) => self.umu.coverage = coverage,
            Err(error) => {
                self.umu.coverage = CsvCoverage::Unknown;
                if error.kind == ServiceErrorKind::Cancelled {
                    self.umu.key = None;
                }
            }
        }
    }
}
