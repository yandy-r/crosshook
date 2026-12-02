//! Prefix Storage Health effects over `crosshook_app::services::StorageService`:
//! the cancellable scan job, the cleanup (the service re-validates every
//! target against a fresh scan) and the history, all on the app runtime.
//!
//! The service types are mapped to the view-model's plain data here, with
//! home-redacted display paths. The view-model only sends back targets the
//! last scan listed, and the service still refuses anything a fresh scan
//! does not report.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use crosshook_app::crash_log::redact_home_paths;
use crosshook_app::presenter::sanitize_display_path_with_home;
use crosshook_app::services::storage::NOT_IN_FRESH_SCAN;
use crosshook_app::services::{PrefixStorageHistoryResponse, ScanCancel, StorageService};
use crosshook_core::storage::{
    PrefixCleanupResult, PrefixCleanupTarget, PrefixCleanupTargetKind, PrefixStorageScanResult,
};
use crosshook_view_model::settings::prefix_storage::{
    CleanupKind, CleanupOutcome, CleanupSkip, CleanupTarget, History, HistoryKind, HistoryRow,
    PrefixRow, PrefixStorageModel, StorageEffect, StorageIntent, StorageScan,
};
use crosshook_view_model::ServiceError;

use super::super::call::LocalFuture;
use super::super::effects::EffectRunner;
use super::super::Session;

/// What the page shows for it.
pub const CHANGED_SINCE_SCAN: &str = "changed since scan";

/// The running scan's cancel handle, and whether cancel was asked before
/// the scan job had started. `generation` names the latest scan, so an
/// older scan's tail never touches a newer scan's handle.
#[derive(Default)]
struct CancelSlot {
    generation: u64,
    cancel: Option<ScanCancel>,
    requested: bool,
}

/// The production runner of [`PrefixStorageModel`] effects.
pub struct StorageEffects {
    session: Session,
    home: Option<PathBuf>,
    slot: Arc<Mutex<CancelSlot>>,
}

impl StorageEffects {
    /// A runner over `session`'s storage service; `HOME` is read once here
    /// for display paths.
    pub fn runner(session: Session) -> std::rc::Rc<dyn EffectRunner<PrefixStorageModel>> {
        std::rc::Rc::new(Self {
            session,
            home: std::env::var_os("HOME").map(PathBuf::from),
            slot: Arc::default(),
        })
    }

    fn service(&self) -> StorageService {
        self.session.app().services().storage.clone()
    }
}

impl EffectRunner<PrefixStorageModel> for StorageEffects {
    fn run(&self, effect: StorageEffect) -> LocalFuture<Option<StorageIntent>> {
        let home = self.home.clone();
        match effect {
            StorageEffect::LoadHistory => {
                let service = self.service();
                let work = self.session.run(async move { service.history().await });
                Box::pin(async move {
                    let result = flatten(work.await).map(|r| map_history(r, home.as_deref()));
                    Some(StorageIntent::HistoryLoaded(result))
                })
            }
            StorageEffect::Scan => {
                let service = self.service();
                let slot = self.slot.clone();
                let generation = {
                    let mut slot = lock(&slot);
                    slot.generation += 1;
                    slot.requested = false;
                    slot.cancel = None;
                    slot.generation
                };
                let work = self.session.run(async move {
                    let (cancel, scan) = service.start_cancellable_scan()?;
                    {
                        let mut slot = lock(&slot);
                        if slot.generation == generation {
                            if slot.requested {
                                cancel.cancel();
                            }
                            slot.cancel = Some(cancel);
                        }
                    }
                    let result = scan.await;
                    let mut slot = lock(&slot);
                    if slot.generation == generation {
                        slot.cancel = None;
                    }
                    result
                });
                Box::pin(async move {
                    let result = flatten(work.await).map(|r| map_scan(&r, home.as_deref()));
                    Some(StorageIntent::Scanned(result))
                })
            }
            StorageEffect::CancelScan => {
                let mut slot = lock(&self.slot);
                slot.requested = true;
                if let Some(cancel) = &slot.cancel {
                    cancel.cancel();
                }
                Box::pin(async { None })
            }
            StorageEffect::Cleanup(targets) => {
                let service = self.service();
                let targets = targets.iter().map(core_target).collect();
                let work = self
                    .session
                    .run(async move { service.cleanup(targets).await });
                Box::pin(async move {
                    let result = flatten(work.await).map(|r| map_outcome(&r, home.as_deref()));
                    Some(StorageIntent::CleanedUp(result))
                })
            }
        }
    }
}

fn lock(slot: &Mutex<CancelSlot>) -> std::sync::MutexGuard<'_, CancelSlot> {
    slot.lock().unwrap_or_else(PoisonError::into_inner)
}

fn flatten<T>(
    result: Result<Result<T, crosshook_app::AppError>, ServiceError>,
) -> Result<T, ServiceError> {
    result?.map_err(ServiceError::from)
}

fn display(path: &str, home: Option<&Path>) -> String {
    sanitize_display_path_with_home(Path::new(path), home)
}

fn view_kind(kind: &PrefixCleanupTargetKind) -> CleanupKind {
    match kind {
        PrefixCleanupTargetKind::OrphanPrefix => CleanupKind::OrphanPrefix,
        PrefixCleanupTargetKind::StaleStagedTrainer => CleanupKind::StaleStagedTrainer,
    }
}

/// The service request for a target the scan listed (raw paths, as scanned).
fn core_target(target: &CleanupTarget) -> PrefixCleanupTarget {
    PrefixCleanupTarget {
        kind: match target.kind {
            CleanupKind::OrphanPrefix => PrefixCleanupTargetKind::OrphanPrefix,
            CleanupKind::StaleStagedTrainer => PrefixCleanupTargetKind::StaleStagedTrainer,
        },
        resolved_prefix_path: target.prefix_path.clone(),
        target_path: target.target_path.clone(),
    }
}

/// Maps a scan result: every prefix, and every orphan and stale target with
/// its size (an orphan's is its prefix total).
pub(crate) fn map_scan(result: &PrefixStorageScanResult, home: Option<&Path>) -> StorageScan {
    let bytes_of = |target: &PrefixCleanupTarget| -> u64 {
        match target.kind {
            PrefixCleanupTargetKind::OrphanPrefix => result
                .prefixes
                .iter()
                .find(|p| p.resolved_prefix_path == target.resolved_prefix_path)
                .map_or(0, |p| p.total_bytes),
            PrefixCleanupTargetKind::StaleStagedTrainer => result
                .prefixes
                .iter()
                .flat_map(|p| p.stale_staged_trainers.iter())
                .find(|s| s.target_path == target.target_path)
                .map_or(0, |s| s.total_bytes),
        }
    };
    StorageScan {
        scanned_at: result.scanned_at.clone(),
        prefixes: result
            .prefixes
            .iter()
            .map(|entry| PrefixRow {
                path: entry.resolved_prefix_path.clone(),
                display: display(&entry.resolved_prefix_path, home),
                total_bytes: entry.total_bytes,
                staged_bytes: entry.staged_trainers_bytes,
                is_orphan: entry.is_orphan,
                profiles: entry.referenced_by_profiles.clone(),
                stale_count: entry.stale_staged_trainers.len(),
            })
            .collect(),
        targets: result
            .orphan_targets
            .iter()
            .chain(result.stale_staged_targets.iter())
            .map(|target| CleanupTarget {
                kind: view_kind(&target.kind),
                prefix_path: target.resolved_prefix_path.clone(),
                target_path: target.target_path.clone(),
                display: display(&target.target_path, home),
                bytes: bytes_of(target),
            })
            .collect(),
        inventory_incomplete: result.inventory_incomplete,
    }
}

/// Maps a cleanup result; an allow-list miss reads "changed since scan".
pub(crate) fn map_outcome(result: &PrefixCleanupResult, home: Option<&Path>) -> CleanupOutcome {
    CleanupOutcome {
        deleted: result.deleted.len(),
        reclaimed_bytes: result.reclaimed_bytes,
        skipped: result
            .skipped
            .iter()
            .map(|skip| CleanupSkip {
                display: display(&skip.target.target_path, home),
                reason: skip_reason(&skip.reason, home),
            })
            .collect(),
    }
}

fn skip_reason(reason: &str, home: Option<&Path>) -> String {
    if reason == NOT_IN_FRESH_SCAN {
        return CHANGED_SINCE_SCAN.to_owned();
    }
    match home.and_then(Path::to_str) {
        Some(home) if !home.is_empty() => redact_home_paths(reason, home),
        _ => reason.to_owned(),
    }
}

/// Maps the history: `Unavailable` without the metadata database, otherwise
/// the audit rows (newest first, as the service returns them).
pub(crate) fn map_history(response: PrefixStorageHistoryResponse, home: Option<&Path>) -> History {
    if !response.available {
        return History::Unavailable;
    }
    History::Rows(
        response
            .audit
            .into_iter()
            .map(|row| HistoryRow {
                kind: match row.target_kind.as_str() {
                    "orphan_prefix" => HistoryKind::Target(CleanupKind::OrphanPrefix),
                    "stale_staged_trainer" => HistoryKind::Target(CleanupKind::StaleStagedTrainer),
                    _ => HistoryKind::Summary,
                },
                display: if row.target_path.is_empty() {
                    String::new()
                } else {
                    display(&row.target_path, home)
                },
                reason: row
                    .reason
                    .as_deref()
                    .map(|reason| skip_reason(reason, home)),
                result: row.result,
                bytes: u64::try_from(row.reclaimed_bytes).unwrap_or(0),
                created_at: row.created_at,
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use crosshook_core::metadata::PrefixStorageCleanupAuditRow;
    use crosshook_core::storage::{
        PrefixCleanupSkipped, PrefixStorageEntry, StaleStagedTrainerEntry,
    };

    use super::*;

    fn target(kind: PrefixCleanupTargetKind, prefix: &str, path: &str) -> PrefixCleanupTarget {
        PrefixCleanupTarget {
            kind,
            resolved_prefix_path: prefix.into(),
            target_path: path.into(),
        }
    }

    #[test]
    fn scan_targets_carry_their_sizes_and_home_is_redacted() {
        let stale = "/home/u/p/active/drive_c/CrossHook/StagedTrainers/old";
        let result = PrefixStorageScanResult {
            scanned_at: "now".into(),
            prefixes: vec![
                PrefixStorageEntry {
                    resolved_prefix_path: "/home/u/p/orphan".into(),
                    total_bytes: 500,
                    staged_trainers_bytes: 0,
                    is_orphan: true,
                    referenced_by_profiles: Vec::new(),
                    stale_staged_trainers: Vec::new(),
                },
                PrefixStorageEntry {
                    resolved_prefix_path: "/home/u/p/active".into(),
                    total_bytes: 900,
                    staged_trainers_bytes: 40,
                    is_orphan: false,
                    referenced_by_profiles: vec!["Game".into()],
                    stale_staged_trainers: vec![StaleStagedTrainerEntry {
                        resolved_prefix_path: "/home/u/p/active".into(),
                        target_path: stale.into(),
                        entry_name: "old".into(),
                        total_bytes: 40,
                        modified_at: None,
                    }],
                },
            ],
            orphan_targets: vec![target(
                PrefixCleanupTargetKind::OrphanPrefix,
                "/home/u/p/orphan",
                "/home/u/p/orphan",
            )],
            stale_staged_targets: vec![target(
                PrefixCleanupTargetKind::StaleStagedTrainer,
                "/home/u/p/active",
                stale,
            )],
            inventory_incomplete: true,
        };
        let scan = map_scan(&result, Some(Path::new("/home/u")));
        assert_eq!(scan.targets.len(), 2);
        assert_eq!(scan.targets[0].bytes, 500);
        assert_eq!(scan.targets[1].bytes, 40);
        assert_eq!(scan.targets[1].target_path, stale, "raw path goes back");
        assert!(!scan.targets[1].display.contains("/home/u"));
        assert_eq!(scan.prefixes[1].stale_count, 1);
        assert!(scan.inventory_incomplete);
        // The request is rebuilt from the scanned tuple.
        assert_eq!(
            core_target(&scan.targets[1]),
            result.stale_staged_targets[0]
        );
    }

    #[test]
    fn allow_list_misses_read_changed_since_scan() {
        let skipped = target(PrefixCleanupTargetKind::OrphanPrefix, "/x", "/x");
        let outcome = map_outcome(
            &PrefixCleanupResult {
                deleted: Vec::new(),
                skipped: vec![PrefixCleanupSkipped {
                    target: skipped,
                    reason: NOT_IN_FRESH_SCAN.into(),
                }],
                reclaimed_bytes: 0,
            },
            None,
        );
        assert_eq!(outcome.skipped[0].reason, CHANGED_SINCE_SCAN);
    }

    #[test]
    fn history_is_unavailable_without_the_database_and_maps_rows() {
        let empty = PrefixStorageHistoryResponse {
            available: false,
            snapshots: Vec::new(),
            audit: Vec::new(),
        };
        assert_eq!(map_history(empty, None), History::Unavailable);
        let rows = PrefixStorageHistoryResponse {
            available: true,
            snapshots: Vec::new(),
            audit: vec![
                PrefixStorageCleanupAuditRow {
                    id: "1".into(),
                    target_kind: "summary".into(),
                    resolved_prefix_path: String::new(),
                    target_path: String::new(),
                    result: "deleted".into(),
                    reason: None,
                    reclaimed_bytes: 300,
                    created_at: "t".into(),
                },
                PrefixStorageCleanupAuditRow {
                    id: "2".into(),
                    target_kind: "orphan_prefix".into(),
                    resolved_prefix_path: "/home/u/p".into(),
                    target_path: "/home/u/p".into(),
                    result: "deleted".into(),
                    reason: None,
                    reclaimed_bytes: 0,
                    created_at: "t".into(),
                },
            ],
        };
        let History::Rows(rows) = map_history(rows, Some(Path::new("/home/u"))) else {
            panic!("rows expected");
        };
        assert_eq!(rows[0].kind, HistoryKind::Summary);
        assert_eq!(rows[0].bytes, 300);
        assert_eq!(rows[1].kind, HistoryKind::Target(CleanupKind::OrphanPrefix));
        assert!(!rows[1].display.contains("/home/u"));
    }
}
