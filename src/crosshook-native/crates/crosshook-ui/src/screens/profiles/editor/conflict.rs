//! The autosave conflict dialog: the open profile changed on disk while it
//! had unsaved edits. "Keep my changes" writes the user's edited fields over
//! the newer file; "Reload from disk" drops the edits. A short summary lists
//! the fields whose values differ. Escape closes the dialog without
//! choosing: the chip keeps saying so and its Resolve button reopens it.

use crosshook_view_model::profile::autosave::{
    ConflictDetails, ConflictResolution, ProfileChangeKind,
};
use crosshook_view_model::profile::editor::ProfileField;
use crosshook_widgets::overlay::{DialogRole, DismissPolicy, ModalSpec};
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::ButtonVariant;
use crosshook_widgets::theme::Theme;
use gpui::Context;

use super::ProfileEditorView;
use crate::bridge::call;
use crate::screens::profiles::dialogs;

/// Dialog title.
pub const TITLE: &str = "Profile changed on disk";
/// How many differing fields the summary names before "and N more".
const SUMMARY_FIELDS: usize = 5;

/// What the summary shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Summary {
    Loading,
    Fields(Vec<ProfileField>),
    Unavailable,
}

/// The summary sentence for `summary`.
pub fn summary_text(fields: &[ProfileField]) -> String {
    if fields.is_empty() {
        return "The values the editor shows are the same; other settings changed.".to_owned();
    }
    let mut names: Vec<&str> = fields
        .iter()
        .take(SUMMARY_FIELDS)
        .map(|field| field.label())
        .collect();
    let rest = fields.len().saturating_sub(SUMMARY_FIELDS);
    let more = (rest > 0).then(|| format!("{rest} more"));
    if let Some(more) = more.as_deref() {
        names.push(more);
    }
    format!("Different on disk: {}.", names.join(", "))
}

fn body(details: &ConflictDetails) -> String {
    let name = one_line(&details.profile_name, 80);
    match &details.reason {
        ProfileChangeKind::Deleted => {
            format!(
                "‘{name}’ was deleted while you had unsaved edits. Keep my changes saves it again."
            )
        }
        _ => format!("‘{name}’ was changed outside this editor while you had unsaved edits."),
    }
}

/// Opens the dialog (once) and loads the field summary.
pub(super) fn open(
    view: &mut ProfileEditorView,
    details: ConflictDetails,
    cx: &mut Context<ProfileEditorView>,
) {
    *view.conflict_summary.borrow_mut() = Summary::Loading;
    if let Some(host) = view.autosave.as_ref() {
        let fields = host
            .port
            .conflicting_fields(details.profile_name.clone(), view.editor.draft().clone());
        call(cx, fields, |view: &mut ProfileEditorView, result, cx| {
            *view.conflict_summary.borrow_mut() = match result {
                Ok(fields) => Summary::Fields(fields),
                Err(_) => Summary::Unavailable,
            };
            cx.notify();
        })
        .detach();
    }
    view.conflict_details = Some(details);
    reopen(view, cx);
}

/// Shows the dialog for the open conflict, unless it is already showing.
pub(super) fn reopen(view: &mut ProfileEditorView, cx: &mut Context<ProfileEditorView>) {
    let Some(host) = view.autosave.as_mut() else {
        return;
    };
    let Some(overlays) = host.overlays.clone() else {
        return;
    };
    if host
        .conflict_modal
        .is_some_and(|id| overlays.is_open(id, cx))
    {
        return;
    }
    let Some(details) = view.conflict_details.clone() else {
        return;
    };
    let weak = cx.weak_entity();
    let shared = view.conflict_summary.clone();
    let on_close = cx.weak_entity();
    let spec = ModalSpec::new(TITLE)
        .role(DialogRole::AlertDialog)
        .dismiss(DismissPolicy::DIALOG)
        .description(&body(&details))
        // It can open while the user types: start on "Decide later", so a
        // stray Enter or Space never picks a side.
        .initial_focus("later")
        .on_dismiss(move |closed, _, _, cx| {
            on_close
                .update(cx, |view, _| {
                    if let Some(host) = view.autosave.as_mut() {
                        if host.conflict_modal == Some(closed) {
                            host.conflict_modal = None;
                        }
                    }
                })
                .ok();
        });
    let opened = overlays.open_modal(
        spec,
        move |mcx, focus, window, cx| {
            let theme = Theme::global(cx).clone();
            let summary = shared.borrow().clone();
            let summary = match summary {
                Summary::Loading => "Comparing with the file on disk…".to_owned(),
                Summary::Fields(fields) => summary_text(&fields),
                Summary::Unavailable => "The file on disk could not be read.".to_owned(),
            };
            let choose = |resolution: ConflictResolution| {
                let weak = weak.clone();
                move |_: &mut gpui::Window, cx: &mut gpui::App| {
                    weak.update(cx, |view, cx| view.choose(resolution, cx)).ok();
                }
            };
            let reload = dialogs::button(
                mcx,
                focus,
                "reload",
                "Reload from disk",
                ButtonVariant::Secondary,
                true,
                choose(ConflictResolution::ReloadTheirs),
                window,
                cx,
            );
            let later_view = weak.clone();
            let later = dialogs::button(
                mcx,
                focus,
                "later",
                "Decide later",
                ButtonVariant::Ghost,
                true,
                move |_, cx| {
                    later_view
                        .update(cx, ProfileEditorView::close_conflict)
                        .ok();
                },
                window,
                cx,
            );
            let keep = dialogs::button(
                mcx,
                focus,
                "keep",
                "Keep my changes",
                ButtonVariant::Primary,
                true,
                choose(ConflictResolution::KeepMine),
                window,
                cx,
            );
            dialogs::frame(
                &theme,
                TITLE,
                vec![
                    dialogs::paragraph(&theme, body(&details)),
                    dialogs::paragraph(&theme, summary),
                ],
                vec![later, reload, keep],
            )
        },
        cx,
    );
    if let Some(host) = view.autosave.as_mut() {
        host.conflict_modal = opened;
    }
}

impl ProfileEditorView {
    /// Resolves the open conflict from outside its dialog (the window close
    /// prompt): closes the dialog and clears the conflict, like its buttons.
    pub fn resolve_open_conflict(
        &mut self,
        resolution: ConflictResolution,
        cx: &mut Context<Self>,
    ) {
        self.choose(resolution, cx);
    }

    /// A conflict button: closes the dialog and resolves.
    fn choose(&mut self, resolution: ConflictResolution, cx: &mut Context<Self>) {
        if let Some(host) = self.autosave.as_mut() {
            if let (Some(overlays), Some(id)) = (host.overlays.clone(), host.conflict_modal.take())
            {
                overlays.close(id, cx);
            }
        }
        self.conflict_details = None;
        self.resolve_conflict(resolution, cx);
    }

    /// "Decide later": closes the dialog; the conflict stays open and the
    /// chip's Resolve shows it again.
    fn close_conflict(&mut self, cx: &mut Context<Self>) {
        if let Some(host) = self.autosave.as_mut() {
            if let (Some(overlays), Some(id)) = (host.overlays.clone(), host.conflict_modal.take())
            {
                overlays.close(id, cx);
            }
        }
    }

    /// The chip's Resolve: reopens the conflict dialog.
    pub fn show_conflict(&mut self, cx: &mut Context<Self>) {
        reopen(self, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_summary_names_at_most_five_fields() {
        let fields = [
            ProfileField::GameName,
            ProfileField::ExecutablePath,
            ProfileField::RuntimePrefixPath,
            ProfileField::RuntimeProtonPath,
            ProfileField::TrainerPath,
            ProfileField::TrainerType,
            ProfileField::CoverArtPath,
        ];
        let text = summary_text(&fields);
        assert!(text.starts_with("Different on disk: "), "{text}");
        assert!(text.ends_with(", 2 more."), "{text}");
        assert!(summary_text(&[]).contains("same"));
    }
}
