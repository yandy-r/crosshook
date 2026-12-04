//! Conversions from `crosshook-app` version types (`app` feature).

use crosshook_app::services::{VersionCheckResult, VersionSnapshotInfo};
use crosshook_core::metadata::VersionCorrelationStatus;

use super::model::{VersionCheck, VersionSnapshot, VersionStatus};

impl From<&VersionCorrelationStatus> for VersionStatus {
    fn from(status: &VersionCorrelationStatus) -> Self {
        Self::parse(status.as_str()).unwrap_or(Self::Unknown)
    }
}

impl From<&VersionSnapshotInfo> for VersionSnapshot {
    fn from(info: &VersionSnapshotInfo) -> Self {
        Self {
            steam_app_id: info.steam_app_id.clone(),
            steam_build_id: info.steam_build_id.clone(),
            trainer_version: info.trainer_version.clone(),
            trainer_file_hash: info.trainer_file_hash.clone(),
            human_game_ver: info.human_game_ver.clone(),
            status: (&info.status).into(),
            checked_at: info.checked_at.clone(),
        }
    }
}

impl From<&VersionCheckResult> for VersionCheck {
    fn from(result: &VersionCheckResult) -> Self {
        Self {
            current_build_id: result.current_build_id.clone(),
            snapshot: result.snapshot.as_ref().map(VersionSnapshot::from),
            live_status: (&result.status).into(),
        }
    }
}
