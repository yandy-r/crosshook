//! The modal view: a full-window backdrop and a centred surface.
//!
//! The host draws one of these per open modal inside `deferred(..)`. The backdrop blocks the
//! mouse for everything below it and reports a press to the host, which decides from the modal's
//! [`DismissPolicy`] whether that closes it. The surface carries the dialog role and name, stops
//! presses from reaching the backdrop, and enters with [`motion::enter`] when motion is allowed.

use std::borrow::Cow;
use std::rc::Rc;

use gpui::{
    div, prelude::FluentBuilder as _, relative, AnyElement, App, Hsla, InteractiveElement as _,
    IntoElement, ParentElement as _, Rgba, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window,
};

use crate::a11y::state::{with_flags, NodeFlags};
use crate::focus::{A11y, FocusId, FocusLayer, Focusable, ModalSection, Zone};
use crate::overlay::model::{DialogRole, DismissPolicy, DismissReason, OverlayId};
use crate::overlay::motion;
use crate::overlay::positioned::room;
use crate::text::sanitize;
use crate::theme::styles::{surface, SurfaceKind};
use crate::theme::{LengthToken, Theme};

/// The scrim behind a modal: `rgba(3, 8, 20, 0.84)`, Classic's modal backdrop.
pub const BACKDROP: Rgba = Rgba {
    r: 3.0 / 255.0,
    g: 8.0 / 255.0,
    b: 20.0 / 255.0,
    a: 214.0 / 255.0,
};

/// How far, in logical pixels, the surface rises while it enters.
const ENTER_RISE: f32 = 8.0;

/// The widest a modal gets, as a share of the window.
const MAX_WIDTH_SHARE: f32 = 0.92;

/// Debug selector of the topmost modal's surface: headless tests read its drawn bounds.
pub const MODAL_SURFACE: &str = "overlay.modal";

/// Runs when an overlay closes, with its id and the reason.
pub type DismissFn = Rc<dyn Fn(OverlayId, DismissReason, &mut Window, &mut App)>;

/// Takes a dismissal request with its reason: a modal's [`ModalSpec::on_dismiss_request`] hook
/// (the owner handles the request), and the callback a rendered surface uses to ask the host to
/// dismiss its own overlay.
pub type DismissRequestFn = Rc<dyn Fn(DismissReason, &mut Window, &mut App)>;

/// Builds the content of a modal. It runs inside the root view's `render` on every frame, so the
/// controls it builds register with the [`FocusLayer`] of that frame.
pub type ContentFn = Rc<dyn Fn(&ModalCx, &mut FocusLayer, &mut Window, &mut App) -> AnyElement>;

/// What a modal is, independent of what it shows.
#[derive(Clone)]
pub struct ModalSpec {
    /// The accessible name of the dialog.
    pub label: SharedString,
    /// Whether it is a plain dialog or an alert dialog.
    pub role: DialogRole,
    /// The user dismissals it honours.
    pub dismiss: DismissPolicy,
    /// An explicit width in logical pixels; the theme's modal width when `None`.
    pub width: Option<f32>,
    /// The suffix of the focus id (`overlay.<id>.<suffix>`) the modal opens focused on; the first
    /// control when `None`.
    pub initial_focus: Option<Cow<'static, str>>,
    /// The modal's sections in LB/RB cycling order; empty (the default) keeps zone cycling
    /// inert while the modal is open. Tag controls with
    /// [`FocusLayer::with_modal_section`](crate::focus::FocusLayer::with_modal_section) or
    /// [`ModalCx::focusable_in`].
    pub sections: Vec<ModalSection>,
    /// Runs once when the modal closes, whatever the reason.
    pub on_dismiss: Option<DismissFn>,
    /// The accessible description, read after the name (a dialog's body).
    pub description: Option<SharedString>,
    /// Takes a user dismissal the policy honours instead of closing the modal.
    pub on_dismiss_request: Option<DismissRequestFn>,
}

/// The accessible name of a modal or popover whose label has nothing printable.
pub const DEFAULT_MODAL_LABEL: &str = "Dialog";

/// The longest accessible description kept, in characters.
const MAX_MODAL_DESCRIPTION_CHARS: usize = 600;

fn modal_label(raw: &str) -> SharedString {
    sanitize(raw, crate::overlay::MAX_TITLE_CHARS, DEFAULT_MODAL_LABEL).into()
}

impl ModalSpec {
    /// The spec with its label flattened again; the field is public, so it may have been set
    /// directly.
    /// Sets the accessible description, flattened to one line; dropped when nothing printable is
    /// left.
    pub fn description(mut self, text: &str) -> Self {
        let flat = crate::text::one_line(text, MAX_MODAL_DESCRIPTION_CHARS);
        self.description = (!flat.is_empty()).then(|| flat.into());
        self
    }

    pub(crate) fn sanitized(mut self) -> Self {
        self.label = modal_label(&self.label);
        if let Some(text) = self.description.take() {
            self = self.description(&text);
        }
        self
    }

    /// A plain dialog named `label` that closes on Escape and on an outside click. The label is
    /// flattened to one line, and [`DEFAULT_MODAL_LABEL`] stands in when nothing printable is
    /// left.
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: modal_label(&label.into()),
            role: DialogRole::Dialog,
            dismiss: DismissPolicy::MODAL,
            width: None,
            initial_focus: None,
            sections: Vec::new(),
            on_dismiss: None,
            description: None,
            on_dismiss_request: None,
        }
    }

    pub fn role(mut self, role: DialogRole) -> Self {
        self.role = role;
        self
    }

    pub fn dismiss(mut self, dismiss: DismissPolicy) -> Self {
        self.dismiss = dismiss;
        self
    }

    /// An explicit width in logical pixels, scaled with the UI.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// Opens the modal focused on the control built with this suffix (see [`ModalCx::focusable`]).
    pub fn initial_focus(mut self, suffix: impl Into<Cow<'static, str>>) -> Self {
        self.initial_focus = Some(suffix.into());
        self
    }

    /// Declares the modal's sections in LB/RB cycling order (the wizard's header, body,
    /// footer). Without this, zone cycling does nothing while the modal is open.
    pub fn sections(mut self, sections: impl IntoIterator<Item = impl Into<ModalSection>>) -> Self {
        self.sections = sections.into_iter().map(Into::into).collect();
        self
    }

    pub fn on_dismiss(
        mut self,
        f: impl Fn(OverlayId, DismissReason, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_dismiss = Some(Rc::new(f));
        self
    }

    /// Lets the owner take a user dismissal itself: when Escape, the gamepad's B or an outside
    /// click would close this modal (its [`DismissPolicy`] honours the reason), `f` runs with the
    /// reason instead and the modal stays open. The owner then closes it ([`Overlays::close`]) or
    /// changes its content, for example to ask before discarding unsaved work.
    ///
    /// `f` is stored in the host for as long as the modal is open, so it must not capture a strong
    /// `Entity` of the view that owns the [`Overlays`] (an `Rc` cycle); capture a `WeakEntity`.
    ///
    /// `f` runs deferred, after the host has updated, so it may update the root view and call
    /// the [`Overlays`] API. While a call for a modal is queued and has not run, further Escape or
    /// Back for that modal do not queue another, and a queued call is skipped when its modal is
    /// no longer open by then. [`DismissReason::Programmatic`], [`DismissReason::Action`] and
    /// [`DismissReason::Cancel`] are not user dismissals and still close the modal, so `on_dismiss`
    /// runs as before for those. A reason the policy does not honour is swallowed without calling
    /// `f`, and modals opened without a hook behave as before. Only modals consult the hook; a
    /// popover opened with the same spec ignores it.
    ///
    /// [`Overlays::close`]: crate::overlay::Overlays::close
    pub fn on_dismiss_request(
        mut self,
        f: impl Fn(DismissReason, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_dismiss_request = Some(Rc::new(f));
        self
    }
}

/// The identity of one open modal, handed to its content so controls get stable ids and the
/// modal's focus layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModalCx {
    /// The modal's focus layer (its position in the overlay stack plus one).
    pub layer: u32,
    /// The modal's identity.
    pub id: OverlayId,
}

impl ModalCx {
    /// The focus id of the control named `suffix` in this modal: `overlay.<id>.<suffix>`.
    pub fn focus_id(&self, suffix: &str) -> FocusId {
        FocusId::new(format!("overlay.{}.{}", self.id.get(), suffix))
    }

    /// A focus target inside this modal: in [`Zone::Overlay`], on this modal's layer, with the id
    /// from [`ModalCx::focus_id`].
    pub fn focusable(&self, suffix: &str, a11y: A11y, child: impl IntoElement) -> Focusable {
        Focusable::new(self.focus_id(suffix), Zone::Overlay, a11y, child).layer(self.layer)
    }

    /// A focus target in modal section `section` (see [`ModalSpec::sections`]).
    pub fn focusable_in(
        &self,
        section: impl Into<ModalSection>,
        suffix: &str,
        a11y: A11y,
        child: impl IntoElement,
    ) -> Focusable {
        self.focusable(suffix, a11y, child).section(section)
    }
}

/// The accessibility role of a modal surface.
fn dialog_role(role: DialogRole) -> Role {
    match role {
        DialogRole::Dialog => Role::Dialog,
        DialogRole::AlertDialog => Role::AlertDialog,
    }
}

/// Draws one modal: a full-window backdrop and a centred surface holding `content`.
///
/// `on_backdrop` runs on a press on the backdrop; the host checks the modal's policy and closes it
/// or does nothing. A press inside the surface never reaches it.
/// `over_backdrop` may draw the toast region between the backdrop and the dialog surface.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_modal(
    ids: &ModalCx,
    spec: &ModalSpec,
    content: &ContentFn,
    on_backdrop: Rc<dyn Fn(&mut Window, &mut App)>,
    over_backdrop: Option<AnyElement>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (style, width, animation, rise) = {
        let theme = Theme::global(cx);
        let width = spec.width.map_or_else(
            || theme.length(LengthToken::ModalWidth),
            |w| theme.scaled(w),
        );
        (
            surface(theme, SurfaceKind::Modal),
            width,
            motion::enter(theme, cx),
            theme.scaled(ENTER_RISE),
        )
    };

    let body = content(ids, focus, window, cx);
    let room = room(window);

    let backdrop = div()
        .id(("overlay-backdrop", ids.id.get()))
        .absolute()
        .inset_0()
        .occlude()
        .bg(Hsla::from(BACKDROP))
        .on_any_mouse_down(move |_, window, cx| {
            cx.stop_propagation();
            on_backdrop(window, cx);
        });

    let dialog = style
        .apply(div())
        .id(("overlay-modal", ids.id.get()))
        .debug_selector(|| MODAL_SURFACE.to_owned())
        .role(dialog_role(spec.role))
        .aria_label(spec.label.clone())
        .when_some(spec.description.clone(), |dialog, text| {
            dialog.aria_description(text)
        })
        .w(width)
        .max_w(relative(MAX_WIDTH_SHARE))
        // Never taller than the window: long content scrolls, so its buttons stay reachable.
        .max_h(room.height)
        .overflow_y_scroll()
        .occlude()
        .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
        .child(body);
    // A screen reader keeps its virtual cursor inside a modal dialog (M1-51).
    let modal = NodeFlags {
        modal: true,
        disabled: false,
    };
    let dialog = with_flags(dialog, modal);
    #[cfg(any(test, feature = "test-support"))]
    crate::a11y::snapshot::record(&ids.focus_id("dialog"), &dialog, modal, false, cx);

    let dialog = motion::enter_surface(
        dialog,
        ("overlay-modal-enter", ids.id.get()),
        animation,
        rise,
    );

    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .child(backdrop)
        .children(over_backdrop)
        .child(dialog)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use gpui::{Hsla, Role};

    use super::{dialog_role, ModalCx, BACKDROP};
    use crate::overlay::model::{DialogRole, DismissPolicy, OverlayStack};

    #[test]
    fn a_dialog_role_maps_to_the_matching_gpui_role() {
        assert_eq!(dialog_role(DialogRole::Dialog), Role::Dialog);
        assert_eq!(dialog_role(DialogRole::AlertDialog), Role::AlertDialog);
    }

    #[test]
    fn the_backdrop_is_classics_scrim() {
        assert_eq!(BACKDROP, gpui::rgba(0x030814d6));
        let hsla = Hsla::from(BACKDROP);
        assert!((hsla.a - 0.84).abs() < 0.005, "alpha is about 0.84");
    }

    #[test]
    fn focus_ids_are_dotted_with_the_overlay_id() {
        let mut stack = OverlayStack::default();
        let entry = stack
            .push(
                crate::overlay::model::OverlayKind::Modal,
                DismissPolicy::MODAL,
            )
            .expect("the stack has room");
        let ids = ModalCx {
            layer: entry.layer,
            id: entry.id,
        };
        assert_eq!(
            ids.focus_id("ok").as_str(),
            format!("overlay.{}.ok", entry.id.get())
        );
    }
}
