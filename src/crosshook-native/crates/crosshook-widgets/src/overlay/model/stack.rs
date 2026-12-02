//! [`OverlayStack`]: the pure model of the open modals, dialogs, popovers and menus.
//!
//! Invariants, kept by every operation:
//!
//! - **Order.** Entries are ordered bottom to top, which is also the draw order; the last entry
//!   is the topmost overlay.
//! - **Layers.** An entry's `layer` is its position in the stack plus one (the first entry is
//!   layer 1). Closing entries only removes from the top, so a layer never changes while an
//!   entry is open.
//! - **Ids.** [`OverlayId`]s come from one monotonic counter shared by every kind, and an id is
//!   never reused, even after its overlay closed. A stale id therefore never matches a newer
//!   overlay.
//! - **Top-only dismissal.** [`OverlayStack::dismiss_top`] looks at the topmost entry alone. When
//!   its policy forbids the reason the call is inert: it closes nothing, and the entries below
//!   are never consulted.
//! - **Cascade.** Closing an entry closes everything above it, returned top first. A caller
//!   restores focus by applying the [`Closed`] list in order.
//! - **Bounded.** At most [`MAX_DEPTH`] entries are open; a push beyond that is refused.
//! - **No panics.** Closing an unknown or already closed id, or dismissing an empty stack,
//!   returns nothing.

/// The deepest the stack goes. A push at this depth is refused rather than growing without
/// bound.
pub const MAX_DEPTH: usize = 8;

/// The identity of one open overlay. Modals, dialogs, popovers and menus share one counter, and
/// an id is never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct OverlayId(u64);

impl OverlayId {
    /// The raw counter value, for building a dotted focus id (`overlay.<n>.<suffix>`).
    pub fn get(self) -> u64 {
        self.0
    }
}

/// The id of an overlay opened as a modal. The same type as [`OverlayId`].
pub type ModalId = OverlayId;

/// What an overlay is, which decides how it stacks and what opening another one closes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayKind {
    /// A modal surface: a dialog, a confirm or an alert. It traps focus.
    Modal,
    /// A popover anchored to an element.
    Popover,
    /// A menu anchored to an element, or a context menu.
    Menu,
}

/// The accessibility role of a modal surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogRole {
    /// A plain dialog.
    Dialog,
    /// An alert dialog: a dialog that interrupts and demands an answer.
    AlertDialog,
}

/// Why an overlay closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DismissReason {
    /// The Escape key.
    Escape,
    /// The gamepad's B button.
    Back,
    /// A click outside the overlay.
    OutsideClick,
    /// The Cancel button of a confirmation dialog.
    Cancel,
    /// Code closed it, or a lower overlay closed and took this one with it. Always honoured.
    Programmatic,
    /// A button or item inside the overlay was activated. Always honoured.
    Action,
}

impl DismissReason {
    /// Whether the user asked for it: Escape, the gamepad's B or an outside click. The other
    /// reasons come from code or from a control inside the overlay.
    pub fn is_user_dismissal(self) -> bool {
        // Exhaustive on purpose: a new reason must be classified here, not silently honoured
        // by every policy.
        match self {
            Self::Escape | Self::Back | Self::OutsideClick => true,
            Self::Cancel | Self::Programmatic | Self::Action => false,
        }
    }
}

/// Which user dismissals an overlay honours. [`DismissReason::Programmatic`] and
/// [`DismissReason::Action`] are not user dismissals and always close.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DismissPolicy {
    /// Escape and the gamepad's B button close it.
    pub escape: bool,
    /// A click outside closes it.
    pub outside_click: bool,
}

impl DismissPolicy {
    /// Closes on Escape, Back or an outside click.
    pub const MODAL: Self = Self {
        escape: true,
        outside_click: true,
    };

    /// A confirm or alert dialog: closes on Escape only, so a stray click outside never answers
    /// it.
    pub const DIALOG: Self = Self {
        escape: true,
        outside_click: false,
    };

    /// Whether this policy honours `reason`.
    pub fn allows(self, reason: DismissReason) -> bool {
        if !reason.is_user_dismissal() {
            return true;
        }
        if reason == DismissReason::OutsideClick {
            self.outside_click
        } else {
            self.escape
        }
    }
}

/// One open overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverlayEntry {
    /// Its identity.
    pub id: OverlayId,
    /// What it is.
    pub kind: OverlayKind,
    /// Its position in the stack plus one: the first open overlay is layer 1.
    pub layer: u32,
    /// The dismissals it honours.
    pub dismiss: DismissPolicy,
}

/// An overlay that closed, and why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Closed {
    /// The overlay that closed.
    pub id: OverlayId,
    /// Why it closed.
    pub reason: DismissReason,
}

/// The stack of open overlays, bottom to top.
#[derive(Debug, Clone, Default)]
pub struct OverlayStack {
    next: u64,
    entries: Vec<OverlayEntry>,
}

impl OverlayStack {
    /// An empty stack.
    pub fn new() -> Self {
        Self::default()
    }

    /// Opens an overlay on top. Returns `None`, changing nothing, when [`MAX_DEPTH`] overlays are
    /// already open.
    pub fn push(&mut self, kind: OverlayKind, dismiss: DismissPolicy) -> Option<OverlayEntry> {
        if self.entries.len() >= MAX_DEPTH {
            return None;
        }
        self.next += 1;
        let entry = OverlayEntry {
            id: OverlayId(self.next),
            kind,
            // MAX_DEPTH is far below `u32::MAX`, so the cast is lossless.
            layer: self.entries.len() as u32 + 1,
            dismiss,
        };
        self.entries.push(entry);
        Some(entry)
    }

    /// The topmost overlay.
    pub fn top(&self) -> Option<&OverlayEntry> {
        self.entries.last()
    }

    /// The open overlays, bottom to top (draw order).
    pub fn iter(&self) -> impl Iterator<Item = &OverlayEntry> {
        self.entries.iter()
    }

    /// How many overlays are open.
    pub fn depth(&self) -> usize {
        self.entries.len()
    }

    /// Whether `id` is open.
    pub fn contains(&self, id: OverlayId) -> bool {
        self.entries.iter().any(|entry| entry.id == id)
    }

    /// Closes the topmost overlay for `reason`, when its policy honours it. Returns `None`, with
    /// nothing closed, for an empty stack or a policy that forbids the reason; the overlays below
    /// are never consulted.
    pub fn dismiss_top(&mut self, reason: DismissReason) -> Option<Closed> {
        let top = self.entries.last()?;
        if !top.dismiss.allows(reason) {
            return None;
        }
        let id = top.id;
        self.entries.pop();
        Some(Closed { id, reason })
    }

    /// Closes `id` with `reason` and everything above it with
    /// [`DismissReason::Programmatic`], top first. Returns nothing for an unknown id.
    pub fn close(&mut self, id: OverlayId, reason: DismissReason) -> Vec<Closed> {
        let Some(at) = self.entries.iter().position(|entry| entry.id == id) else {
            return Vec::new();
        };
        self.entries
            .drain(at..)
            .rev()
            .map(|entry| Closed {
                id: entry.id,
                reason: if entry.id == id {
                    reason
                } else {
                    DismissReason::Programmatic
                },
            })
            .collect()
    }

    /// Closes the run of overlays on top of the stack whose kind is in `kinds`, top first, each
    /// with [`DismissReason::Programmatic`]. It stops at the first overlay of another kind, so
    /// opening a menu closes the menus and popovers above the base surface and leaves the surface
    /// open.
    pub fn close_kind_above(&mut self, kinds: &[OverlayKind]) -> Vec<Closed> {
        let keep = self
            .entries
            .iter()
            .rposition(|entry| !kinds.contains(&entry.kind))
            .map_or(0, |at| at + 1);
        self.entries
            .drain(keep..)
            .rev()
            .map(|entry| Closed {
                id: entry.id,
                reason: DismissReason::Programmatic,
            })
            .collect()
    }
}
