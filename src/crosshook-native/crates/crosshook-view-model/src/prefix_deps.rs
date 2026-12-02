//! Runtime state of the profile's Wine prefix dependency panel.

mod types;
pub use types::*;

use crate::launch::{DependencyState, GateScope, InstallCompletion, RepairPrompt};
use crate::ViewModel;

/// Standalone dependency management for the same scope used by the launch gate.
#[derive(Default)]
pub struct PrefixDeps {
    scope: GateScope,
    generation: u64,
    read_id: u64,
    loading: bool,
    reload: bool,
    active: Option<Action>,
    snapshot: Snapshot,
    live_packages: Vec<ObservedDependency>,
    completion: Option<InstallCompletion>,
    error: Option<String>,
    repair_cleared: bool,
}

impl PrefixDeps {
    /// The profile and its effective prefix.
    pub fn scope(&self) -> &GateScope {
        &self.scope
    }

    /// Identifies the current scope for task delivery and confirmation.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// The most recent load from the dependency service.
    pub fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }

    /// The in-flight local action, if any.
    pub fn active(&self) -> Option<&Action> {
        self.active.as_ref()
    }

    /// The outcome of the latest install in this scope.
    pub fn completion(&self) -> Option<&InstallCompletion> {
        self.completion.as_ref()
    }

    /// A readable error for the latest action to fail.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Ordered package rows, including packages without persisted state.
    pub fn packages(&self) -> impl Iterator<Item = (&str, DependencyState)> {
        self.scope.required_packages.iter().map(|name| {
            let state = self
                .live_packages
                .iter()
                .chain(&self.snapshot.packages)
                .find(|pkg| pkg.status.package_name == *name)
                .map_or(DependencyState::Unknown, |pkg| pkg.status.state);
            (name.as_str(), state)
        })
    }

    /// Whether this prefix is currently held by a job.
    pub fn busy(&self) -> bool {
        self.snapshot
            .repair
            .as_ref()
            .is_some_and(|status| status.in_progress)
    }

    /// The repair prompt and its action, derived from the authoritative journal snapshot.
    pub fn repair_prompt(&self) -> Option<RepairPrompt> {
        self.snapshot.repair.as_ref()?.prompt()
    }

    /// A manual restore verified the Windows version and cleared the journal.
    pub fn repair_cleared(&self) -> bool {
        self.repair_cleared
            && self
                .snapshot
                .repair
                .as_ref()
                .is_some_and(|status| !status.required && !status.in_progress)
    }

    /// Packages eligible for the panel's install buttons.
    pub fn missing(&self) -> Vec<String> {
        self.packages()
            .filter(|(_, state)| {
                matches!(
                    state,
                    DependencyState::Missing | DependencyState::InstallFailed
                )
            })
            .map(|(name, _)| name.to_owned())
            .collect()
    }

    /// Checks the same preconditions when rendering a button and applying its action.
    pub fn allows(&self, action: &Action) -> bool {
        if self.active.is_some() || self.loading || self.busy() || self.scope.prefix_path.is_empty()
        {
            return false;
        }
        let clean = self
            .snapshot
            .repair
            .as_ref()
            .is_some_and(|status| !status.required);
        match action {
            Action::Check => {
                self.snapshot.tool.is_some()
                    && self.repair_prompt().is_none()
                    && !self.scope.required_packages.is_empty()
            }
            Action::Install(packages) => {
                let missing = self.missing();
                clean
                    && self.snapshot.tool.is_some()
                    && !self.snapshot.offline
                    && !packages.is_empty()
                    && packages.iter().all(|pkg| missing.contains(pkg))
            }
            Action::Repair => self.repair_prompt().is_some(),
        }
    }

    fn refresh(&mut self) -> Vec<Effect> {
        if self.scope.prefix_path.is_empty() {
            return Vec::new();
        }
        if self.loading {
            self.reload = true;
            return Vec::new();
        }
        self.loading = true;
        self.read_id += 1;
        vec![Effect::Load {
            generation: self.generation,
            read_id: self.read_id,
            scope: self.scope.clone(),
        }]
    }

    fn finish(&mut self, outcome: Result<ActionOutcome, String>) -> Vec<Effect> {
        let Some(active) = self.active.take() else {
            return Vec::new();
        };
        match outcome {
            Ok(ActionOutcome::Checked(packages)) => self.live_packages = packages,
            Ok(ActionOutcome::Installed(done)) => {
                if let Action::Install(packages) = active {
                    self.live_packages
                        .retain(|row| !packages.contains(&row.status.package_name));
                }
                self.completion = Some(done);
            }
            Ok(ActionOutcome::RepairFinished { cleared }) => self.repair_cleared = cleared,
            Err(error) => self.error = Some(error),
        }
        self.refresh()
    }

    fn apply_snapshot(&mut self, snapshot: Snapshot) {
        let mut snapshot = snapshot;
        if snapshot.packages_known {
            // A readable cache can still hold an older row if the live check's write failed.
            self.live_packages.retain(|live| {
                !snapshot.packages.iter().any(|cached| {
                    cached.status.package_name == live.status.package_name
                        && (cached.status == live.status || cached.checked_at > live.checked_at)
                })
            });
        } else {
            std::mem::swap(&mut snapshot.packages, &mut self.snapshot.packages);
        }
        self.snapshot = snapshot;
    }
}

impl ViewModel for PrefixDeps {
    type Intent = Intent;
    type Effect = Effect;

    fn reduce(&mut self, intent: Intent) -> Vec<Effect> {
        match intent {
            Intent::Scope(scope) if self.scope != scope => {
                let same_prefix = self.scope.profile_name == scope.profile_name
                    && self.scope.prefix_path == scope.prefix_path;
                if same_prefix {
                    self.scope = scope;
                    return self.refresh();
                }
                let generation = self.generation + 1;
                *self = Self {
                    scope,
                    generation,
                    ..Self::default()
                };
                self.refresh()
            }
            Intent::Refresh => self.refresh(),
            Intent::Loaded {
                generation,
                read_id,
                snapshot,
            } if self.generation == generation && self.read_id == read_id => {
                self.loading = false;
                if std::mem::take(&mut self.reload) {
                    return self.refresh();
                }
                self.apply_snapshot(snapshot);
                Vec::new()
            }
            Intent::Run { generation, action }
                if self.generation == generation && self.allows(&action) =>
            {
                self.error = None;
                self.repair_cleared = false;
                if matches!(action, Action::Install(_)) {
                    self.completion = None;
                }
                self.active = Some(action.clone());
                vec![Effect::Run {
                    generation,
                    action,
                    scope: self.scope.clone(),
                }]
            }
            Intent::Finished {
                generation,
                outcome,
            } if self.generation == generation => self.finish(outcome),
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests;
