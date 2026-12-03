use super::*;
use crate::testing::Script;

fn sample_tap() -> Tap {
    Tap {
        url: "https://example.invalid/community.git".into(),
        ..Tap::default()
    }
}

fn loaded(offline: bool) -> Script<TapModel> {
    Script::new(TapModel::default())
        .step(Intent::Load, [Effect::Load])
        .step(
            Intent::Loaded(Ok(Snapshot {
                taps: vec![sample_tap()],
                offline,
                catalog_available: false,
            })),
            [Effect::RefreshCatalog],
        )
}

#[test]
fn offline_and_degraded_taps_stay_editable() {
    let _ = loaded(true)
        .assert_state(|model| {
            assert!(model.can_edit());
            assert!(!model.can_sync());
        })
        .step(Intent::Sync, [])
        .step(Intent::Remove(sample_tap()), [Effect::Remove(sample_tap())])
        .step(Intent::Updated(Ok(vec![])), [Effect::RefreshCatalog])
        .assert_state(|model| assert!(model.snapshot.as_ref().unwrap().taps.is_empty()));
}

#[test]
fn rejected_add_keeps_existing_taps_and_exposes_validation_error() {
    let invalid = Tap::default();
    let error = ServiceError::validation("tap", "Tap URL is required");
    let _ = loaded(false)
        .step(Intent::Add(invalid.clone()), [Effect::Add(invalid)])
        .step(Intent::Sync, [])
        .step(Intent::Updated(Err(error.clone())), [])
        .assert_state(|model| {
            assert_eq!(model.error.as_ref(), Some(&error));
            assert_eq!(model.snapshot.as_ref().unwrap().taps, [sample_tap()]);
            assert!(model.can_sync());
        });
}

#[test]
fn sync_progress_and_cancel_wait_for_the_terminal_event() {
    let progress = Progress {
        current: 1,
        total: Some(3),
        message: Some("Syncing".into()),
    };
    let _ = loaded(false)
        .step(Intent::Sync, [Effect::Sync])
        .step(Intent::SyncStarted, [])
        .step(Intent::SyncProgress(progress.clone()), [])
        .assert_state(|model| assert_eq!(model.operation, Operation::Syncing(Some(progress))))
        .step(Intent::Cancel, [Effect::Cancel])
        .step(Intent::Sync, [])
        .step(Intent::Cancel, [])
        .step(
            Intent::SyncFinished(Ok(SyncResult::Cancelled)),
            [Effect::RefreshCatalog],
        )
        .assert_state(|model| {
            assert!(model.can_sync());
            assert_eq!(model.last_sync, Some(SyncResult::Cancelled));
        });
}

#[test]
fn cancellation_during_start_is_delivered_when_the_handle_arrives() {
    let _ = loaded(false)
        .step(Intent::Sync, [Effect::Sync])
        .step(Intent::Cancel, [])
        .assert_state(|model| assert_eq!(model.operation, Operation::Cancelling))
        .step(Intent::SyncStarted, [Effect::Cancel])
        .step(
            Intent::SyncFinished(Ok(SyncResult::Cancelled)),
            [Effect::RefreshCatalog],
        );
}
