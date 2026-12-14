//! Running the launch panel's effects through the launch port, and reading each started
//! session's stream into the panel and the console.

use crosshook_view_model::launch::{LaunchAction, LaunchEffect, LaunchIntent, WarningsIntent};
use crosshook_view_model::library::{SessionId, SessionKind};
use crosshook_view_model::ViewModel as _;
use gpui::{Context, WeakEntity};

use super::LaunchFlow;
use crate::bridge::{call, StartedLaunch};

impl LaunchFlow {
    pub(super) fn run_launch_effect(&mut self, effect: LaunchEffect, cx: &mut Context<Self>) {
        let port = self.host.launch.clone();
        match effect {
            LaunchEffect::CheckOfflineReadiness {
                generation,
                profile_name,
            } => {
                let work = port.offline_readiness(profile_name);
                call(cx, work, move |flow, result, cx| {
                    let blocking_reasons = match result {
                        Ok(reasons) => Some(reasons),
                        Err(error) => {
                            // The launch proceeds when the check itself fails.
                            tracing::warn!(kind = ?error.kind, "offline readiness check failed");
                            None
                        }
                    };
                    flow.panel_intent(
                        LaunchIntent::ReadinessChecked {
                            generation,
                            blocking_reasons,
                        },
                        cx,
                    );
                })
                .detach();
            }
            LaunchEffect::Validate { generation, action } => {
                let Some(name) = self.profile.clone() else {
                    return;
                };
                call(cx, port.validate(name, action), move |flow, outcome, cx| {
                    flow.panel_intent(
                        LaunchIntent::Validated {
                            generation,
                            outcome,
                        },
                        cx,
                    );
                })
                .detach();
            }
            LaunchEffect::Start { generation, action } => {
                let Some(name) = self.profile.clone() else {
                    return;
                };
                let profile = name.clone();
                call(cx, port.start(name, action), move |flow, result, cx| {
                    flow.started(generation, action, profile, result, cx);
                })
                .detach();
            }
            LaunchEffect::ResetSessions { profile_name } => {
                call(
                    cx,
                    port.reset_sessions(profile_name),
                    |_, result, _| match result {
                        Ok(count) => tracing::debug!(count, "launch sessions reset"),
                        Err(error) => tracing::warn!(kind = ?error.kind, "launch reset failed"),
                    },
                )
                .detach();
            }
            LaunchEffect::RequestSessionSnapshot { token } => {
                call(cx, port.running_sessions(), move |flow, result, cx| match result {
                    Ok((sessions, seq)) => flow.panel_intent(
                        LaunchIntent::SessionSnapshot {
                            token,
                            sessions,
                            seq,
                        },
                        cx,
                    ),
                    Err(error) => {
                        tracing::warn!(kind = ?error.kind, "running sessions could not be read");
                    }
                })
                .detach();
            }
        }
    }

    fn started(
        &mut self,
        generation: u64,
        action: LaunchAction,
        profile: String,
        result: Result<StartedLaunch, String>,
        cx: &mut Context<Self>,
    ) {
        let started = match result {
            Ok(started) => started,
            Err(message) => {
                self.panel_intent(
                    LaunchIntent::Started {
                        generation,
                        result: Err(message),
                    },
                    cx,
                );
                return;
            }
        };
        let StartedLaunch {
            session,
            feed,
            warnings,
        } = started;
        let kind = match action {
            LaunchAction::Game => SessionKind::Game,
            LaunchAction::Trainer => SessionKind::Trainer,
        };
        // The panel follows the session only while the launch is still current; the console
        // shows the output either way, since the process runs.
        let current = self.panel.read(cx).state().generation() == generation;
        if current {
            self.diagnostic = None;
            self.warnings.reduce(WarningsIntent::Received {
                generation,
                warnings,
            });
        }
        self.console.update(cx, |console, cx| {
            // A stale launch never displaces the live session of its tab.
            if current || !console.has_live(kind) {
                console.attach(session.clone(), kind, profile, cx);
            }
        });
        let id = session.clone();
        self.panel.update(cx, |panel, cx| {
            if current {
                panel.follow_session(id.clone());
            }
            panel.apply(
                LaunchIntent::Started {
                    generation,
                    result: Ok(id),
                },
                cx,
            );
        });
        let id = session.clone();
        let ended = session.clone();
        let task = cx.spawn(async move |flow: WeakEntity<Self>, cx| {
            let reader = flow.clone();
            let mut feed = feed;
            while let Some(update) = crate::bridge::EventSource::next(&mut feed).await {
                let delivered = reader.update(cx, |flow, cx| flow.session_event(&id, update, cx));
                if delivered.is_err() {
                    return;
                }
            }
            flow.update(cx, |flow, cx| flow.stream_ended(&ended, cx))
                .ok();
        });
        self.streams.insert(session, task);
        cx.notify();
    }

    fn session_event(
        &mut self,
        id: &SessionId,
        update: crate::bridge::SessionUpdate,
        cx: &mut Context<Self>,
    ) {
        // The Trainer tail sees every update (it scopes injection rows
        // itself); this runs before the console/panel split so a row
        // lands within the same frame the flow receives it.
        if let Some(sink) = self.trainer_sink.clone() {
            sink(id.clone(), update.clone(), cx);
        }
        if matches!(update, crate::bridge::SessionUpdate::Log(_)) {
            self.console
                .update(cx, |console, cx| console.update(id, update, cx));
            return;
        }
        if let crate::bridge::SessionUpdate::Diagnostic { report, .. } = &update {
            self.record_diagnostic(id, (**report).clone(), cx);
        }
        self.console
            .update(cx, |console, cx| console.update(id, update.clone(), cx));
        self.panel
            .update(cx, |panel, cx| panel.session_update(id, update, cx));
    }

    fn stream_ended(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        self.streams.remove(id);
        self.console
            .update(cx, |console, cx| console.stream_ended(id, cx));
    }
}
