//! [`Announcer`]: speaks messages to screen readers through two live regions, without moving
//! focus. It replaces Classic's `aria-live` regions.
//!
//! The window's root view places [`Announcer::view`] once. It draws two zero-size nodes that
//! hold no focus handle: a `Role::Status` node with `Live::Polite` and a `Role::Alert` node with
//! `Live::Assertive`. Each shown message is a synthetic `Role::Label` child whose id is the
//! message's sequence number, so a screen reader sees a new node and speaks it. What is shown,
//! repeated or held back is decided by [`LiveRegions`].
//!
//! Announcing re-renders only the regions' own view. A timer runs only while a message waits or
//! has yet to expire; an idle announcer schedules nothing.

use std::time::Instant;

use gpui::{
    accesskit, div, AnyView, App, AppContext as _, Context, Entity, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, Task,
    Window,
};

use super::live::{LiveConfig, LiveMessage, LiveRegions, Outcome};
use crate::overlay::{self, Politeness};

/// The element ids of the two regions. Stable, so the regions stay the same nodes across frames.
const POLITE_REGION_ID: &str = "crosshook-live-polite";
const ASSERTIVE_REGION_ID: &str = "crosshook-live-assertive";

/// The live regions of one window. Cheap to clone: clones share the regions.
#[derive(Clone)]
pub struct Announcer(Entity<LiveRegionsView>);

impl Announcer {
    /// An announcer with the default timing ([`LiveConfig::default`]).
    pub fn new(cx: &mut App) -> Self {
        Self::with_config(LiveConfig::default(), cx)
    }

    pub fn with_config(config: LiveConfig, cx: &mut App) -> Self {
        Self(cx.new(|_| LiveRegionsView {
            model: LiveRegions::new(config),
            timer: None,
            armed: None,
        }))
    }

    /// Speaks `message` once the screen reader is idle: a status, a saved setting, a finished
    /// job. The text must already be path-free.
    pub fn polite(&self, message: &str, cx: &mut App) -> Outcome {
        self.say(message, Politeness::Polite, cx)
    }

    /// Interrupts the screen reader with `message`: an error or a failed launch. The text must
    /// already be path-free.
    pub fn assertive(&self, message: &str, cx: &mut App) -> Outcome {
        self.say(message, Politeness::Assertive, cx)
    }

    fn say(&self, message: &str, politeness: Politeness, cx: &mut App) -> Outcome {
        self.0.update(cx, |view, cx| {
            let now = cx.background_executor().now();
            let before = view.model.shown();
            let outcome = view.model.announce(message, politeness, now);
            // `announce` may also show a waiting message or expire one before handling this one.
            if view.model.shown() != before {
                cx.notify();
            }
            view.rearm(cx);
            outcome
        })
    }

    /// The message `politeness`'s region shows now.
    pub fn current(&self, politeness: Politeness, cx: &App) -> Option<LiveMessage> {
        self.0.read(cx).model.current(politeness).cloned()
    }

    /// The regions' view. Place it once in the window's root element; it takes no space.
    pub fn view(&self) -> AnyView {
        self.0.clone().into()
    }
}

/// The toasts and alerts of an [`overlay::Overlays`] host speak through the announcer:
/// `Overlays::new(cx).with_announcer(announcer.clone(), cx)`.
impl overlay::Announcer for Announcer {
    fn announce(&self, message: &str, politeness: Politeness, cx: &mut App) {
        self.say(message, politeness, cx);
    }
}

pub(crate) struct LiveRegionsView {
    model: LiveRegions,
    timer: Option<Task<()>>,
    /// The deadline `timer` waits for.
    armed: Option<Instant>,
}

impl LiveRegionsView {
    /// Replaces the timer with one for the model's next deadline, or drops it when there is none.
    /// Keeps the timer when the deadline has not moved, so a flood of repeats spawns nothing.
    fn rearm(&mut self, cx: &mut Context<Self>) {
        let next = self.model.next_deadline();
        if next == self.armed && (next.is_none() || self.timer.is_some()) {
            return;
        }
        self.armed = next;
        self.timer = None;
        let Some(deadline) = next else {
            return;
        };
        let executor = cx.background_executor().clone();
        let delay = deadline.saturating_duration_since(executor.now());
        self.timer = Some(cx.spawn(async move |this, cx| {
            executor.timer(delay).await;
            this.update(cx, |view, cx| {
                view.timer = None;
                view.armed = None;
                let now = cx.background_executor().now();
                if view.model.advance(now) {
                    cx.notify();
                }
                view.rearm(cx);
            })
            .ok();
        }));
    }
}

/// What one region contributes to the tree: its role, its live setting and, when it shows a
/// message, the message's node and that node's key.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RegionNodes {
    pub(crate) role: accesskit::Role,
    pub(crate) live: accesskit::Live,
    pub(crate) message: Option<(u64, accesskit::Node)>,
}

impl RegionNodes {
    /// Writes the region's live setting to its node and adds its message node. The element's
    /// `a11y_synthetic_children` and the test recorder both call it.
    pub(crate) fn write(
        &self,
        parent: &mut accesskit::Node,
        mut push_child: impl FnMut(u64, accesskit::Node),
    ) {
        parent.set_live(self.live);
        if let Some((seq, node)) = &self.message {
            push_child(*seq, node.clone());
        }
    }
}

pub(crate) fn region_nodes(politeness: Politeness, message: Option<&LiveMessage>) -> RegionNodes {
    let (role, live) = match politeness {
        Politeness::Polite => (accesskit::Role::Status, accesskit::Live::Polite),
        Politeness::Assertive => (accesskit::Role::Alert, accesskit::Live::Assertive),
    };
    let message = message.map(|message| {
        let mut node = accesskit::Node::new(accesskit::Role::Label);
        // A label's accessible name is its value (AccessKit, AT-SPI).
        node.set_value(message.text.clone());
        (message.seq, node)
    });
    RegionNodes {
        role,
        live,
        message,
    }
}

fn region(id: &'static str, nodes: RegionNodes) -> impl IntoElement {
    div()
        .id(id)
        .role(nodes.role)
        .absolute()
        .size_0()
        .overflow_hidden()
        .a11y_synthetic_children(move |builder| {
            let mut children = Vec::new();
            nodes.write(builder.parent_node(), |key, node| {
                children.push((key, node));
            });
            for (key, node) in children {
                let id = builder.synthetic_node_id(key);
                builder.push_child(id, node);
            }
        })
}

impl Render for LiveRegionsView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let polite = region_nodes(Politeness::Polite, self.model.current(Politeness::Polite));
        let assertive = region_nodes(
            Politeness::Assertive,
            self.model.current(Politeness::Assertive),
        );
        #[cfg(any(test, feature = "test-support"))]
        super::snapshot::record_regions(&polite, &assertive, _cx);
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_0()
            .child(region(POLITE_REGION_ID, polite))
            .child(region(ASSERTIVE_REGION_ID, assertive))
    }
}
