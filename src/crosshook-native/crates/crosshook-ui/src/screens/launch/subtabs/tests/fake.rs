//! The fake launch-options port the sub-tab tests drive: canned loads,
//! recorded writes, held answers and the Steam preview line it "builds".

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::future::ready;
use std::rc::Rc;

use crosshook_view_model::launch::options::{
    CommandArgEntry, CommandArgs, EnvVarRecord, OfflineReport, SteamPreview, VerifiedTrainerHash,
};
use crosshook_view_model::{ServiceError, ServiceErrorKind};

use crate::bridge::{
    command_args_test_load, environment_test_load, CommandArgsLoad, CommandArgsSaveJob,
    CommandArgsSaveOutcome, EnvironmentLoad, EnvironmentSaveJob, EnvironmentSaveOutcome,
    LaunchOptionsPort, LocalFuture, SteamPreviewRequest,
};

#[derive(Default)]
pub(in super::super) struct Backend {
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
    /// Steam's Copy target.
    pub clipboard: Rc<crate::platform::clipboard::MemoryClipboard>,
}

#[derive(Clone, Default)]
pub(in super::super) struct Fake(pub Rc<RefCell<Backend>>);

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

    fn steam_preview(
        &self,
        request: SteamPreviewRequest,
    ) -> LocalFuture<Result<SteamPreview, ServiceError>> {
        let mut backend = self.0.borrow_mut();
        backend.previews.push(request.clone());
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

impl Fake {
    fn arg_outcome(&self, job: &CommandArgsSaveJob) -> CommandArgsSaveOutcome {
        let mut backend = self.0.borrow_mut();
        if backend.changed && !job.keep_mine {
            return CommandArgsSaveOutcome::ChangedOnDisk {
                revision: crosshook_view_model::profile::autosave::RevisionHash::new(
                    "disk".to_owned(),
                ),
            };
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
