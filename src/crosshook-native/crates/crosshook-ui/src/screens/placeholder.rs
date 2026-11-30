//! Dark placeholder shown until the navigation shell (M1-19) exists.

use gpui::{
    div, rgb, Context, IntoElement, ParentElement as _, Render, SharedString, Styled as _, Window,
};

use crate::platform::renderer::RendererPlan;

/// Placeholder palette; the real theme arrives with M1-14.
const BACKGROUND: u32 = 0x0b0e13;
const FOREGROUND: u32 = 0xe6e9ee;
const MUTED: u32 = 0x8a93a3;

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
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .bg(rgb(BACKGROUND))
            .text_color(rgb(FOREGROUND))
            .child(div().text_2xl().child("CrossHook"))
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(MUTED))
                    .child(self.detail.clone()),
            )
    }
}
