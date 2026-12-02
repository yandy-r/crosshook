use gpui::{
    AnyWindowHandle, App, AppContext as _, Bounds, ElementId, Pixels, TestAppContext,
    VisualTestContext, Window,
};
use gpui_kit::test::TestWindowExt;

use super::ElementSnapshot;

/// Sends input and queries rendered widgets in one test window.
#[derive(Clone, Copy)]
pub struct Simulator {
    window: AnyWindowHandle,
}

impl Simulator {
    /// Targets an existing Kit Root window.
    pub fn new(window: AnyWindowHandle) -> Self {
        Self { window }
    }

    /// The window this simulator drives.
    pub fn window(&self) -> AnyWindowHandle {
        self.window
    }

    /// Looks up an observed widget ID. Panics with the registered paths if
    /// the ID is missing or ambiguous.
    pub fn find(&self, cx: &mut TestAppContext, id: impl Into<ElementId>) -> ElementSnapshot {
        self.with_window(cx, |window, _| window.find(id))
    }

    /// Looks up an observed widget that may be absent from the frame.
    pub fn try_find(
        &self,
        cx: &mut TestAppContext,
        id: impl Into<ElementId>,
    ) -> Option<ElementSnapshot> {
        self.with_window(cx, |window, _| window.try_find(id))
    }

    /// Dispatches pointer input at the visible widget's center.
    pub fn click(&self, cx: &mut TestAppContext, id: impl Into<ElementId>) {
        self.with_window(cx, |window, cx| window.click(id, cx));
        self.render(cx);
    }

    /// Focuses the widget by clicking if needed, then types into it.
    /// Pass one line of text. Use `tap_key` for Enter and shortcut keys.
    pub fn typewrite(&self, cx: &mut TestAppContext, id: impl Into<ElementId>, text: &str) {
        let id = id.into();
        if self.find(cx, id.clone()).focused() != Some(true) {
            self.click(cx, id.clone());
        }
        assert_eq!(
            self.find(cx, id).focused(),
            Some(true),
            "text input did not take focus"
        );
        self.with_window(cx, |window, cx| window.input(text, cx));
        self.render(cx);
    }

    /// Types into whatever holds focus, for controls whose focus the observed
    /// wrapper does not report (a focus-layer field around a Kit input).
    pub fn type_text(&self, cx: &mut TestAppContext, text: &str) {
        self.with_window(cx, |window, cx| window.input(text, cx));
        self.render(cx);
    }

    /// Sends key down and up through the keymap, using GPUI keystroke syntax.
    pub fn tap_key(&self, cx: &mut TestAppContext, key: &str) {
        self.with_window(cx, |window, cx| window.press(key, cx));
        self.render(cx);
    }

    /// Returns the most specific observed widget's GPUI identity path.
    /// Returns `None` if no observed widget holds GPUI focus.
    pub fn focus_path(&self, cx: &mut TestAppContext) -> Option<Vec<ElementId>> {
        self.with_window(cx, |window, _| {
            gpui_base::test_support::snapshots(window)
                .into_iter()
                .filter(|widget| widget.focused() == Some(true))
                .max_by_key(|widget| widget.path().len())
                .map(|widget| widget.path().to_vec())
        })
    }

    /// Bounds of a debug-selector element in the last frame; `None` when it
    /// was not painted.
    pub fn drawn(&self, cx: &mut TestAppContext, selector: &'static str) -> Option<Bounds<Pixels>> {
        VisualTestContext::from_window(self.window, cx).debug_bounds(selector)
    }

    /// Processes queued effects and redraws after an external state change.
    pub fn render(&self, cx: &mut TestAppContext) {
        cx.run_until_parked();
        self.with_window(cx, TestWindowExt::render_frame);
        cx.run_until_parked();
    }

    fn with_window<R>(
        &self,
        cx: &mut TestAppContext,
        f: impl FnOnce(&mut Window, &mut App) -> R,
    ) -> R {
        cx.update_window(self.window, |_, window, cx| f(window, cx))
            .expect("native UI test window is closed")
    }
}
