//! The fake launch runner: the `LaunchPort` and `DepGatePort` of a shell whose
//! Library, Hero Detail and profile stores are real (or deterministic fakes).
//! Launching a game needs Proton, Wine and the host tools, which no test may
//! run, so `start` hands out a session whose events the test sends itself;
//! every call is logged. Shared by the `core_loop` and `snapshots` suites.

use std::cell::RefCell;
use std::future::ready;
use std::rc::Rc;

use crosshook_ui::bridge::{
    DepGatePort, DryRun, InjectionSeverity, InstallFeed, LaunchPort, LaunchTarget, LocalFuture,
    LogUpdate, SessionFeed, SessionUpdate, StartedLaunch,
};
use crosshook_ui::platform::clipboard::MemoryClipboard;
use crosshook_ui::screens::launch::flow::LaunchHost;
use crosshook_ui::shell::ShellLaunchHost;
use crosshook_view_model::hero::InjectionSource;
use crosshook_view_model::launch::diagnostic::{
    DiagnosticMatch, DiagnosticReport, DiagnosticSuggestion,
};
use crosshook_view_model::launch::preview::{EnvVar, EnvVarSource, PreviewValidation, ProtonSetup};
use crosshook_view_model::launch::{
    CommandToken, DependencyState, DependencyStatus, GateScope, LaunchAction, LaunchContext,
    LaunchMethod, LaunchPreview, LaunchWarning, PipelineProfile, RepairStatus, TokenTone,
    ValidationOutcome,
};
use crosshook_view_model::library::{RunningSession, SessionId, SessionKind};
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use futures_util::stream::StreamExt as _;
use gpui::Task;
use tokio::sync::mpsc;

/// The fixture prefix of the launch target and the dependency gate.
pub const PREFIX: &str = "/pfx/bench";

/// The shell's launch host over the fake runner. The console starts collapsed,
/// as Classic's does until a launch.
pub fn launch_host(fake: &FakeLaunch, clipboard: Rc<MemoryClipboard>) -> ShellLaunchHost {
    let port = Rc::new(fake.clone());
    ShellLaunchHost {
        flow: LaunchHost {
            launch: port.clone(),
            gate: port,
            prefix_deps: None,
            events: Rc::new(|_| Task::ready(())),
            clipboard: clipboard.clone(),
        },
        console_collapsed: true,
        persist_console: Rc::new(|_, _| {}),
        clipboard,
    }
}

pub struct Backend {
    /// Every service call, in order.
    pub calls: Vec<String>,
    /// Packages the dependency status reports missing.
    pub missing: Vec<String>,
    /// Warnings the next start returns.
    pub warnings: Vec<LaunchWarning>,
    /// Senders of the started sessions' streams, in start order.
    pub sessions: Vec<mpsc::UnboundedSender<SessionUpdate>>,
    /// The dry-run answer; `Err` makes Dry-run fail.
    pub preview: Result<DryRun, ServiceError>,
}

impl Default for Backend {
    fn default() -> Self {
        Self {
            calls: Vec::new(),
            missing: Vec::new(),
            warnings: Vec::new(),
            sessions: Vec::new(),
            preview: Ok(dry_run()),
        }
    }
}

/// A shared [`Backend`] behind both ports.
#[derive(Clone, Default)]
pub struct FakeLaunch(pub Rc<RefCell<Backend>>);

impl FakeLaunch {
    fn log(&self, call: impl Into<String>) {
        self.0.borrow_mut().calls.push(call.into());
    }

    /// Every service call so far, in order.
    pub fn calls(&self) -> Vec<String> {
        self.0.borrow().calls.clone()
    }

    /// Sends one event on session `index`'s stream (the test is the child).
    pub fn send(&self, index: usize, update: SessionUpdate) {
        self.0.borrow().sessions[index]
            .send(update)
            .expect("the session stream is open until the test ends it");
    }
}

/// A proton_run target for the fixture profile: a buildable request and one
/// required prefix package.
pub fn target(name: &str) -> LaunchTarget {
    LaunchTarget {
        context: LaunchContext::new(name, LaunchMethod::ProtonRun, true),
        pipeline: PipelineProfile {
            game_executable_path: "/games/bench/game.exe".into(),
            prefix_path: PREFIX.into(),
            proton_path: "/proton".into(),
            steam_app_id: String::new(),
            trainer_path: "/trainers/bench/trainer.exe".into(),
            enabled_optimizations: 0,
        },
        gate: GateScope {
            profile_name: name.into(),
            prefix_path: PREFIX.into(),
            required_packages: vec!["vcrun2019".into()],
            auto_install: false,
        },
    }
}

/// A proton_run dry-run: one custom env var, one wrapper, Proton and a flag.
pub fn dry_run() -> DryRun {
    let var = |key: &str, value: &str, source| EnvVar {
        key: key.into(),
        value: value.into(),
        source,
    };
    DryRun {
        command: vec![
            CommandToken {
                text: "WINEPREFIX".into(),
                tone: TokenTone::EnvKey,
            },
            CommandToken {
                text: "=\"".into(),
                tone: TokenTone::Comment,
            },
            CommandToken {
                text: PREFIX.into(),
                tone: TokenTone::Value,
            },
            CommandToken {
                text: "\" /proton run ".into(),
                tone: TokenTone::Comment,
            },
            CommandToken {
                text: "/games/bench/game.exe".into(),
                tone: TokenTone::Binary,
            },
            CommandToken {
                text: " --windowed".into(),
                tone: TokenTone::Flag,
            },
        ],
        preview: LaunchPreview {
            resolved_method: LaunchMethod::ProtonRun,
            validation: PreviewValidation::default(),
            environment: Some(vec![var("WINEPREFIX", PREFIX, EnvVarSource::ProtonRuntime)]),
            cleared_variables: Vec::new(),
            wrappers: Some(vec!["gamemoderun".into()]),
            wrapper_details: None,
            effective_command: Some(
                "gamemoderun /proton run /games/bench/game.exe --windowed".to_owned(),
            ),
            directives_error: None,
            steam_launch_options: None,
            proton_setup: Some(ProtonSetup {
                wine_prefix_path: PREFIX.into(),
                proton_executable: "/proton".into(),
            }),
            game_executable: "/games/bench/game.exe".into(),
            game_executable_name: "game.exe".into(),
            trainer: None,
            umu_decision: None,
        },
    }
}

impl LaunchPort for FakeLaunch {
    fn load_target(&self, name: String) -> LocalFuture<Result<LaunchTarget, ServiceError>> {
        self.log(format!("target {name}"));
        Box::pin(ready(Ok(target(&name))))
    }

    fn offline_readiness(&self, name: String) -> LocalFuture<Result<Vec<String>, ServiceError>> {
        self.log(format!("readiness {name}"));
        Box::pin(ready(Ok(Vec::new())))
    }

    fn validate(&self, name: String, action: LaunchAction) -> LocalFuture<ValidationOutcome> {
        self.log(format!("validate {name} {action:?}"));
        Box::pin(ready(ValidationOutcome::Passed))
    }

    fn start(
        &self,
        name: String,
        action: LaunchAction,
    ) -> LocalFuture<Result<StartedLaunch, String>> {
        self.log(format!("start {name} {action:?}"));
        let (tx, rx) = mpsc::unbounded_channel();
        let mut backend = self.0.borrow_mut();
        backend.sessions.push(tx);
        let index = backend.sessions.len();
        let warnings = std::mem::take(&mut backend.warnings);
        let feed = SessionFeed::new(
            futures_util::stream::unfold(
                rx,
                |mut rx| async move { rx.recv().await.map(|u| (u, rx)) },
            )
            .boxed_local(),
        );
        Box::pin(ready(Ok(StartedLaunch {
            session: SessionId::new(format!("session-{index}")),
            feed,
            warnings,
        })))
    }

    fn preview(&self, name: String) -> LocalFuture<Result<DryRun, ServiceError>> {
        self.log(format!("preview {name}"));
        let answer = self.0.borrow().preview.clone();
        Box::pin(ready(answer))
    }

    fn reset_sessions(&self, name: String) -> LocalFuture<Result<usize, ServiceError>> {
        self.log(format!("reset {name}"));
        Box::pin(ready(Ok(1)))
    }

    fn running_sessions(&self) -> LocalFuture<Result<(Vec<RunningSession>, u64), ServiceError>> {
        Box::pin(ready(Ok((Vec::new(), 0))))
    }
}

impl DepGatePort for FakeLaunch {
    fn repair_status(
        &self,
        _profile: String,
        prefix: String,
    ) -> LocalFuture<Result<RepairStatus, ServiceError>> {
        self.log(format!("repair-status {prefix}"));
        Box::pin(ready(Ok(RepairStatus::default())))
    }

    fn dependency_status(
        &self,
        profile: String,
        prefix: String,
    ) -> LocalFuture<Result<Vec<DependencyStatus>, ServiceError>> {
        self.log(format!("deps {profile} {prefix}"));
        let missing = self.0.borrow().missing.clone();
        let statuses = ["vcrun2019"]
            .into_iter()
            .map(|package| DependencyStatus {
                package_name: package.into(),
                state: if missing.iter().any(|m| m == package) {
                    DependencyState::Missing
                } else {
                    DependencyState::Installed
                },
            })
            .collect();
        Box::pin(ready(Ok(statuses)))
    }

    fn start_install(
        &self,
        profile: String,
        prefix: String,
        packages: Vec<String>,
    ) -> LocalFuture<Result<InstallFeed, ServiceError>> {
        self.log(format!("install {profile} {prefix} {}", packages.join(",")));
        Box::pin(ready(Err(ServiceError::new(
            ServiceErrorKind::Unavailable,
            "offline mode is enabled",
        ))))
    }

    fn repair(
        &self,
        _profile: String,
        prefix: String,
    ) -> LocalFuture<Result<RepairStatus, ServiceError>> {
        self.log(format!("repair {prefix}"));
        Box::pin(ready(Ok(RepairStatus::default())))
    }
}

/// A session event: one line of child output.
pub fn line(text: &str) -> SessionUpdate {
    SessionUpdate::Log(LogUpdate::Lines(vec![text.to_owned()]))
}

/// A session event: the child exited with `code`.
pub fn exited(code: i32) -> SessionUpdate {
    SessionUpdate::Exited {
        code: Some(code),
        signal: None,
    }
}

/// A sanitized injection row from `profile`'s session of `kind`.
pub fn injection(kind: SessionKind, profile: &str, message: &str) -> SessionUpdate {
    SessionUpdate::Injection {
        severity: InjectionSeverity::Info,
        message: message.to_owned(),
        profile_name: profile.to_owned(),
        timestamp: "2026-06-05T12:00:00.000Z".into(),
        source: InjectionSource::Trainer,
        session_kind: kind,
        hook_name: None,
        unsupported_runtime: false,
    }
}

/// A post-exit diagnostic report: a crash with one pattern match.
pub fn diagnostic(summary: &str) -> SessionUpdate {
    use crosshook_view_model::launch::preview::Severity;
    SessionUpdate::Diagnostic {
        summary: summary.to_owned(),
        report: Box::new(DiagnosticReport {
            severity: Severity::Fatal,
            summary: summary.to_owned(),
            exit_description: "The game exited with code 1 before its window opened.".into(),
            failure_mode: "crash".into(),
            exit_code: Some(1),
            signal: None,
            pattern_matches: vec![DiagnosticMatch {
                severity: Severity::Fatal,
                summary: "wined3d: Failed to create swap chain".into(),
                suggestion: "Enable DXVK for this prefix.".into(),
            }],
            suggestions: vec![DiagnosticSuggestion {
                severity: Severity::Warning,
                title: "Check the prefix".into(),
                description: "Run the Windows version repair.".into(),
            }],
            copy_text: "{\n  \"summary\": \"crash\"\n}".into(),
        }),
    }
}
