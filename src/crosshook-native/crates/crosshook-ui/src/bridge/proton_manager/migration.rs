//! The migration review's calls on [`AppProtonManager`]: the read-only scan and the writes,
//! through `ProtonMigrationService` (which commits through the shared `ProfileWriter`, so a
//! migrated profile gets its config revision and `profiles-changed` event like Classic's).

use crosshook_app::AppError;
use crosshook_core::profile::migration::{
    ApplyMigrationRequest, BatchMigrationRequest, BatchMigrationResult, MigrationApplyResult,
    MigrationOutcome, MigrationScanResult, ProtonPathField,
};
use crosshook_view_model::proton_manager::migration::{
    BatchSummary, MigrationRequest, MigrationScan, ProtonField, RowOutcome, Suggestion, Unmatched,
};
use crosshook_view_model::ServiceError;

use super::AppProtonManager;
use crate::bridge::call::LocalFuture;

/// Shown when a failed row carries no reason.
const ROW_FAILED: &str = "The profile could not be updated.";

impl AppProtonManager {
    pub(super) fn scan_migrations(&self) -> LocalFuture<Result<MigrationScan, ServiceError>> {
        let service = self.app.services().proton_migration.clone();
        let work = self.run(async move { service.check(None).await.map(view_scan) });
        Box::pin(work)
    }

    pub(super) fn apply_migration(
        &self,
        request: MigrationRequest,
    ) -> LocalFuture<Result<RowOutcome, ServiceError>> {
        let service = self.app.services().proton_migration.clone();
        let work = self.run(async move {
            let result = service.apply(core_request(request)).await?;
            Ok::<_, AppError>(row_outcome(&result))
        });
        Box::pin(work)
    }

    pub(super) fn apply_migration_batch(
        &self,
        requests: Vec<MigrationRequest>,
    ) -> LocalFuture<Result<BatchSummary, ServiceError>> {
        let service = self.app.services().proton_migration.clone();
        let work = self.run(async move {
            let batch = BatchMigrationRequest {
                migrations: requests.into_iter().map(core_request).collect(),
            };
            service.apply_batch(batch).await.map(summary)
        });
        Box::pin(work)
    }
}

fn view_field(field: ProtonPathField) -> ProtonField {
    match field {
        ProtonPathField::SteamProtonPath => ProtonField::SteamProton,
        ProtonPathField::RuntimeProtonPath => ProtonField::RuntimeProton,
    }
}

fn core_request(request: MigrationRequest) -> ApplyMigrationRequest {
    ApplyMigrationRequest {
        profile_name: request.profile_name,
        field: match request.field {
            ProtonField::SteamProton => ProtonPathField::SteamProtonPath,
            ProtonField::RuntimeProton => ProtonPathField::RuntimeProtonPath,
        },
        new_path: request.new_path,
    }
}

/// The scan as the review shows it; every path is already display-sanitized by the service.
fn view_scan(scan: MigrationScanResult) -> MigrationScan {
    MigrationScan {
        suggestions: scan
            .suggestions
            .into_iter()
            .map(|s| Suggestion {
                profile_name: s.profile_name,
                field: view_field(s.field),
                old_name: s.old_proton_name,
                new_name: s.new_proton_name,
                old_path: s.old_path,
                new_path: s.new_path,
                confidence: s.confidence,
                crosses_major_version: s.crosses_major_version,
            })
            .collect(),
        unmatched: scan
            .unmatched
            .into_iter()
            .map(|u| Unmatched {
                profile_name: u.profile_name,
                field: view_field(u.field),
                stale_path: u.stale_path,
            })
            .collect(),
    }
}

fn row_outcome(result: &MigrationApplyResult) -> RowOutcome {
    match result.outcome {
        MigrationOutcome::Applied => RowOutcome::Applied,
        MigrationOutcome::AlreadyValid => RowOutcome::Skipped,
        MigrationOutcome::Failed => RowOutcome::Failed(
            result
                .error
                .clone()
                .unwrap_or_else(|| ROW_FAILED.to_owned()),
        ),
    }
}

fn summary(batch: BatchMigrationResult) -> BatchSummary {
    BatchSummary {
        applied: batch.applied_count,
        skipped: batch.skipped_count,
        failed: batch
            .results
            .iter()
            .filter(|r| r.outcome == MigrationOutcome::Failed)
            .map(|r| {
                let reason = r.error.clone().unwrap_or_else(|| ROW_FAILED.to_owned());
                (r.profile_name.clone(), reason)
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn applied(name: &str, outcome: MigrationOutcome, error: Option<&str>) -> MigrationApplyResult {
        MigrationApplyResult {
            profile_name: name.into(),
            field: ProtonPathField::SteamProtonPath,
            old_path: "~/old".into(),
            new_path: "~/new".into(),
            outcome,
            error: error.map(str::to_owned),
        }
    }

    #[test]
    fn outcomes_and_batches_map_with_their_reasons() {
        assert_eq!(
            row_outcome(&applied("a", MigrationOutcome::Applied, None)),
            RowOutcome::Applied
        );
        assert_eq!(
            row_outcome(&applied("a", MigrationOutcome::AlreadyValid, None)),
            RowOutcome::Skipped
        );
        assert_eq!(
            row_outcome(&applied("a", MigrationOutcome::Failed, None)),
            RowOutcome::Failed(ROW_FAILED.into())
        );
        let batch = summary(BatchMigrationResult {
            results: vec![
                applied("a", MigrationOutcome::Applied, None),
                applied("b", MigrationOutcome::Failed, Some("gone")),
            ],
            applied_count: 1,
            failed_count: 1,
            skipped_count: 0,
        });
        assert_eq!(batch.applied, 1);
        assert_eq!(batch.failed, [("b".to_owned(), "gone".to_owned())]);
        let request = core_request(MigrationRequest {
            profile_name: "a".into(),
            field: ProtonField::RuntimeProton,
            new_path: "~/x".into(),
        });
        assert_eq!(request.field, ProtonPathField::RuntimeProtonPath);
        assert_eq!(
            request.new_path, "~/x",
            "the service expands the display path"
        );
    }
}
