//! Uninstall, in three steps the user can see: the service plans the removal (nothing is
//! touched), the page shows the plan and asks for an explicit confirm, then the service
//! removes the tool (re-planning first; nothing from the earlier plan is trusted).
//!
//! The view-model only ever sends back a path the backend listed as installed; the service
//! derives its authority from its own Steam roots and refuses anything outside them.

use super::{Banner, InstalledTool, ProtonManagerEffect as Effect, ProtonManagerViewModel};
use crate::ServiceError;

/// What removing a tool would affect.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UninstallPlan {
    /// Steam app ids whose compatibility-tool mapping still uses the tool.
    pub conflicting_app_ids: Vec<String>,
}

/// Where an uninstall stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UninstallStage {
    /// The plan was requested.
    Planning,
    /// The plan is shown and waits for the user's answer.
    Confirming(UninstallPlan),
    /// Confirmed; the removal runs.
    Removing(UninstallPlan),
}

/// The one uninstall in progress (Classic allows one at a time too).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingUninstall {
    /// The tool, as listed by the backend.
    pub tool: InstalledTool,
    /// Its stage.
    pub stage: UninstallStage,
    /// Distinguishes successive confirmations (the page opens each dialog once).
    pub seq: u64,
}

impl ProtonManagerViewModel {
    /// The uninstall in progress, if any.
    pub fn pending_uninstall(&self) -> Option<&PendingUninstall> {
        self.uninstall.as_ref()
    }

    /// Whether `path` is being planned, confirmed or removed.
    pub fn is_uninstalling(&self, path: &str) -> bool {
        self.uninstall
            .as_ref()
            .is_some_and(|pending| pending.tool.path == path)
    }

    pub(super) fn request_uninstall(&mut self, path: &str) -> Vec<Effect> {
        if self.uninstall.is_some() {
            return Vec::new();
        }
        let Some(tool) = self.installs.iter().find(|tool| tool.path == path).cloned() else {
            return Vec::new();
        };
        self.clear_uninstall_banners();
        self.uninstall_seq += 1;
        self.uninstall = Some(PendingUninstall {
            tool,
            stage: UninstallStage::Planning,
            seq: self.uninstall_seq,
        });
        vec![Effect::PlanUninstall {
            path: path.to_owned(),
        }]
    }

    pub(super) fn uninstall_planned(
        &mut self,
        path: &str,
        result: Result<UninstallPlan, ServiceError>,
    ) -> Vec<Effect> {
        let Some(pending) = self.uninstall_at(path, |stage| *stage == UninstallStage::Planning)
        else {
            return Vec::new();
        };
        match result {
            Ok(plan) => pending.stage = UninstallStage::Confirming(plan),
            Err(error) => {
                self.uninstall = None;
                self.set_banner(Banner::UninstallFailed(error.message));
            }
        }
        Vec::new()
    }

    pub(super) fn uninstall_answered(&mut self, path: &str, confirmed: bool) -> Vec<Effect> {
        let Some(pending) =
            self.uninstall_at(path, |stage| matches!(stage, UninstallStage::Confirming(_)))
        else {
            return Vec::new();
        };
        if !confirmed {
            self.uninstall = None;
            return Vec::new();
        }
        if let UninstallStage::Confirming(plan) = &pending.stage {
            pending.stage = UninstallStage::Removing(plan.clone());
        }
        vec![Effect::Uninstall {
            path: path.to_owned(),
        }]
    }

    pub(super) fn uninstalled(
        &mut self,
        path: &str,
        result: Result<(), ServiceError>,
    ) -> Vec<Effect> {
        let Some(pending) =
            self.uninstall_at(path, |stage| matches!(stage, UninstallStage::Removing(_)))
        else {
            return Vec::new();
        };
        let name = pending.tool.name.clone();
        let conflicting = match &pending.stage {
            UninstallStage::Removing(plan) => plan.conflicting_app_ids.clone(),
            _ => Vec::new(),
        };
        self.uninstall = None;
        match result {
            Ok(()) => {
                self.set_banner(Banner::Uninstalled { name, conflicting });
                vec![Effect::LoadInstalls]
            }
            Err(error) => {
                self.set_banner(Banner::UninstallFailed(error.message));
                Vec::new()
            }
        }
    }

    /// The pending uninstall of `path` when its stage matches.
    fn uninstall_at(
        &mut self,
        path: &str,
        stage: impl Fn(&UninstallStage) -> bool,
    ) -> Option<&mut PendingUninstall> {
        self.uninstall
            .as_mut()
            .filter(|pending| pending.tool.path == path && stage(&pending.stage))
    }

    fn clear_uninstall_banners(&mut self) {
        self.banners.retain(|banner| {
            !matches!(
                banner,
                Banner::UninstallFailed(_) | Banner::Uninstalled { .. }
            )
        });
    }
}
