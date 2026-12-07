//! Navigation aids (YAN-813): the "Skip to main content" link, the first Tab stop, and the
//! controller prompt legend shown in controller mode.
//!
//! - The skip link is a sidebar-zone link drawn as the root's first child, so it registers
//!   before every other control and is the first Tab stop (registration follows the element
//!   tree). The focusable itself is an empty zero-size element; while it is focused a pill
//!   painted above the regions shows it (Classic's `.crosshook-skip-link`). It is Tab-only
//!   (`Focusable::tab_only`): arrows, the D-pad, Home/End, F6 and the bumpers never land on it,
//!   and it is never a zone's remembered item. Activating it runs
//!   [`Shell::skip_to_content`].
//! - The legend lists what the controller does in the current context
//!   ([`prompt_legend`]): A/B only while a modal or overlay is open, Y only when the focused
//!   control has a context menu. It is drawn above the overlays, in a strip the body gives up,
//!   so it never covers page content. Runtime-only state, recomputed every frame.

use crosshook_view_model::navigation::prompts::{prompt_legend, PromptContext};
use crosshook_widgets::focus::{A11y, FocusId, Focusable, Role, Zone};
use crosshook_widgets::icons::PadLayout;
use crosshook_widgets::overlay::OpenContextMenu;
use crosshook_widgets::prompts;
use crosshook_widgets::theme::styles::{self, SurfaceKind, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, px, AnyElement, App, Div, FontWeight, InteractiveElement as _, MouseButton,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window,
};

use super::Shell;
use crate::shell::layout::Rect;

/// Focus id of the skip link.
pub const SKIP_LINK_ID: &str = "shell.skip-to-content";
/// The skip link's text and accessible name (Classic's wording).
pub const SKIP_LINK_LABEL: &str = "Skip to main content";
/// Height of the legend strip, in logical pixels.
pub const LEGEND_HEIGHT: f32 = 48.0;

/// The skip link's focusable, unbuilt: an empty link that only holds focus, its accessible name
/// and the activation. Draw it with [`skip_link_anchor`] as the root's first child, so it
/// registers (and tabs) before every other control; [`skip_link_pill`] shows it.
pub(super) fn skip_link(shell: &Shell) -> Focusable {
    let me = shell.me.clone();
    Focusable::new(
        SKIP_LINK_ID,
        Zone::Sidebar,
        A11y::new(Role::Link, SKIP_LINK_LABEL),
        div(),
    )
    .tab_only()
    .on_activate(move |window, cx| {
        me.update(cx, |shell, cx| shell.skip_to_content(window, cx))
            .ok();
    })
}

/// Holds the built skip link at the window's top-left corner at zero size: registered first,
/// never drawn, never hit by the pointer.
pub(super) fn skip_link_anchor(link: AnyElement) -> Div {
    div()
        .absolute()
        .left_0()
        .top_0()
        .size_0()
        .overflow_hidden()
        .child(link)
}

/// What the focused skip link looks like (Classic's `.crosshook-skip-link`): a pill at the
/// window's top-left corner, painted above the regions. Clicking it skips to content too.
pub(super) fn skip_link_pill(shell: &Shell, theme: &Theme) -> Div {
    let me = shell.me.clone();
    let skip = move |window: &mut Window, cx: &mut App| {
        me.update(cx, |shell, cx| shell.skip_to_content(window, cx))
            .ok();
    };
    let click = skip.clone();
    div()
        .absolute()
        .left(theme.scaled(12.0))
        .top(theme.scaled(12.0))
        .child(
            styles::surface(theme, SurfaceKind::Elevated)
                .apply(div().id("shell.skip-link-pill"))
                .role(gpui::Role::Link)
                .aria_label(SKIP_LINK_LABEL)
                .px(theme.spacing(16.0))
                .py(theme.spacing(8.0))
                .rounded(theme.scaled(999.0))
                .border_2()
                .border_color(theme.color(ColorToken::AccentStrong))
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, move |_, window, cx| skip(window, cx))
                .on_a11y_action(gpui::AccessibleAction::Click, move |_, window, cx| {
                    click(window, cx);
                })
                .child(
                    styles::text(theme, TextRole::Body)
                        .apply(div())
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(SKIP_LINK_LABEL),
                ),
        )
}

/// The legend strip at `rect` (window pixels): the legend centred on an elevated pill.
pub(super) fn legend_strip(
    theme: &Theme,
    layout: PadLayout,
    context: PromptContext,
    rect: Rect,
    cx: &App,
) -> Div {
    div()
        .absolute()
        .left(px(rect.x))
        .top(px(rect.y))
        .w(px(rect.w))
        .h(px(rect.h))
        .flex()
        .items_center()
        .justify_center()
        .child(
            styles::surface(theme, SurfaceKind::Elevated)
                .apply(div())
                .px(theme.spacing(16.0))
                .py(theme.spacing(4.0))
                .rounded(theme.scaled(999.0))
                .child(prompts::legend(theme, layout, &prompt_legend(context), cx)),
        )
}

/// Splits the legend strip off the bottom of `body`: the shrunk body and the strip.
pub(super) fn split_legend(body: Rect, scale: f32) -> (Rect, Rect) {
    let height = (LEGEND_HEIGHT * scale).min(body.h);
    let body_h = body.h - height;
    (
        Rect::new(body.x, body.y, body.w, body_h),
        Rect::new(body.x, body.y + body_h, body.w, height),
    )
}

impl Shell {
    /// Whether the current preference and input history enable controller layout.
    pub fn controller_mode(&self) -> bool {
        self.gamepad_on
    }

    /// After the frame that drew `context` is presented, redraws once if the focused control's
    /// context menu changed meanwhile (a route switch or a newly drawn control took focus).
    /// Bounded: the redraw draws the current value, and the check after it finds no change.
    pub(super) fn recheck_legend(&self, context: PromptContext, window: &Window) {
        let me = self.me.clone();
        window.on_next_frame(move |window, cx| {
            if window.is_action_available(&OpenContextMenu, cx) != context.context_menu {
                me.update(cx, |_, cx| cx.notify()).ok();
            }
        });
    }

    /// Whether the skip link is drawn: it is the focused control.
    pub fn skip_link_visible(&self) -> bool {
        self.focus.zones().focused() == Some(&FocusId::from(SKIP_LINK_ID))
    }

    /// What the legend depends on now. The context-menu check reads gpui's last rendered
    /// dispatch tree, so a control drawn for the first time this frame is rechecked once the
    /// frame is presented ([`Shell::recheck_legend`]).
    ///
    /// Before the shell's first frame there is no rendered tree, and gpui indexes into its empty
    /// node list (a panic at startup with controller mode on), so the first frame assumes no
    /// context menu and the recheck after it draws the real value.
    pub(super) fn prompt_context(&self, window: &Window, cx: &App) -> PromptContext {
        PromptContext {
            modal: self.focus.zones().modal().is_some() || self.overlays.depth(cx) > 0,
            context_menu: self.drawn.is_some() && window.is_action_available(&OpenContextMenu, cx),
            zone_cycling: self.focus.zones().modal_cycles_sections(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_legend_strip_comes_off_the_bottom_of_the_body() {
        let body = Rect::new(200.0, 60.0, 1000.0, 600.0);
        let (rest, strip) = split_legend(body, 1.5);
        assert_eq!(rest, Rect::new(200.0, 60.0, 1000.0, 600.0 - 72.0));
        assert_eq!(strip, Rect::new(200.0, 588.0, 1000.0, 72.0));
        let (rest, strip) = split_legend(Rect::new(0.0, 0.0, 10.0, 20.0), 1.0);
        assert_eq!((rest.h, strip.h), (0.0, 20.0), "never taller than the body");
    }
}
