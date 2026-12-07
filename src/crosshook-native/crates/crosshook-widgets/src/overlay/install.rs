//! Wiring the host into the root view: [`Overlays::attach`], [`Overlays::install`] and
//! [`Overlays::render`].
//!
//! - `attach` observes the host from the root view and applies its queued effects to the root's
//!   [`FocusLayer`] in order, so the focus layer's modal depth follows the overlay stack.
//! - `install` adds the overlay key context and the Escape and Back handlers to the root element.
//! - `render` draws the open overlays, the toast region and the tooltip, each in a `deferred`
//!   layer at its band's priority (see the module docs of [`crate::overlay`]).

use std::rc::Rc;

use gpui::{
    deferred, div, AnyElement, App, Context, Div, InteractiveElement as _, IntoElement as _,
    KeyDownEvent, ParentElement as _, Styled as _, Window,
};

use super::host::{Effect, Layer, LayerContent, Overlays, Snapshot};
use super::keys::{DismissOverlay, DismissOverlayBack};
use super::model::{DismissReason, OverlayId};
use super::view::menu::{render_menu, render_popover, SelectFn};
use super::view::modal::{render_modal, DismissRequestFn, ModalCx};
use super::view::toast::{render_toasts, ToastCallbacks};
use super::view::tooltip::render_tooltip;
use crate::focus::{FocusLayer, ModalZone};
use crate::theme::Theme;

/// The paint priority of the toast region when there is no modal, above menus and popovers.
const TOAST_PRIORITY: usize = 900;

/// The paint priority of the tooltip: above everything.
const TOOLTIP_PRIORITY: usize = 1000;

impl Overlays {
    /// Keeps the focus layer of the root view `V` in lockstep with the overlay stack.
    ///
    /// It also records these overlays as the window's, for [`Overlays::for_window`].
    ///
    /// Call it once, when the root view is built. From then on every open applies
    /// [`FocusLayer::open_modal_with`] and every closed overlay applies
    /// [`FocusLayer::close_modal`], in order and top first, and the root repaints. A debug build asserts that the layer's modal
    /// depth equals the number of overlays after each step. Callbacks that need a window
    /// (`on_dismiss`, `confirm_then`, a menu's `on_select`) are deferred to the end of the effect
    /// cycle, in order, so they run after the focus step of their overlay and may update the root
    /// view.
    pub fn attach<V: 'static>(
        &self,
        window: &mut Window,
        cx: &mut Context<V>,
        focus: fn(&mut V) -> &mut FocusLayer,
    ) {
        self.record_window(window, cx);
        let subscription = cx.observe_in(&self.0, window, move |view, host, window, cx| {
            let (effects, mut applied) = host.update(cx, |host, _| host.take_effects());
            for effect in effects {
                match effect {
                    Effect::Open {
                        layer,
                        initial,
                        sections,
                    } => {
                        focus(view).open_modal_with_sections(
                            ModalZone::Overlay,
                            layer,
                            initial,
                            &sections,
                            window,
                            cx,
                        );
                        applied += 1;
                    }
                    Effect::Close { outside_click } => {
                        if outside_click {
                            focus(view).close_modal_after_press(window, cx);
                        } else {
                            focus(view).close_modal(window, cx);
                        }
                        applied = applied.saturating_sub(1);
                    }
                    Effect::Run(run) => {
                        // Deferred: this closure runs while the root view is leased, so a
                        // callback that updates the root would panic if it ran here.
                        window.defer(cx, run);
                        continue;
                    }
                }
                debug_assert_eq!(
                    focus(view).zones().modal_depth(),
                    applied,
                    "the focus layer and the overlay stack are out of step; open modals through Overlays",
                );
            }
            host.update(cx, |host, _| host.set_applied_depth(applied));
            cx.notify();
        });
        // Any keystroke hides the tooltip, also one gpui resolves to an action (which skips the
        // root's raw key-down listener). Weak, so the hook stored in the host is no cycle.
        let overlays = self.downgrade();
        let keystrokes = cx.observe_keystrokes(move |_, _, _, cx| {
            if let Some(overlays) = overlays.upgrade() {
                overlays.hide_tooltip(cx);
            }
        });
        self.0.update(cx, |host, _| {
            host.keep(subscription);
            host.keep(keystrokes);
        });
    }

    /// Adds the overlay handlers to the root element.
    ///
    /// Escape (`DismissOverlay`) closes the topmost overlay, and the gamepad's B
    /// (`DismissOverlayBack`) does the same as a back dismissal. With no overlay open both
    /// propagate, so an outer handler (history back) still sees them. The handlers sit on the root,
    /// so they work in the frame right after an open, while focus is parked on the root. Any key
    /// or press also hides the tooltip.
    ///
    /// Install [`FocusLayer::install`] on the same element to supply the shared key context.
    pub fn install(&self, root: Div, _cx: &App) -> Div {
        let escape = self.clone();
        let back = self.clone();
        let typing = self.clone();
        let pressing = self.clone();
        root.on_action(move |_: &DismissOverlay, _: &mut Window, cx: &mut App| {
            escape.dismiss_from_key(DismissReason::Escape, cx);
        })
        .on_action(
            move |_: &DismissOverlayBack, _: &mut Window, cx: &mut App| {
                back.dismiss_from_key(DismissReason::Back, cx);
            },
        )
        .on_key_down(move |_: &KeyDownEvent, _: &mut Window, cx: &mut App| {
            typing.hide_tooltip(cx);
        })
        .capture_any_mouse_down(move |_, _: &mut Window, cx: &mut App| {
            pressing.hide_tooltip(cx);
        })
    }

    /// Escape or Back: closes the topmost overlay, or propagates when none is open. An open
    /// overlay that does not honour the key still consumes it, so it never leaks to history back.
    fn dismiss_from_key(&self, reason: DismissReason, cx: &mut App) {
        self.hide_tooltip(cx);
        if self.depth(cx) == 0 {
            cx.propagate();
        } else {
            self.dismiss_top(reason, cx);
        }
    }

    /// The overlays to draw this frame, or `None` when nothing is open, showing or toasting.
    ///
    /// Call it from the root view's `render`, after the base UI is built, and add the result as
    /// the last child of the root (an open select's list relies on it; see `host/owners.rs`). It runs the content builders of the open overlays with `focus`
    /// (so their controls register for this frame), syncs the toast pause and the keyboard
    /// tooltip with the focused control, and layers everything with `deferred`.
    pub fn render(
        &self,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        // Only a control that really holds window focus counts: focus that left for a control
        // the layer does not track must release a toast's pause.
        let focused = focus
            .zones()
            .focused()
            .cloned()
            .filter(|id| focus.handle(id, cx).is_focused(window));
        let nav_moved = focus.nav_moved();
        let controller_mode = Theme::global(cx).options().controller_mode;
        let Snapshot {
            layers,
            toasts,
            tooltip,
        } = self.0.update(cx, |host, cx| {
            host.begin_frame(focused.as_ref(), nav_moved, controller_mode, cx)
        });
        if layers.is_empty() && toasts.is_empty() && tooltip.is_none() {
            return None;
        }

        let top = layers.len().saturating_sub(1);
        let top_modal = layers
            .iter()
            .rposition(|layer| matches!(layer.content, LayerContent::Modal { .. }));
        let mut toast_region = render_toasts(
            &toasts,
            &self.toast_callbacks(),
            top_modal.is_some(),
            focus,
            window,
            cx,
        );
        let mut children = Vec::with_capacity(layers.len() + 2);
        for (index, layer) in layers.iter().enumerate() {
            let over_backdrop = if top_modal == Some(index) {
                toast_region.take()
            } else {
                None
            };
            let element = self.render_layer(layer, index == top, over_backdrop, focus, window, cx);
            children.push(
                deferred(element)
                    .with_priority(1 + index)
                    .into_any_element(),
            );
            // Not deferred: it only reads a mark set while the frame was built.
            children.push(self.owner_probe(layer.entry.id));
        }
        if let Some(region) = toast_region {
            children.push(
                deferred(region)
                    .with_priority(TOAST_PRIORITY)
                    .into_any_element(),
            );
        }
        if let Some(anchor) = tooltip {
            let bubble = render_tooltip(anchor.rect, &anchor.text, anchor.placement, cx);
            children.push(
                deferred(bubble)
                    .with_priority(TOOLTIP_PRIORITY)
                    .into_any_element(),
            );
        }
        // Absolute, so it takes no room among the root's flex children; every layer inside is
        // absolute too, so none of them shifts the base UI.
        Some(
            div()
                .absolute()
                .inset_0()
                .children(children)
                .into_any_element(),
        )
    }

    fn render_layer(
        &self,
        layer: &Layer,
        is_top: bool,
        over_backdrop: Option<AnyElement>,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let id = layer.entry.id;
        let ids = ModalCx {
            layer: layer.entry.layer,
            id,
        };
        match &layer.content {
            LayerContent::Modal { spec, content } => {
                let overlays = self.clone();
                // Only the modal that was on top when drawn reacts: a menu above it closes in the
                // capture phase of the same press, which would otherwise make this one the top.
                let on_backdrop: Rc<dyn Fn(&mut Window, &mut App)> =
                    Rc::new(move |_: &mut Window, cx: &mut App| {
                        if !is_top {
                            return;
                        }
                        overlays.0.update(cx, |host, cx| {
                            host.dismiss_if_top(id, DismissReason::OutsideClick, cx)
                        });
                    });
                render_modal(
                    &ids,
                    spec,
                    content,
                    on_backdrop,
                    over_backdrop,
                    focus,
                    window,
                    cx,
                )
            }
            LayerContent::Popover {
                label,
                description,
                anchor,
                placement,
                content,
            } => render_popover(
                &ids,
                label.clone(),
                description.clone(),
                *anchor,
                *placement,
                content,
                self.close_fn(id),
                is_top,
                focus,
                window,
                cx,
            ),
            LayerContent::Menu {
                anchor,
                label,
                view,
            } => render_menu(
                &ids,
                *anchor,
                label.clone(),
                view,
                self.select_fn(id),
                self.close_fn(id),
                is_top,
                focus,
                window,
                cx,
            ),
        }
    }

    /// The callback a menu or popover reports its closing through: a user dismissal closes it only
    /// when its policy honours the reason.
    fn close_fn(&self, id: OverlayId) -> DismissRequestFn {
        let overlays = self.clone();
        Rc::new(move |reason: DismissReason, _: &mut Window, cx: &mut App| {
            overlays.0.update(cx, |host, cx| {
                host.dismiss_if_top(id, reason, cx);
            });
        })
    }

    /// The callback a menu reports a chosen item through. The host keeps the choice and runs the
    /// consumer's handler once the menu has closed.
    fn select_fn(&self, id: OverlayId) -> SelectFn {
        let overlays = self.clone();
        Rc::new(move |item: &str, _: &mut Window, cx: &mut App| {
            overlays.0.update(cx, |host, cx| host.choose(id, item, cx));
        })
    }

    fn toast_callbacks(&self) -> ToastCallbacks {
        let dismiss = self.clone();
        let action = self.clone();
        let hover = self.clone();
        ToastCallbacks {
            on_dismiss: Rc::new(move |id, _: &mut Window, cx: &mut App| {
                dismiss.dismiss_toast(id, cx);
            }),
            on_action: Rc::new(
                move |id, action_id: &str, window: &mut Window, cx: &mut App| {
                    action.run_toast_action(id, action_id, window, cx);
                },
            ),
            on_hover: Rc::new(move |id, hovered, _: &mut Window, cx: &mut App| {
                hover.set_toast_hover(id, hovered, cx);
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::focus::KEY_CONTEXT;
    use crate::overlay::keys::OVERLAY_CONTEXT;

    #[test]
    fn navigation_and_dismissal_share_the_root_key_context() {
        assert_eq!(KEY_CONTEXT, OVERLAY_CONTEXT);
    }
}
