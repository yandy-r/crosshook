//! After a failed or pending install restore the gate reads the repair status
//! from the backend, so the repair modal names the Proton build the repair
//! would use (YAN-2856). Statuses the gate makes up itself keep the last
//! loaded `repair_proton`.

use super::{
    Awaiting, DepGate, GateEffect, GateState, InstallCompletion, RepairProton, RepairStatus,
};
use crate::launch::LaunchAction;
use crate::ServiceError;

impl DepGate {
    /// The Proton build a repair would use, as last read from the backend for
    /// this prefix: the open modal's status, else the remembered repair.
    pub(super) fn last_repair_proton(&self) -> Option<RepairProton> {
        self.repair_status()
            .and_then(|status| status.repair_proton.clone())
            .or_else(|| {
                self.known_repairs
                    .get(&self.scope.prefix_path)
                    .and_then(|known| known.repair_proton.clone())
            })
    }

    /// A status the gate makes up (no backend read) keeps the last loaded
    /// `repair_proton`, so the modal still names the build.
    pub(super) fn synthesized(&self, status: RepairStatus) -> RepairStatus {
        RepairStatus {
            repair_proton: self.last_repair_proton(),
            ..status
        }
    }

    pub(super) fn verification_failure(&self, error: &ServiceError) -> RepairStatus {
        self.synthesized(RepairStatus::failed(format!(
            "Unable to verify prefix repair status: {}",
            error.message
        )))
    }

    /// A failed or pending restore (`Pending`: it never completed) needs a
    /// repair: keep the modal busy and read the backend status, which names
    /// the Proton build; the completion's status is the fallback.
    pub(super) fn read_restore_failed_status(
        &mut self,
        done: InstallCompletion,
    ) -> Vec<GateEffect> {
        let Some(op) = self.op else {
            return Vec::new();
        };
        let fallback = self.synthesized(RepairStatus {
            required: true,
            state: Some(done.restore_state),
            last_error: done.restore_error,
            in_progress: false,
            repair_proton: None,
        });
        self.awaiting = Some(Awaiting::InstallRestoreFailed);
        self.restore_fallback = Some(fallback);
        if let GateState::Installing { verifying, .. } = &mut self.state {
            *verifying = true;
        }
        vec![self.check_repair(op)]
    }

    /// The backend status after a failed or pending restore. The completion
    /// already said the prefix needs a repair, so a status without a row, or
    /// a failed read, never clears the block: the completion's status shows.
    pub(super) fn on_restore_failed_status(
        &mut self,
        action: LaunchAction,
        result: Result<RepairStatus, ServiceError>,
    ) -> Vec<GateEffect> {
        let fallback = self.restore_fallback.take();
        match result {
            Ok(status) if status.is_busy() => {
                // Remembered so a retry whose read fails or finds no row
                // still blocks (the busy modal is not a repair).
                if let Some(fallback) = fallback {
                    self.known_repairs
                        .insert(self.scope.prefix_path.clone(), fallback);
                }
                self.show_busy(action, status)
            }
            Ok(status) if status.required => self.block_for_repair(action, status),
            Ok(_) | Err(_) => {
                let status = fallback.unwrap_or_else(|| {
                    self.synthesized(RepairStatus::failed(
                        "The Windows compatibility restore did not complete.".to_string(),
                    ))
                });
                self.block_for_repair(action, status)
            }
        }
    }
}
