//! The launch panel: status, hint, feedback, the pipeline diagram and its
//! detail panel, driven by the view-model [`LaunchState`].
//!
//! Event-driven only. The panel is fed by its own launch sessions'
//! streams ([`LaunchPanel::attach_session`], one subscription per session)
//! and by registry events from the app event bus
//! ([`LaunchPanel::on_ui_event`]); nothing here runs a timer or polls.
//!
//! Hosted by the launch flows ([`flow::LaunchFlow`], M2-07), which execute
//! its [`LaunchEffect`]s through the bridge and feed the results back with
//! [`LaunchPanel::apply`].

use std::collections::HashMap;
use std::rc::Rc;

use crosshook_view_model::launch::{
    derive_pipeline, LaunchContext, LaunchEffect, LaunchFeedback, LaunchIntent, LaunchMethod,
    LaunchPreview, LaunchState, PipelineNode, PipelineNodeId, PipelineNodeStatus, PipelineProfile,
    SessionUpdate as LaunchUpdate,
};
use crosshook_view_model::library::{SessionEvent, SessionId};
use crosshook_view_model::ViewModel as _;
use crosshook_widgets::overlay::Overlays;
use crosshook_widgets::theme::styles::{self, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, App, ClipboardItem, Context, IntoElement, ParentElement as _, Render, Styled as _, Task,
    Window,
};

use crate::bridge::{stream, EventSource, SessionUpdate, UiEvent};

pub mod actions;
pub mod flow;
pub mod gate_modal;
pub mod pipeline;

use pipeline::detail::{self, DetailModel};
use pipeline::NodeProbe;

/// Receives the effects of each reduce, in order. The host ([`flow::LaunchFlow`]) runs them
/// through the bridge and feeds each result back with [`LaunchPanel::apply`].
pub type EffectSink = Rc<dyn Fn(Vec<LaunchEffect>, &mut App)>;

/// What the pipeline is derived from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PipelineInputs {
    /// Resolved launch method.
    pub method: LaunchMethod,
    /// Tier-1 profile fields; `None` when no profile is selected.
    pub profile: Option<PipelineProfile>,
    /// The dry-run preview, when one ran.
    pub preview: Option<LaunchPreview>,
    /// Nodes the host hides.
    pub omit: Vec<PipelineNodeId>,
}

/// The launch panel view.
pub struct LaunchPanel {
    state: LaunchState,
    inputs: PipelineInputs,
    detail: Option<DetailModel>,
    detail_open: bool,
    copy_status: Option<String>,
    effects: EffectSink,
    /// One live stream task per attached session, dropped at its exit.
    sessions: HashMap<SessionId, Task<()>>,
    overlays: Option<Overlays>,
    probe: Option<NodeProbe>,
    /// Frames rendered (tests check that an event redraws at once).
    #[cfg(test)]
    renders: usize,
}

impl LaunchPanel {
    /// A panel for `context` and `inputs`. Requests the registry snapshot
    /// through `effects` at once.
    pub fn new(
        context: LaunchContext,
        inputs: PipelineInputs,
        effects: EffectSink,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut panel = Self {
            state: LaunchState::new(context),
            detail: inputs.preview.as_ref().map(DetailModel::new),
            inputs,
            detail_open: false,
            copy_status: None,
            effects,
            sessions: HashMap::new(),
            overlays: None,
            probe: None,
            #[cfg(test)]
            renders: 0,
        };
        panel.apply(LaunchIntent::Mount, cx);
        panel
    }

    /// Shows node details as tooltips through the window's overlays.
    pub fn with_overlays(mut self, overlays: Overlays) -> Self {
        self.overlays = Some(overlays);
        self
    }

    /// The launch state.
    pub fn state(&self) -> &LaunchState {
        &self.state
    }

    /// Applies one intent, hands its effects to the sink and re-renders.
    ///
    /// The sink runs after this update returns (`cx.defer`), so a host may
    /// feed a result back synchronously without re-entering the panel. A
    /// reset or a profile switch drops the session subscriptions: the
    /// machine no longer follows those sessions' streams.
    pub fn apply(&mut self, intent: LaunchIntent, cx: &mut Context<Self>) {
        let forgets_sessions = match &intent {
            LaunchIntent::Reset | LaunchIntent::ResetSession => true,
            LaunchIntent::SetContext(context) => {
                context.profile_name != self.state.context().profile_name
            }
            _ => false,
        };
        let effects = self.state.reduce(intent);
        if forgets_sessions {
            self.sessions.clear();
        }
        if !effects.is_empty() {
            let sink = self.effects.clone();
            cx.defer(move |cx| sink(effects, cx));
        }
        cx.notify();
    }

    /// Replaces the pipeline inputs (selected profile, method, preview).
    pub fn set_inputs(&mut self, inputs: PipelineInputs, cx: &mut Context<Self>) {
        self.detail = inputs.preview.as_ref().map(DetailModel::new);
        if self.detail.is_none() {
            self.detail_open = false;
        }
        self.copy_status = None;
        self.inputs = inputs;
        cx.notify();
    }

    /// Feeds an app-bus event: session started/exited, or a resync.
    pub fn on_ui_event(&mut self, event: &UiEvent, cx: &mut Context<Self>) {
        let event = match event {
            UiEvent::Session(event) => event.clone(),
            UiEvent::Resync => SessionEvent::Resync,
            _ => return,
        };
        self.apply(LaunchIntent::Registry(event), cx);
    }

    /// Runs the event stream of an own launch session (handle-first: pass
    /// the stream the launch returned) until its `Exited`.
    pub fn attach_session<S>(&mut self, session: SessionId, source: S, cx: &mut Context<Self>)
    where
        S: EventSource<Item = SessionUpdate>,
    {
        let id = session.clone();
        let task = stream(cx, source, move |panel: &mut Self, update, cx| {
            panel.session_update(&id, update, cx);
        });
        self.sessions.insert(session, task);
    }

    /// Follows `session` without a stream of its own: the host feeds its
    /// updates with [`LaunchPanel::session_update`] (the launch flow shares
    /// one stream between the panel and the console).
    pub fn follow_session(&mut self, session: SessionId) {
        self.sessions.insert(session, Task::ready(()));
    }

    /// Applies one event of a followed session; events of sessions the panel
    /// no longer follows (after a reset or a profile switch) are ignored.
    pub fn session_update(
        &mut self,
        id: &SessionId,
        update: SessionUpdate,
        cx: &mut Context<Self>,
    ) {
        if !self.sessions.contains_key(id) {
            return;
        }
        let update = match update {
            SessionUpdate::Diagnostic { summary, .. } => LaunchUpdate::Diagnostic { summary },
            SessionUpdate::Exited { code, signal } => {
                self.sessions.remove(id);
                LaunchUpdate::Exited { code, signal }
            }
            SessionUpdate::Log(_) | SessionUpdate::Injection { .. } => return,
        };
        self.apply(
            LaunchIntent::Session {
                session: id.clone(),
                update,
            },
            cx,
        );
    }

    /// Number of live session subscriptions.
    pub fn attached_sessions(&self) -> usize {
        self.sessions.len()
    }

    /// The nodes drawn now.
    pub fn nodes(&self) -> Vec<PipelineNode> {
        derive_pipeline(
            self.inputs.method,
            self.inputs.profile.as_ref(),
            self.inputs.preview.as_ref(),
            self.state.phase(),
            &self.inputs.omit,
        )
    }

    /// Records drawn node bounds (tests and snapshot probes).
    pub fn set_probe(&mut self, probe: NodeProbe) {
        self.probe = Some(probe);
    }

    fn toggle_detail(&mut self, cx: &mut Context<Self>) {
        if self.detail.is_some() {
            self.detail_open = !self.detail_open;
            cx.notify();
        }
    }

    fn copy_group(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(group) = self.detail.as_ref().and_then(|d| d.groups.get(index)) else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(group.clipboard_text()));
        // No reset timer (Classic clears it after 2.5 s): the line stays
        // until the next copy or a new preview.
        self.copy_status = Some(detail::copied_status(group));
        cx.notify();
    }

    fn feedback(&self, theme: &Theme) -> Option<gpui::Div> {
        let (color, text) = match self.state.feedback()? {
            LaunchFeedback::Validation(issue) => (ColorToken::Danger, issue.message.clone()),
            LaunchFeedback::Runtime(message) => (ColorToken::Danger, message.clone()),
            LaunchFeedback::Diagnostic(summary) => (ColorToken::Warning, summary.clone()),
        };
        Some(
            styles::text(theme, TextRole::Body)
                .apply(div())
                .text_color(theme.color(color))
                .child(text),
        )
    }
}

impl Render for LaunchPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.renders += 1;
        }
        let theme = Theme::global(cx).clone();
        let nodes = self.nodes();
        let any_active = nodes.iter().any(|n| n.status == PipelineNodeStatus::Active);
        let pulse = pipeline::motion::pulse(&theme, any_active && self.state.is_busy(), cx);
        let entity = cx.entity();
        let toggle = {
            let entity = entity.clone();
            Box::new(move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
                entity.update(cx, Self::toggle_detail);
            })
        };
        let mut body = div()
            .flex()
            .flex_col()
            .gap(theme.spacing(12.0))
            .p(theme.spacing(16.0))
            .size_full()
            .child(
                styles::text(&theme, TextRole::Heading)
                    .apply(div())
                    .child(self.state.status_text()),
            )
            .child(
                styles::text(&theme, TextRole::Muted)
                    .apply(div())
                    .child(self.state.hint_text()),
            );
        if let Some(feedback) = self.feedback(&theme) {
            body = body.child(feedback);
        }
        body = body
            .child(pipeline::pipeline(
                &theme,
                &nodes,
                pulse,
                self.overlays.as_ref(),
                self.probe.as_ref(),
            ))
            .child(detail::toggle(
                &theme,
                self.detail.as_ref(),
                self.detail_open,
                toggle,
            ));
        if let (true, Some(model)) = (self.detail_open, self.detail.as_ref()) {
            body = body.child(detail::panel(
                &theme,
                model,
                self.copy_status.as_deref(),
                |index| {
                    let entity = entity.clone();
                    Box::new(move |_, _, cx| {
                        entity.update(cx, |panel, cx| panel.copy_group(index, cx));
                    })
                },
            ));
        }
        body
    }
}

#[cfg(test)]
mod tests;
