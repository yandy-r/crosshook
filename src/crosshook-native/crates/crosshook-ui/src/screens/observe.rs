//! Helpers that make drawn elements observable by headless tests, shared by the
//! screens that assert their text, roles and names.

use crosshook_widgets::theme::styles::{self, TextRole};
use crosshook_widgets::theme::Theme;
use gpui::{div, AnyElement, InteractiveElement as _, IntoElement as _, ParentElement as _};

/// Makes an identified element observable by headless tests, so its role and
/// accessible name can be queried. Outside test builds it is drawn as is.
pub(crate) fn observed(element: gpui::Stateful<gpui::Div>) -> AnyElement {
    #[cfg(any(test, feature = "test-support"))]
    let element = {
        use gpui_kit::TestSupportExt as _;
        element.test_support()
    };
    element.into_any_element()
}

/// A text whose debug selector is the text itself, so a headless test can
/// assert that this exact text was painted (the selector is only read in test
/// builds).
pub(crate) fn text_line(theme: &Theme, role: TextRole, text: &str) -> gpui::Div {
    let selector = text.to_owned();
    styles::text(theme, role)
        .apply(div())
        .debug_selector(move || selector.clone())
        .child(text.to_owned())
}
