//! The editor's autosave chip: the shared [`AutosaveChip`] over the editor's autosave
//! status, with Retry and Resolve reaching the editor. It is a status region; changes
//! are also spoken through the editor's polite live region (see `autosave_view`).

use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::theme::Theme;
use gpui::{AnyElement, Context, Window};

use super::{ProfileEditorView, ID_PREFIX};
use crate::screens::autosave_chip::AutosaveChip;

impl ProfileEditorView {
    /// The chip and its action, or `None` while idle.
    pub(super) fn chip(
        &mut self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let conflict = self.conflict_details.is_some();
        let retry = cx.weak_entity();
        let resolve = cx.weak_entity();
        AutosaveChip::new(ID_PREFIX, self.autosave_status())
            .conflict(conflict)
            .on_retry(move |_, cx| {
                retry.update(cx, ProfileEditorView::retry_autosave).ok();
            })
            .on_resolve(move |_, cx| {
                resolve.update(cx, ProfileEditorView::show_conflict).ok();
            })
            .build(theme, focus, window, cx)
    }
}
