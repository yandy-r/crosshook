//! [`LaunchFlow`]: the game and trainer launch flows (Classic `HeroLaunchGate.tsx` with
//! `useLaunchState` and `useLaunchDepGate`).
//!
//! The flow owns the launch panel's state machine (through [`LaunchPanel`]), the prefix
//! dependency gate ([`DepGate`]) and the post-launch warnings ([`LaunchWarnings`]), runs their
//! effects through the bridge's [`LaunchPort`] and [`DepGatePort`], and feeds every started
//! session's stream to both the panel and the [`Console`]:
//!
//! ```text
//! Launch ─▶ gate (repair status, deps; modal: install / skip / repair / retry)
//!        ─▶ panel (offline readiness, validate, start) ─▶ session stream ─▶ panel + console
//! ```
//!
//! - **One stream per session.** A started session's stream is read by one task that hands
//!   each event to the console (output, exit) and to the panel (diagnostic, exit). The panel
//!   ignores sessions it stopped following after a reset or profile switch; the console keeps
//!   showing them until they exit.
//! - **No kill path.** Reset asks for confirmation, then sends `ResetSession`, whose effect
//!   calls the service's `reset_sessions`: only sessions this process registered for the
//!   profile are cancelled.
//! - **Event-driven.** Effects answer once; streams sleep between events; nothing polls.
//! - **Platform facts.** With the shell's nag board ([`LaunchFlow::with_nags`]) the launch area
//!   draws the platform status, the gamescope notice and the launch nags, and the flow asks the
//!   board to re-read the live platform facts at Classic's `check_gamescope_session` moments:
//!   before every launch and when Hero Detail's Launch options tab opens.

use std::collections::HashMap;
use std::rc::Rc;

use crosshook_view_model::hero::HeroTab;
use crosshook_view_model::launch::{
    DepGate, DiagnosticReport, GateIntent, GateScope, LaunchAction, LaunchIntent, LaunchMethod,
    LaunchPhase, LaunchWarnings, PipelineProfile, WarningsIntent,
};
use crosshook_view_model::library::SessionId;
use crosshook_view_model::ViewModel as _;
use crosshook_widgets::overlay::{ConfirmSpec, ModalId, Overlays, Politeness, ToastSpec};
use crosshook_widgets::r#virtual::LogViewState;
use gpui::{App, AppContext as _, Context, Entity, Task};

use super::{pipeline, LaunchPanel, PipelineInputs};
use crate::bridge::{call, DepGatePort, LaunchPort, LaunchTarget, PrefixDepsPort, UiEvent};
use crate::platform::clipboard::Clipboard;
use crate::screens::console::Console;
use crate::screens::nag_board::NagBoard;
use crate::screens::prefix_deps::PrefixDepsPanel;

mod gate;
mod reports;
mod sessions;
mod settle;
mod summary;

pub use settle::BeforeLaunch;
pub use summary::CommandSummary;

pub use gate::{install_error_text, MSG_PROTON_BUILD_REQUIRED};
pub use reports::{PREVIEW_FAILED, PREVIEW_STALE};

/// What the flow needs from outside.
#[derive(Clone)]
pub struct LaunchHost {
    /// Launch service calls.
    pub launch: Rc<dyn LaunchPort>,
    /// Prefix dependency service calls.
    pub gate: Rc<dyn DepGatePort>,
    /// The profile editor’s dependency management port.
    pub prefix_deps: Option<Rc<dyn PrefixDepsPort>>,
    /// Starts the app-event subscription (profile changes, session registry, resync).
    pub events: EventsFn,
    /// The clipboard seam: the preview's command and env, the diagnostic report and the
    /// pipeline detail are copied only when the user asks.
    pub clipboard: Rc<dyn Clipboard>,
}

/// Subscribes the flow to app events; the task is kept for the flow's lifetime.
pub type EventsFn = Rc<dyn Fn(&mut Context<LaunchFlow>) -> Task<()>>;

/// The reset confirmation's fixed, path-free texts.
const RESET_TITLE: &str = "Reset launch session?";
const RESET_BUSY: &str = "A launch is starting; reset again once it has started.";
const TARGET_FAILED: &str = "This profile could not be loaded for launching.";
const RESET_BODY: &str = "This tears down the sessions CrossHook launched for this profile \
     and clears the launch status: their gamescope sessions close. A game or trainer running \
     without gamescope keeps running. Other profiles and programs are not touched.";

/// The launch flows of the profile Hero Detail shows.
pub struct LaunchFlow {
    host: LaunchHost,
    panel: Entity<LaunchPanel>,
    console: Entity<Console>,
    overlays: Overlays,
    announcer: Option<Rc<dyn crosshook_widgets::overlay::Announcer>>,
    profile: Option<String>,
    target: Option<LaunchTarget>,
    /// Bumped per profile switch; an older target load is ignored.
    target_generation: u64,
    /// A launch requested before the target loaded; it runs once the target arrives.
    pending_launch: Option<LaunchAction>,
    /// A target load is in flight; only then may a launch wait for the target.
    target_loading: bool,
    /// Bumped per reset and profile switch; a launch still waiting on option writes
    /// starts only while its generation is current.
    launch_generation: u64,
    gate: DepGate,
    prefix_deps: Option<Entity<PrefixDepsPanel>>,
    gate_modal: Option<ModalId>,
    warnings: LaunchWarnings,
    /// Output of the running dependency install, shown in the gate modal.
    install_log: Option<LogViewState>,
    install_task: Option<Task<()>>,
    /// One stream task per started session, dropped at its end.
    streams: HashMap<SessionId, Task<()>>,
    /// The diagnostic report of the latest own launch; cleared by a new launch, a reset or a
    /// profile switch.
    diagnostic: Option<DiagnosticReport>,
    /// Bumped per dry-run request and profile switch; an older preview is ignored.
    preview_generation: u64,
    /// A dry-run is being built.
    preview_loading: bool,
    /// The Overview's effective-command line, rebuilt whenever the target loads.
    summary: CommandSummary,
    /// Bumped per summary request and profile switch; an older summary is ignored.
    summary_generation: u64,
    announced: String,
    /// Last phase seen by the announcement gate; idle profile/config loads stay quiet.
    pipeline_phase: LaunchPhase,
    /// Forwards each started session's injection rows to the Hero Trainer
    /// tab's tail (set by the shell; `None` without a hero).
    trainer_sink: Option<crate::screens::hero::trainer_tab::TrainerSink>,
    /// The shell's nag board, which the launch area renders its platform status,
    /// gamescope notice and nags from (set by the shell; `None` without a board).
    nags: Option<Entity<NagBoard>>,
    /// Hero Detail's shown tab as last reported by the shell's hero observer.
    last_tab: Option<HeroTab>,
    /// Settles the launch options' pending writes before a launch reads the
    /// profile (set by the shell; `None` launches at once).
    before_launch: Option<BeforeLaunch>,
    _events: Task<()>,
}

impl LaunchFlow {
    /// A flow with no profile selected. `console` receives every session's output.
    pub fn new(
        host: LaunchHost,
        console: Entity<Console>,
        overlays: Overlays,
        cx: &mut Context<Self>,
    ) -> Self {
        let weak = cx.weak_entity();
        let panel = cx.new(|cx| {
            LaunchPanel::new(
                crosshook_view_model::launch::LaunchContext::new(
                    "",
                    LaunchMethod::ProtonRun,
                    false,
                ),
                empty_inputs(LaunchMethod::ProtonRun),
                Rc::new(move |effects, cx| {
                    weak.update(cx, |flow, cx| {
                        for effect in effects {
                            flow.run_launch_effect(effect, cx);
                        }
                    })
                    .ok();
                }),
                cx,
            )
            .with_overlays(overlays.clone())
            .with_clipboard(host.clipboard.clone())
            .with_host_detail()
        });
        cx.observe(&panel, |flow, _, cx| {
            flow.announce_pipeline(cx);
            cx.notify();
        })
        .detach();
        let prefix_deps = host.prefix_deps.as_ref().map(|port| {
            let panel = cx.new(|_| {
                PrefixDepsPanel::new(port.clone(), overlays.clone(), host.clipboard.clone())
            });
            cx.observe(&panel, |_, _, cx| cx.notify()).detach();
            panel
        });
        let events = (host.events)(cx);
        Self {
            host,
            panel,
            console,
            overlays,
            announcer: None,
            profile: None,
            target: None,
            target_generation: 0,
            pending_launch: None,
            target_loading: false,
            launch_generation: 0,
            before_launch: None,
            gate: DepGate::default(),
            prefix_deps,
            gate_modal: None,
            warnings: LaunchWarnings::default(),
            install_log: None,
            install_task: None,
            streams: HashMap::new(),
            diagnostic: None,
            preview_generation: 0,
            preview_loading: false,
            summary: CommandSummary::Unavailable,
            summary_generation: 0,
            announced: String::new(),
            pipeline_phase: LaunchPhase::Idle,
            trainer_sink: None,
            nags: None,
            last_tab: None,
            _events: events,
        }
    }

    /// Forwards started sessions' updates to the Hero Trainer tail.
    pub fn set_trainer_sink(&mut self, sink: crate::screens::hero::trainer_tab::TrainerSink) {
        self.trainer_sink = Some(sink);
    }

    /// Announces pipeline changes through the window's live region.
    pub fn with_announcer(
        mut self,
        announcer: Rc<dyn crosshook_widgets::overlay::Announcer>,
    ) -> Self {
        self.announcer = Some(announcer);
        self
    }

    /// Draws the launch area's platform status, gamescope notice and nags from the shell's
    /// nag board. The flow re-renders whenever the board's registry changes, and asks the
    /// board to re-read the live platform facts before a launch
    /// ([`request_launch`](Self::request_launch)) and when Hero Detail's Launch options tab
    /// opens ([`hero_tab_changed`](Self::hero_tab_changed)).
    pub fn with_nags(mut self, board: Entity<NagBoard>, cx: &mut Context<Self>) -> Self {
        cx.observe(&board, |_, _, cx| cx.notify()).detach();
        self.nags = Some(board);
        self
    }

    /// The shell's nag board, when the shell handed one over.
    pub fn nags(&self) -> Option<&Entity<NagBoard>> {
        self.nags.as_ref()
    }

    /// Hero Detail's shown tab, as the shell's hero observer reports it. The tab becoming
    /// Launch options re-reads the platform facts (Classic's `check_gamescope_session` when
    /// the launch panels open); any other change, and staying on the tab across renders,
    /// reads nothing.
    pub fn hero_tab_changed(&mut self, tab: Option<HeroTab>, cx: &mut Context<Self>) {
        let opened =
            tab == Some(HeroTab::LaunchOptions) && self.last_tab != Some(HeroTab::LaunchOptions);
        self.last_tab = tab;
        if opened {
            self.refresh_platform(cx);
        }
    }

    /// Re-reads the gamescope session flag and the background-protection state through the
    /// board: a cheap environment read, never a probe. Nothing without a board.
    fn refresh_platform(&mut self, cx: &mut Context<Self>) {
        if let Some(board) = &self.nags {
            board.update(cx, NagBoard::refresh_platform);
        }
    }

    /// The launch panel.
    pub fn panel(&self) -> &Entity<LaunchPanel> {
        &self.panel
    }

    /// The profile’s dependency panel, when the shell has a management port.
    pub(crate) fn prefix_deps(&self) -> Option<&Entity<PrefixDepsPanel>> {
        self.prefix_deps.as_ref()
    }

    fn sync_prefix_scope(&self, scope: &GateScope, cx: &mut Context<Self>) {
        if let Some(panel) = &self.prefix_deps {
            panel.update(cx, |panel, cx| panel.set_scope(scope.clone(), cx));
        }
    }

    /// The profile the flow launches.
    pub fn profile(&self) -> Option<&str> {
        self.profile.as_deref()
    }

    /// The gate (tests and the gate modal).
    pub fn gate(&self) -> &DepGate {
        &self.gate
    }

    /// The warnings of the latest launch.
    pub fn warnings(&self) -> &LaunchWarnings {
        &self.warnings
    }

    /// The running install's output, while one runs.
    pub fn install_log(&self) -> Option<&LogViewState> {
        self.install_log.as_ref()
    }

    #[cfg(test)]
    /// Number of session streams being read.
    pub fn live_streams(&self) -> usize {
        self.streams.len()
    }

    /// Whether the game may launch now.
    pub fn can_launch_game(&self, cx: &App) -> bool {
        self.target.is_some() && self.panel.read(cx).state().can_launch_game()
    }

    /// Whether the trainer may launch now.
    pub fn can_launch_trainer(&self, cx: &App) -> bool {
        self.target.is_some()
            && self.panel.read(cx).state().can_launch_trainer()
            && self
                .target
                .as_ref()
                .is_some_and(|t| !t.pipeline.trainer_path.trim().is_empty())
    }

    /// Shows profile `name` (Hero Detail's active profile). A different profile resets the
    /// launch, the gate and the warnings, and loads the new target.
    pub fn set_profile(&mut self, name: Option<&str>, cx: &mut Context<Self>) {
        let name = name
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map(str::to_owned);
        if name == self.profile {
            return;
        }
        self.profile = name.clone();
        self.target = None;
        self.target_loading = false;
        self.pending_launch = None;
        self.launch_generation += 1;
        self.warnings.reduce(WarningsIntent::Clear);
        self.diagnostic = None;
        let _ = self.cancel_preview();
        self.clear_summary();
        self.target_generation += 1;
        let generation = self.target_generation;
        let scope = GateScope {
            profile_name: name.clone().unwrap_or_default(),
            ..GateScope::default()
        };
        self.sync_prefix_scope(&scope, cx);
        self.gate_intent(GateIntent::ScopeChanged(scope), cx);
        let context = crosshook_view_model::launch::LaunchContext::new(
            name.as_deref().unwrap_or_default(),
            LaunchMethod::ProtonRun,
            false,
        );
        self.panel.update(cx, |panel, cx| {
            panel.apply(LaunchIntent::SetContext(context), cx);
            panel.set_inputs(empty_inputs(LaunchMethod::ProtonRun), cx);
        });
        // A profile switch resets the launch context; that is not a launch status change.
        self.pipeline_phase = self.panel.read(cx).state().phase();

        if let Some(name) = name {
            self.load_target(name, generation, cx);
        }
        cx.notify();
    }

    fn load_target(&mut self, name: String, generation: u64, cx: &mut Context<Self>) {
        self.target_loading = true;
        call(
            cx,
            self.host.launch.load_target(name),
            move |flow, result, cx| {
                if flow.target_generation != generation {
                    return;
                }
                flow.target_loading = false;
                match result {
                    Ok(target) => flow.apply_target(target, cx),
                    Err(error) => {
                        tracing::warn!(kind = ?error.kind, "launch target could not be loaded");
                        flow.target = None;
                        flow.clear_summary();
                        if flow.pending_launch.take().is_some() {
                            flow.toast_info(TARGET_FAILED, cx);
                        }
                        cx.notify();
                    }
                }
            },
        )
        .detach();
    }

    fn apply_target(&mut self, target: LaunchTarget, cx: &mut Context<Self>) {
        let inputs = PipelineInputs {
            method: target.context.method,
            profile: Some(target.pipeline.clone()),
            preview: None,
            omit: Vec::new(),
        };
        let context = target.context.clone();
        self.panel.update(cx, |panel, cx| {
            panel.apply(LaunchIntent::SetContext(context), cx);
            panel.set_inputs(inputs, cx);
        });
        self.sync_prefix_scope(&target.gate, cx);
        self.gate_intent(GateIntent::ScopeChanged(target.gate.clone()), cx);
        self.target = Some(target);
        self.refresh_summary(cx);
        if let Some(action) = self.pending_launch.take() {
            // The writes already settled before the launch queued for the target.
            self.launch_now(action, cx);
        }
        cx.notify();
    }

    /// Re-reads the target when the profile changed on disk; forwards session events.
    pub fn on_ui_event(&mut self, event: &UiEvent, cx: &mut Context<Self>) {
        let reload = match event {
            UiEvent::Resync => true,
            UiEvent::ProfilesChanged {
                names,
                favorite_only: false,
            } => self
                .profile
                .as_ref()
                .is_some_and(|p| names.is_empty() || names.contains(p)),
            _ => false,
        };
        if reload {
            if self.cancel_preview() {
                self.toast_info(reports::PREVIEW_STALE, cx);
            }
            if let Some(name) = self.profile.clone() {
                self.target_generation += 1;
                self.load_target(name, self.target_generation, cx);
            }
        }
        self.panel
            .update(cx, |panel, cx| panel.on_ui_event(event, cx));
    }

    /// The user pressed Launch Game or Launch Trainer: the gate checks the prefix first.
    ///
    /// The platform facts are re-read first (Classic's `check_gamescope_session`), so the
    /// gamescope notice and the status strip show the session as it is now.
    pub fn request_launch(&mut self, action: LaunchAction, cx: &mut Context<Self>) {
        if self.settle_before_launch(action, cx) {
            return;
        }
        self.launch_now(action, cx);
    }

    /// [`Self::request_launch`] once pending option writes are on disk.
    fn launch_now(&mut self, action: LaunchAction, cx: &mut Context<Self>) {
        self.refresh_platform(cx);
        if self.target.is_none() && self.profile.is_some() {
            if self.target_loading {
                // The target is still loading (a profile switch): launch once it arrives.
                self.pending_launch = Some(action);
            } else {
                // The last load failed and none is in flight: never queue a launch that a
                // much later reload would start.
                self.toast_info(TARGET_FAILED, cx);
            }
            return;
        }
        let allowed = match action {
            LaunchAction::Game => self.can_launch_game(cx),
            LaunchAction::Trainer => self.can_launch_trainer(cx),
        };
        if allowed {
            self.gate_intent(GateIntent::RequestLaunch(action), cx);
        }
    }

    /// Asks for confirmation, then tears down this profile's own sessions.
    pub fn request_reset(&mut self, cx: &mut Context<Self>) {
        if self.profile.is_none() {
            return;
        }
        let weak = cx.weak_entity();
        let spec = ConfirmSpec::destructive(RESET_TITLE, RESET_BODY, "Reset");
        let opened = self
            .overlays
            .confirm_then(spec, cx, move |confirmed, _, cx| {
                if confirmed {
                    weak.update(cx, |flow, cx| {
                        // A launch that started while the dialog was open is not reset: its
                        // session is not registered yet, so the reset would miss it.
                        if flow.panel.read(cx).state().is_busy() {
                            flow.toast_info(RESET_BUSY, cx);
                        } else {
                            flow.reset(cx);
                        }
                    })
                    .ok();
                }
            });
        if opened.is_none() {
            tracing::warn!("reset confirmation could not open: overlay stack full");
        }
    }

    /// Resets the launch and cancels this profile's own sessions (after confirmation).
    pub fn reset(&mut self, cx: &mut Context<Self>) {
        self.warnings.reduce(WarningsIntent::Clear);
        self.diagnostic = None;
        // A gate check still in flight must not launch after the reset: Cancel drops its
        // operation, so a late reply is ignored. (A running install keeps its modal.)
        self.pending_launch = None;
        // A launch still waiting on option writes must not start after the reset either.
        self.launch_generation += 1;
        self.gate_intent(GateIntent::Cancel, cx);
        self.panel
            .update(cx, |panel, cx| panel.apply(LaunchIntent::ResetSession, cx));
        cx.notify();
    }

    /// The user confirmed the warnings list.
    pub fn confirm_warnings(&mut self, cx: &mut Context<Self>) {
        self.warnings.reduce(WarningsIntent::Confirm);
        cx.notify();
    }

    fn toast_info(&self, title: &'static str, cx: &mut Context<Self>) {
        self.overlays.toast(ToastSpec::info(title), cx);
    }

    fn panel_intent(&mut self, intent: LaunchIntent, cx: &mut Context<Self>) {
        self.panel.update(cx, |panel, cx| panel.apply(intent, cx));
    }

    fn announce_pipeline(&mut self, cx: &mut Context<Self>) {
        let (phase, text) = {
            let panel = self.panel.read(cx);
            (
                panel.state().phase(),
                pipeline::announcement(&panel.nodes()),
            )
        };
        let status_changed = self.pipeline_phase != phase;
        self.pipeline_phase = phase;
        let Some(announcer) = self.announcer.clone() else {
            return;
        };
        if status_changed && text != self.announced {
            self.announced = text.clone();
            announcer.announce(&text, Politeness::Polite, cx);
        }
    }
}

fn empty_inputs(method: LaunchMethod) -> PipelineInputs {
    PipelineInputs {
        method,
        profile: None::<PipelineProfile>,
        preview: None,
        omit: Vec::new(),
    }
}

#[cfg(test)]
mod tests;
