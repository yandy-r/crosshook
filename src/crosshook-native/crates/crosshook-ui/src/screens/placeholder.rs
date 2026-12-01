//! Dark placeholder shown until the navigation shell (M1-19) exists.

use crosshook_widgets::theme::styles::{self, SurfaceKind, TextRole};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, Context, IntoElement, ParentElement as _, Render, SharedString, Styled as _, Window,
};

use crate::platform::renderer::RendererPlan;

/// Centered product name plus the active renderer and adapter.
pub struct Placeholder {
    detail: SharedString,
}

impl Placeholder {
    /// Builds the placeholder for the renderer Phase A selected.
    pub fn new(plan: &RendererPlan, adapter: String) -> Self {
        Self {
            detail: format!("Native preview · renderer {} · {adapter}", plan.renderer).into(),
        }
    }
}

impl Render for Placeholder {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        Theme::sync_viewport(window, cx);
        let theme = Theme::global(cx);
        styles::surface(theme, SurfaceKind::Page)
            .apply(div().size_full())
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(theme.spacing(8.0))
            .child(
                styles::text(theme, TextRole::Title)
                    .apply(div())
                    .child("CrossHook"),
            )
            .child(
                styles::text(theme, TextRole::Muted)
                    .apply(div())
                    .child(self.detail.clone()),
            )
    }
}
