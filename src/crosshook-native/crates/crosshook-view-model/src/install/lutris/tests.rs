//! `LutrisImportModel` against the Classic `useLutrisImport.ts`,
//! `LutrisImportModal.tsx` and the Lutris handlers of `CommunityBrowser.tsx`,
//! with the stale-answer, progress and close-lock cases made explicit.

use crate::testing::Script;
use crate::ViewModel;
use crate::{ServiceError, ServiceErrorKind};

use super::types::LutrisImportProgress;
use super::{
    LutrisImportEffect as E, LutrisImportEntry, LutrisImportEntryResult, LutrisImportFailure,
    LutrisImportIntent as I, LutrisImportModel, LutrisImportOutcome as O, LutrisImportPreview,
    LutrisImportResult, LutrisImportStage as S, LutrisProgressBar, LutrisSelection as Sel,
    DIRECTORY_PICKER, EMPTY_LIST_MESSAGE, NO_MAPPED_FIELDS, ROOT_NOT_FOUND, UNKNOWN_ERROR,
};

mod import;
mod open;
mod selection;

const ROOT: &str = "/home/user/.lutris";
const PICKED: &str = "/mnt/lutris";
const PROTON: &str = "/compatibilitytools.d/GE-Proton9-1/proton";
/// The import's request in a flow opened without the chooser (prepare is 1).
const IMPORT: u64 = 2;
/// The import's request in a flow opened through the chooser (1 to 3).
const PICKED_IMPORT: u64 = 4;

fn entry(source: &str, game: &str, name: &str) -> LutrisImportEntry {
    LutrisImportEntry {
        source_path: format!("{ROOT}/games/{source}.yml"),
        suggested_name: name.to_owned(),
        game_name: game.to_owned(),
        runner: "wine".to_owned(),
        launch_method: "proton_run".to_owned(),
        executable_path: format!("/mnt/games/{name}/Game.exe"),
        prefix_path: format!("/prefixes/{name}"),
        proton_path: PROTON.to_owned(),
        warnings: Vec::new(),
        importable: true,
    }
}

fn with_warnings(mut entry: LutrisImportEntry, warnings: &[&str]) -> LutrisImportEntry {
    entry.warnings = warnings
        .iter()
        .map(|warning| (*warning).to_owned())
        .collect();
    entry
}

fn alpha() -> LutrisImportEntry {
    entry("alpha", "Alpha Quest", "alpha-quest")
}

fn beta() -> LutrisImportEntry {
    with_warnings(
        entry("beta", "Beta Game", "beta-game"),
        &["Runner build not installed on host"],
    )
}

fn gamma() -> LutrisImportEntry {
    entry("gamma", "Gamma", "gamma")
}

fn broken() -> LutrisImportEntry {
    let mut broken = entry("broken", "Broken Fixture", "broken-fixture");
    broken.importable = false;
    with_warnings(broken, &["Missing game executable"])
}

/// A preview that found `root`.
fn preview(root: &str, entries: Vec<LutrisImportEntry>) -> LutrisImportPreview {
    LutrisImportPreview {
        entries,
        lutris_root: Some(root.to_owned()),
        diagnostics: Vec::new(),
    }
}

/// A preview that found no library and reports `diagnostics`.
fn missing(diagnostics: &[&str]) -> LutrisImportPreview {
    LutrisImportPreview {
        entries: Vec::new(),
        lutris_root: None,
        diagnostics: diagnostics.iter().map(|text| (*text).to_owned()).collect(),
    }
}

fn error(kind: ServiceErrorKind, message: &str) -> ServiceError {
    ServiceError::new(kind, message)
}

fn prepare(request: u64, directory: Option<&str>) -> E {
    E::Prepare {
        request,
        directory: directory.map(str::to_owned),
    }
}

fn prepared(request: u64, result: Result<LutrisImportPreview, ServiceError>) -> I {
    I::Prepared { request, result }
}

fn pick(request: u64) -> E {
    E::PickDirectory {
        request,
        picker: DIRECTORY_PICKER,
    }
}

fn picked(request: u64, result: Result<Option<&str>, ServiceError>) -> I {
    I::DirectoryPicked {
        request,
        result: result.map(|directory| directory.map(str::to_owned)),
    }
}

fn check(index: usize, checked: bool) -> I {
    I::SetRowChecked { index, checked }
}

fn progress(request: u64, current: u64, total: Option<u64>) -> I {
    I::Progress {
        request,
        progress: LutrisImportProgress {
            current,
            total,
            message: None,
        },
    }
}

fn finished(request: u64, result: Result<LutrisImportResult, ServiceError>) -> I {
    I::ImportFinished { request, result }
}

fn row(entry: &LutrisImportEntry, outcome: O, error: Option<&str>) -> LutrisImportEntryResult {
    LutrisImportEntryResult {
        source_path: entry.source_path.clone(),
        game_name: entry.game_name.clone(),
        outcome,
        profile_name: None,
        profile_path: None,
        error: error.map(str::to_owned),
    }
}

/// A result whose counts match its rows, as the service reports them.
fn result(rows: Vec<LutrisImportEntryResult>) -> LutrisImportResult {
    let count = |outcome| rows.iter().filter(|row| row.outcome == outcome).count();
    LutrisImportResult {
        imported_count: count(O::Imported),
        skipped_count: count(O::Skipped),
        failed_count: count(O::Failed),
        results: rows,
    }
}

/// Opened on `entries` straight from the automatic prepare (request 1).
fn opened(entries: Vec<LutrisImportEntry>) -> LutrisImportModel {
    Script::new(LutrisImportModel::new())
        .step(I::Open, [prepare(1, None)])
        .step(prepared(1, Ok(preview(ROOT, entries))), [E::OpenModal])
        .into_inner()
}

/// Opened, and waiting for the chooser (requests 1 and 2).
fn picking() -> LutrisImportModel {
    Script::new(LutrisImportModel::new())
        .step(I::Open, [prepare(1, None)])
        .step(prepared(1, Ok(missing(&[]))), [pick(2)])
        .into_inner()
}

/// Opened on `entries` through the chooser (requests 1 to 3).
fn opened_after_pick(entries: Vec<LutrisImportEntry>) -> LutrisImportModel {
    Script::new(picking())
        .step(picked(2, Ok(Some(PICKED))), [prepare(3, Some(PICKED))])
        .step(prepared(3, Ok(preview(PICKED, entries))), [E::OpenModal])
        .into_inner()
}

/// `opened(entries)`, importing every importable row as request [`IMPORT`].
fn importing(entries: Vec<LutrisImportEntry>) -> LutrisImportModel {
    let indices: Vec<usize> = entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.importable)
        .map(|(index, _)| index)
        .collect();
    Script::new(opened(entries))
        .step(
            I::ConfirmImport,
            [E::StartImport {
                request: IMPORT,
                indices,
            }],
        )
        .into_inner()
}
