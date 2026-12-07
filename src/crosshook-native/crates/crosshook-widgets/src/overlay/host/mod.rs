//! The overlay host: the state behind [`Overlays`], the handle consumers hold.
//!
//! [`OverlayHost`] is one gpui entity per window. It owns the pure models ([`OverlayStack`],
//! [`ToastQueue`], [`TooltipModel`]), the content builders and [`Resolver`]s of the open overlays,
//! the toast and tooltip timers, and the queue of [`Effect`]s that keep the focus layer in
//! lockstep. Every public operation changes the models, queues effects and notifies the entity;
//! [`Overlays::attach`] observes it from the root view, drains the queue in order and applies
//! each effect to the root's [`crate::focus::FocusLayer`] (see `install.rs`).
//!
//! # Lockstep
//!
//! Each push queues [`Effect::Open`] and each closed entry queues [`Effect::Close`], top first, so
//! the focus layer's modal depth always equals the stack depth once the queue is drained. Callbacks
//! that need a `Window` (`on_dismiss`, `confirm_then`, a menu's `on_select`) are queued as
//! [`Effect::Run`] right after the `Close` of their entry, so they run after focus is restored and
//! may open the next overlay without being closed by the cascade.
//!
//! # Ownership
//!
//! Content builders are stored here and run by the root view's `render` with `&mut FocusLayer`.
//! A closure stored here must never hold a strong `Entity` of the host (a cycle), so the ones
//! built for stored content hold a `WeakEntity`; closures built per frame for the views may hold
//! the strong handle. Dropping the host drops every [`Resolver`], which resolves its confirmation
//! `false`.

mod api;
mod entries;
mod notifications;
mod owners;
mod window;

#[cfg(test)]
mod tests;

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;

use gpui::{App, Context, SharedString, Subscription, Task, Window};

use super::announcer::{Announcer, Politeness, SilentAnnouncer};
use super::confirmation::{DialogOutcome, Resolver};
use super::model::toasts::{ToastEntry, ToastQueue};
use super::model::{
    OverlayEntry, OverlayId, OverlayKind, OverlayStack, ToastCloseReason, ToastId, TooltipModel,
};
use super::placement::{AnchorTarget, Placement};
use super::view::menu::SelectFn;
use super::view::menu_item::MenuView;
use super::view::modal::{ContentFn, DismissFn, ModalSpec};
use crate::focus::geometry::Rect;
use crate::focus::FocusId;

pub use api::{Overlays, WeakOverlays};

type ThenFn = Box<dyn FnOnce(DialogOutcome, &mut Window, &mut App)>;

type ToastClosedFn = Rc<dyn Fn(ToastId, ToastCloseReason, &mut Window, &mut App)>;
type ToastActionFn = Box<dyn FnOnce(ToastId, &str, &mut Window, &mut App)>;

/// A tooltip target as its last prepaint registered it.
#[derive(Clone)]
pub(super) struct TooltipAnchor {
    pub(super) rect: Rect,
    pub(super) text: SharedString,
    pub(super) placement: Placement,
    /// The render counter when it last registered, to drop targets that are no longer drawn.
    frame: u64,
}

/// One step to apply, in order, when the root view observes the host.
pub(super) enum Effect {
    /// Open a focus scope for a pushed overlay, landing on `initial` when it is reachable.
    Open {
        layer: u32,
        initial: Option<FocusId>,
        sections: Vec<crate::focus::ModalSection>,
    },
    /// Close the topmost focus scope. It restores the focus it saved, unless `outside_click` is
    /// set and the press already focused a control that is reachable once the scope closes.
    Close { outside_click: bool },
    /// Run a callback that needs the window, after the effects before it were applied.
    Run(Box<dyn FnOnce(&mut Window, &mut App)>),
}

/// The pending answer of a confirm or alert.
struct Ask {
    /// Resolves the awaited [`crate::overlay::Confirmation`]; `None` for
    /// [`Overlays::confirm_then`].
    resolver: Option<Resolver>,
    /// Runs with the answer once the dialog has closed.
    then: Option<ThenFn>,
    /// What the dialog answered. `false` unless an armed Confirm or an OK was activated.
    answer: bool,
    arm_timer: Option<Task<()>>,
}

/// What one open overlay holds besides its stack entry.
enum EntryContent {
    Modal {
        spec: ModalSpec,
        content: ContentFn,
        ask: Option<Ask>,
    },
    Popover {
        spec: ModalSpec,
        anchor: AnchorTarget,
        placement: Placement,
        content: ContentFn,
    },
    Menu {
        anchor: AnchorTarget,
        label: SharedString,
        view: Rc<MenuView>,
        on_select: SelectFn,
        /// The item chosen; `on_select` runs with it once the menu has closed.
        chosen: Option<String>,
    },
}

/// What the root view draws for one open overlay.
pub(super) enum LayerContent {
    Modal {
        spec: ModalSpec,
        content: ContentFn,
    },
    Popover {
        /// The popover's accessible name, from its spec.
        label: SharedString,
        /// The popover's accessible description, from its spec.
        description: Option<SharedString>,
        anchor: AnchorTarget,
        placement: Placement,
        content: ContentFn,
    },
    Menu {
        anchor: AnchorTarget,
        label: SharedString,
        view: Rc<MenuView>,
    },
}

/// One open overlay, ready to draw.
pub(super) struct Layer {
    pub(super) entry: OverlayEntry,
    pub(super) content: LayerContent,
}

/// Everything the root view draws in one frame, copied out of the host so no borrow of the host
/// is held while the content builders run.
pub(super) struct Snapshot {
    pub(super) layers: Rc<[Layer]>,
    pub(super) toasts: Rc<Vec<ToastEntry>>,
    pub(super) tooltip: Option<TooltipAnchor>,
}

/// The state of one window's overlays. Consumers use [`Overlays`].
pub(crate) struct OverlayHost {
    stack: OverlayStack,
    entries: HashMap<OverlayId, EntryContent>,
    rendered_layers: OnceCell<Rc<[Layer]>>,
    toasts: ToastQueue,
    tooltip: TooltipModel,
    /// The tooltip targets drawn recently, registered during prepaint.
    anchors: HashMap<FocusId, TooltipAnchor>,
    /// A render counter that ages `anchors`.
    frame: u64,
    /// The focus target whose keyboard-triggered tooltip was last requested.
    keyboard_tooltip: Option<FocusId>,
    /// The toast that last held focus, so the pause only changes with it.
    toast_focus: Option<ToastId>,
    announcer: Rc<dyn Announcer>,
    toast_actions: HashMap<ToastId, ToastActionFn>,
    on_toast_closed: Option<ToastClosedFn>,
    on_menu_closed: Option<DismissFn>,
    effects: VecDeque<Effect>,
    /// The open overlays bound to an owner element, and whether the owner was drawn since the
    /// last check (see `owners.rs`).
    owners: HashMap<OverlayId, bool>,
    /// The modals with an `on_dismiss_request` call queued and not yet run, so a second Escape
    /// before it runs does not queue another.
    pending_dismiss_requests: HashSet<OverlayId>,
    /// The focus scopes the root view has applied: opens minus closes.
    applied_depth: usize,
    toast_timer: Option<Task<()>>,
    tooltip_timer: Option<Task<()>>,
    /// Keeps the root view's observation of this host alive.
    subscriptions: Vec<Subscription>,
}

impl OverlayHost {
    fn new() -> Self {
        Self {
            stack: OverlayStack::new(),
            entries: HashMap::new(),
            rendered_layers: OnceCell::new(),
            toasts: ToastQueue::default(),
            tooltip: TooltipModel::new(),
            anchors: HashMap::new(),
            frame: 0,
            keyboard_tooltip: None,
            toast_focus: None,
            announcer: Rc::new(SilentAnnouncer),
            toast_actions: HashMap::new(),
            on_toast_closed: None,
            on_menu_closed: None,
            effects: VecDeque::new(),
            owners: HashMap::new(),
            pending_dismiss_requests: HashSet::new(),
            applied_depth: 0,
            toast_timer: None,
            tooltip_timer: None,
            subscriptions: Vec::new(),
        }
    }

    /// Takes the queued effects and the number of focus scopes already applied.
    pub(super) fn take_effects(&mut self) -> (Vec<Effect>, usize) {
        (self.effects.drain(..).collect(), self.applied_depth)
    }

    /// Records how many focus scopes the root view has applied.
    pub(super) fn set_applied_depth(&mut self, depth: usize) {
        if self.effects.is_empty() {
            debug_assert_eq!(
                depth,
                self.stack.depth(),
                "drained overlays and focus scopes must agree"
            );
        }
        self.applied_depth = depth;
    }

    /// Keeps a subscription made for the host (the root view's observation, the keystroke hook)
    /// alive for as long as the host lives.
    pub(super) fn keep(&mut self, subscription: Subscription) {
        self.subscriptions.push(subscription);
    }

    /// Queues an announcement. It runs with the other effects, after the host update returns,
    /// so an announcer may read the overlays (through a handle) without a double lease.
    fn announce(&mut self, message: &str, politeness: Politeness) {
        let announcer = Rc::clone(&self.announcer);
        let message = message.to_owned();
        self.effects.push_back(Effect::Run(Box::new(move |_, cx| {
            announcer.announce(&message, politeness, cx);
        })));
    }

    fn menu_open(&self) -> bool {
        self.stack
            .iter()
            .any(|entry| entry.kind == OverlayKind::Menu)
    }

    /// Copies out what the root view draws this frame, after ageing the tooltip anchors and
    /// syncing the toast pause and the keyboard tooltip with `focused`.
    pub(super) fn begin_frame(
        &mut self,
        focused: Option<&FocusId>,
        nav_moved: bool,
        controller_mode: bool,
        cx: &mut Context<Self>,
    ) -> Snapshot {
        self.frame += 1;
        let frame = self.frame;
        self.anchors.retain(|_, anchor| anchor.frame + 1 >= frame);
        self.sync_toast_focus(focused, cx);
        let suppressed = controller_mode || self.menu_open();
        self.sync_keyboard_tooltip(focused, nav_moved, suppressed, cx);
        let anchor_gone = self
            .tooltip
            .shown()
            .is_some_and(|key| !self.anchors.contains_key(key));
        if suppressed || anchor_gone {
            self.hide_tooltip_now();
        }
        self.snapshot()
    }

    fn snapshot(&self) -> Snapshot {
        let layers = self.rendered_layers.get_or_init(|| {
            self.stack
                .iter()
                .filter_map(|entry| {
                    let content = match self.entries.get(&entry.id)? {
                        EntryContent::Modal { spec, content, .. } => LayerContent::Modal {
                            spec: spec.clone(),
                            content: Rc::clone(content),
                        },
                        EntryContent::Popover {
                            spec,
                            anchor,
                            placement,
                            content,
                        } => LayerContent::Popover {
                            label: spec.label.clone(),
                            description: spec.description.clone(),
                            anchor: *anchor,
                            placement: *placement,
                            content: Rc::clone(content),
                        },
                        EntryContent::Menu {
                            anchor,
                            label,
                            view,
                            ..
                        } => LayerContent::Menu {
                            anchor: *anchor,
                            label: label.clone(),
                            view: Rc::clone(view),
                        },
                    };
                    Some(Layer {
                        entry: *entry,
                        content,
                    })
                })
                .collect()
        });
        Snapshot {
            layers: layers.clone(),
            toasts: self.toasts.snapshot(),
            tooltip: self
                .tooltip
                .shown()
                .and_then(|key| self.anchors.get(key))
                .cloned(),
        }
    }
}
