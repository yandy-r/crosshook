//! Putting environment variables back on a named profile that may not be
//! shown (a ProtonDB apply whose optimizations were not enabled after the
//! user switched profiles).

use std::rc::Rc;

use crosshook_app::WriteOrigin;
use crosshook_view_model::{ServiceError, ServiceErrorKind};

use super::{EnvironmentSaveJob, EnvironmentSaveOutcome, LaunchOptionsPort};

/// Tries before a file that keeps changing is given up.
const ATTEMPTS: usize = 3;

/// No autosave instance owns mount 0, so every open tab sees the write as an
/// outside change.
const RESTORE_ORIGIN: WriteOrigin = WriteOrigin::new(0, 0);

/// Puts back the `entries` of profile `name` whose keys its saved
/// `launch.custom_env_vars` no longer has. A key saved since keeps its value.
/// The write is the Environment tab's own (`ProfileWriter` with the revision
/// check and the Environment validation); a file changed between the read
/// and the write is read again.
pub async fn restore_missing_env(
    port: Rc<dyn LaunchOptionsPort>,
    name: String,
    entries: Vec<(String, String)>,
) -> Result<(), ServiceError> {
    for _ in 0..ATTEMPTS {
        let loaded = port.load_environment(name.clone()).await?;
        let mut record = loaded.env_vars.clone();
        let before = record.len();
        for (key, value) in &entries {
            record.entry(key.clone()).or_insert_with(|| value.clone());
        }
        if record.len() == before {
            return Ok(());
        }
        let job = EnvironmentSaveJob {
            origin: RESTORE_ORIGIN,
            name: name.clone(),
            base: loaded.base,
            env_vars: record,
            expected: Some(loaded.revision),
            keep_mine: false,
        };
        match port.save_environment(job).await {
            EnvironmentSaveOutcome::Committed { .. } => return Ok(()),
            EnvironmentSaveOutcome::ChangedOnDisk { .. } => {}
            EnvironmentSaveOutcome::Failed(error) => return Err(error),
        }
    }
    Err(ServiceError::new(
        ServiceErrorKind::Conflict,
        "the profile kept changing while its variables were restored",
    ))
}
