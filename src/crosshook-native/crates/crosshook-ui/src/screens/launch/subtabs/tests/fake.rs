//! The fake launch-options port the sub-tab tests drive: canned loads,
//! recorded writes, held answers and the Steam preview line it "builds".

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::future::ready;
use std::rc::Rc;

use crosshook_view_model::launch::options::protondb::{
    Acceptance, CatalogEnvIndex, LookupResult, SuggestionSet,
};
use crosshook_view_model::launch::options::{
    BundledPreset, CapabilityStatus, CommandArgEntry, CommandArgs, EnvVarRecord, GamescopeRecord,
    MangoHudPreset, MangoHudRecord, OfflineReport, OptimizationEntry, OptimizationsRecord,
    SteamPreview, VerifiedTrainerHash,
};
use crosshook_view_model::profile::autosave::RevisionHash;
use crosshook_view_model::{ServiceError, ServiceErrorKind};

use crate::bridge::{
    command_args_test_load, environment_test_load, CommandArgsLoad, CommandArgsSaveJob,
    CommandArgsSaveOutcome, EnvironmentLoad, EnvironmentSaveJob, EnvironmentSaveOutcome,
    GamescopeLoad, GamescopeSaveJob, GamescopeSaveOutcome, LaunchOptionsPort, LocalFuture,
    MangoHudLoad, MangoHudSaveJob, MangoHudSaveOutcome, OptimizationPresetAction,
    OptimizationsLoad, OptimizationsSaveJob, OptimizationsSaveOutcome, ProtonDbPort,
    SteamPreviewRequest,
};

#[derive(Default)]
pub(crate) struct Backend {
    /// The record each profile loads.
    pub records: BTreeMap<String, EnvVarRecord>,
    /// Every committed write: profile and record.
    pub saves: Vec<(String, EnvVarRecord)>,
    /// The next write fails.
    pub fail: bool,
    /// Every write without keep-mine finds the file changed on disk.
    pub changed: bool,
    /// Writes land on disk at once but answer only when released.
    pub hold: bool,
    /// The answers of held writes, oldest first.
    pub held: Vec<tokio::sync::oneshot::Sender<()>>,
    /// The readiness report every check returns.
    pub report: Option<OfflineReport>,
    pub readiness_checks: Vec<String>,
    /// The curated argument catalog.
    pub catalog: Vec<CommandArgEntry>,
    /// The command arguments each profile loads.
    pub args: BTreeMap<String, CommandArgs>,
    /// Every committed command-arguments write.
    pub arg_saves: Vec<(String, CommandArgs)>,
    /// Every Steam preview asked for.
    pub previews: Vec<SteamPreviewRequest>,
    pub steam_preview_error: Option<String>,
    /// Steam's Copy target.
    pub clipboard: Rc<crate::platform::clipboard::MemoryClipboard>,
    /// What every ProtonDB lookup returns (`None`: it fails).
    pub lookup: Option<LookupResult>,
    /// Every lookup asked for: app id and force.
    pub lookups: Vec<(String, bool)>,
    /// The smart suggestions every request returns.
    pub suggestions: SuggestionSet,
    /// Every suggestions request: app id and profile.
    pub suggestion_requests: Vec<(String, String)>,
    /// Every accepted suggestion: profile and acceptance.
    pub accepts: Vec<(String, Acceptance)>,
    /// The next accept fails with this message.
    pub accept_error: Option<String>,
    /// Every dismissal: profile, app id and key.
    pub dismissals: Vec<(String, String, String)>,
    /// The optimization catalog's env pairs.
    pub catalog_env: CatalogEnvIndex,
    /// The launch optimization catalog (`None`: loading it fails).
    pub optimization_catalog: Option<Vec<OptimizationEntry>>,
    /// The bundled presets.
    pub bundled: Vec<BundledPreset>,
    /// The host capabilities.
    pub capabilities: Vec<CapabilityStatus>,
    /// Capabilities calls fail while set.
    pub capabilities_fail: bool,
    /// The optimizations each profile loads.
    pub optimizations: BTreeMap<String, OptimizationsRecord>,
    /// Every committed optimizations write.
    pub optimization_saves: Vec<(String, OptimizationsRecord)>,
    /// Every preset action.
    pub preset_actions: Vec<OptimizationPresetAction>,
    /// The built-in MangoHud presets.
    pub mangohud_presets: Vec<MangoHudPreset>,
    /// The MangoHud section each profile loads.
    pub mangohud: BTreeMap<String, MangoHudRecord>,
    /// Every committed MangoHud write.
    pub mangohud_saves: Vec<(String, MangoHudRecord)>,
    /// The gamescope section each profile loads.
    pub gamescope: BTreeMap<String, GamescopeRecord>,
    /// Every committed gamescope write.
    pub gamescope_saves: Vec<(String, GamescopeRecord)>,
}

impl ProtonDbPort for Fake {
    fn lookup(
        &self,
        app_id: String,
        force: bool,
    ) -> LocalFuture<Result<LookupResult, ServiceError>> {
        let mut backend = self.0.borrow_mut();
        backend.lookups.push((app_id, force));
        let result = backend
            .lookup
            .clone()
            .ok_or_else(|| ServiceError::new(ServiceErrorKind::Unavailable, "offline"));
        Box::pin(ready(result))
    }

    fn suggestions(
        &self,
        app_id: String,
        name: String,
    ) -> LocalFuture<Result<SuggestionSet, ServiceError>> {
        let mut backend = self.0.borrow_mut();
        backend.suggestion_requests.push((app_id, name));
        Box::pin(ready(Ok(backend.suggestions.clone())))
    }

    /// Writes like the service: an env var lands in the profile's record.
    fn accept(
        &self,
        name: String,
        acceptance: Acceptance,
    ) -> LocalFuture<Result<(), ServiceError>> {
        let mut backend = self.0.borrow_mut();
        if let Some(message) = backend.accept_error.take() {
            return Box::pin(ready(Err(ServiceError::new(
                ServiceErrorKind::Validation { field: "env_key" },
                message,
            ))));
        }
        if let Acceptance::EnvVar { key, value } = &acceptance {
            backend
                .records
                .entry(name.clone())
                .or_default()
                .insert(key.clone(), value.clone());
        }
        backend.accepts.push((name, acceptance));
        Box::pin(ready(Ok(())))
    }

    fn dismiss(
        &self,
        name: String,
        app_id: String,
        key: String,
    ) -> LocalFuture<Result<(), ServiceError>> {
        self.0.borrow_mut().dismissals.push((name, app_id, key));
        Box::pin(ready(Ok(())))
    }

    fn catalog_env_index(&self) -> LocalFuture<Option<CatalogEnvIndex>> {
        Box::pin(ready(Some(self.0.borrow().catalog_env.clone())))
    }
}

#[derive(Clone, Default)]
pub(crate) struct Fake(pub Rc<RefCell<Backend>>);

impl LaunchOptionsPort for Fake {
    fn offline_readiness(&self, name: String) -> LocalFuture<Result<OfflineReport, ServiceError>> {
        self.0.borrow_mut().readiness_checks.push(name.clone());
        let report = self.0.borrow().report.clone();
        Box::pin(ready(
            report
                .map(|r| OfflineReport {
                    profile_name: name,
                    ..r
                })
                .ok_or_else(|| {
                    ServiceError::new(ServiceErrorKind::Unavailable, "metadata store unavailable")
                }),
        ))
    }

    fn verify_trainer_hash(
        &self,
        _name: String,
    ) -> LocalFuture<Result<VerifiedTrainerHash, ServiceError>> {
        Box::pin(ready(Ok(VerifiedTrainerHash {
            hash: "00".into(),
            from_cache: false,
            file_size: 1,
            uncached: false,
        })))
    }

    fn load_environment(&self, name: String) -> LocalFuture<Result<EnvironmentLoad, ServiceError>> {
        let record = self
            .0
            .borrow()
            .records
            .get(&name)
            .cloned()
            .unwrap_or_default();
        Box::pin(ready(Ok(environment_test_load(&record))))
    }

    fn save_environment(&self, job: EnvironmentSaveJob) -> LocalFuture<EnvironmentSaveOutcome> {
        if self.0.borrow().changed && !job.keep_mine {
            return Box::pin(ready(EnvironmentSaveOutcome::ChangedOnDisk {
                revision: crosshook_view_model::profile::autosave::RevisionHash::new(
                    "disk".to_owned(),
                ),
            }));
        }
        if std::mem::take(&mut self.0.borrow_mut().fail) {
            return Box::pin(ready(EnvironmentSaveOutcome::Failed(ServiceError::new(
                ServiceErrorKind::Internal,
                "Disk is full.",
            ))));
        }
        let mut backend = self.0.borrow_mut();
        backend.saves.push((job.name.clone(), job.env_vars.clone()));
        backend.records.insert(job.name, job.env_vars.clone());
        let loaded = environment_test_load(&job.env_vars);
        if backend.hold {
            let (release, released) = tokio::sync::oneshot::channel();
            backend.held.push(release);
            return Box::pin(async move {
                let _ = released.await;
                EnvironmentSaveOutcome::Committed {
                    revision: loaded.revision.clone(),
                    loaded: Box::new(loaded),
                }
            });
        }
        Box::pin(ready(EnvironmentSaveOutcome::Committed {
            revision: loaded.revision.clone(),
            loaded: Box::new(loaded),
        }))
    }

    fn command_argument_catalog(&self) -> LocalFuture<Result<Vec<CommandArgEntry>, ServiceError>> {
        Box::pin(ready(Ok(self.0.borrow().catalog.clone())))
    }

    fn load_command_arguments(
        &self,
        name: String,
    ) -> LocalFuture<Result<CommandArgsLoad, ServiceError>> {
        let args = self.0.borrow().args.get(&name).cloned().unwrap_or_default();
        Box::pin(ready(Ok(command_args_test_load(&args))))
    }

    fn save_command_arguments(
        &self,
        job: CommandArgsSaveJob,
    ) -> LocalFuture<CommandArgsSaveOutcome> {
        let outcome = self.arg_outcome(&job);
        let mut backend = self.0.borrow_mut();
        if backend.hold {
            let (release, released) = tokio::sync::oneshot::channel();
            backend.held.push(release);
            return Box::pin(async move {
                let _ = released.await;
                outcome
            });
        }
        Box::pin(ready(outcome))
    }

    fn optimization_catalog(&self) -> LocalFuture<Result<Vec<OptimizationEntry>, ServiceError>> {
        let catalog = self.0.borrow().optimization_catalog.clone();
        Box::pin(ready(catalog.ok_or_else(|| {
            ServiceError::new(ServiceErrorKind::Internal, "catalog unavailable")
        })))
    }

    fn bundled_optimization_presets(
        &self,
    ) -> LocalFuture<Result<Vec<BundledPreset>, ServiceError>> {
        Box::pin(ready(Ok(self.0.borrow().bundled.clone())))
    }

    fn capabilities(&self) -> LocalFuture<Result<Vec<CapabilityStatus>, ServiceError>> {
        let backend = self.0.borrow();
        if backend.capabilities_fail {
            return Box::pin(ready(Err(ServiceError::new(
                ServiceErrorKind::Internal,
                "readiness unavailable",
            ))));
        }
        Box::pin(ready(Ok(backend.capabilities.clone())))
    }

    fn load_optimizations(
        &self,
        name: String,
    ) -> LocalFuture<Result<OptimizationsLoad, ServiceError>> {
        Box::pin(ready(Ok(self.optimizations_load(&name))))
    }

    fn save_optimizations(
        &self,
        job: OptimizationsSaveJob,
    ) -> LocalFuture<OptimizationsSaveOutcome> {
        let outcome = self.optimizations_outcome(job);
        self.held_or_ready(outcome)
    }

    fn optimization_preset(
        &self,
        action: OptimizationPresetAction,
    ) -> LocalFuture<Result<OptimizationsLoad, ServiceError>> {
        Box::pin(ready(Ok(self.apply_preset(action))))
    }

    fn mangohud_presets(&self) -> LocalFuture<Result<Vec<MangoHudPreset>, ServiceError>> {
        Box::pin(ready(Ok(self.0.borrow().mangohud_presets.clone())))
    }

    fn load_mangohud(&self, name: String) -> LocalFuture<Result<MangoHudLoad, ServiceError>> {
        Box::pin(ready(Ok(self.mangohud_load(&name))))
    }

    fn save_mangohud(&self, job: MangoHudSaveJob) -> LocalFuture<MangoHudSaveOutcome> {
        let outcome = self.mangohud_outcome(job);
        self.held_or_ready(outcome)
    }

    fn load_gamescope(&self, name: String) -> LocalFuture<Result<GamescopeLoad, ServiceError>> {
        Box::pin(ready(Ok(self.gamescope_load(&name))))
    }

    fn save_gamescope(&self, job: GamescopeSaveJob) -> LocalFuture<GamescopeSaveOutcome> {
        let outcome = self.gamescope_outcome(job);
        self.held_or_ready(outcome)
    }

    fn steam_preview(
        &self,
        request: SteamPreviewRequest,
    ) -> LocalFuture<Result<SteamPreview, ServiceError>> {
        let mut backend = self.0.borrow_mut();
        backend.previews.push(request.clone());
        if let Some(message) = &backend.steam_preview_error {
            return Box::pin(ready(Err(ServiceError::new(
                ServiceErrorKind::Validation { field: "env_key" },
                message.clone(),
            ))));
        }
        let env = request.env_vars.unwrap_or_else(|| {
            backend
                .records
                .get(&request.name)
                .cloned()
                .unwrap_or_default()
        });
        let args = request
            .args
            .unwrap_or_else(|| backend.args.get(&request.name).cloned().unwrap_or_default());
        Box::pin(ready(Ok(SteamPreview {
            line: fake_line(&env, &args),
            advisories: Vec::new(),
        })))
    }
}

/// The bridge's revision check (`profile_write::checked_disk`): a write that is
/// not "Keep my changes" is refused when the file's `current` revision is not
/// the one the write expected, or always while `changed` is set. `Some` is the
/// revision the refusal reports.
pub(super) fn refused(
    changed: bool,
    expected: Option<&RevisionHash>,
    keep_mine: bool,
    current: &RevisionHash,
) -> Option<RevisionHash> {
    if keep_mine {
        return None;
    }
    if changed {
        return Some(RevisionHash::new("disk".to_owned()));
    }
    expected
        .is_some_and(|expected| expected != current)
        .then(|| current.clone())
}

impl Fake {
    fn arg_outcome(&self, job: &CommandArgsSaveJob) -> CommandArgsSaveOutcome {
        let current = command_args_test_load(
            &self
                .0
                .borrow()
                .args
                .get(&job.name)
                .cloned()
                .unwrap_or_default(),
        )
        .revision;
        let mut backend = self.0.borrow_mut();
        if let Some(revision) = refused(
            backend.changed,
            job.expected.as_ref(),
            job.keep_mine,
            &current,
        ) {
            return CommandArgsSaveOutcome::ChangedOnDisk { revision };
        }
        if std::mem::take(&mut backend.fail) {
            return CommandArgsSaveOutcome::Failed(ServiceError::new(
                ServiceErrorKind::Internal,
                "Disk is full.",
            ));
        }
        backend.arg_saves.push((job.name.clone(), job.args.clone()));
        backend.args.insert(job.name.clone(), job.args.clone());
        let loaded = command_args_test_load(&job.args);
        CommandArgsSaveOutcome::Committed {
            revision: loaded.revision.clone(),
            loaded: Box::new(loaded),
        }
    }
}

/// The line the fake "builds": the env pairs, `%command%`, then the tokens.
pub(in super::super) fn fake_line(env: &EnvVarRecord, args: &CommandArgs) -> String {
    let mut parts: Vec<String> = env.iter().map(|(k, v)| format!("{k}={v}")).collect();
    parts.push("%command%".into());
    parts.extend(args.enabled_argument_ids.iter().map(|id| format!("-{id}")));
    parts.extend(args.custom_args.iter().cloned());
    parts.join(" ")
}
