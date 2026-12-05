//! The install review's full profile editing (Classic `ProfileFormSections`
//! in review mode): the profile editor's sections, embedded under the
//! review's own name, final executable and candidate controls.
//!
//! The editor is seeded with the review base when the review first draws
//! (it needs the window) and lives with the session. Every edit in it
//! supersedes a pending save and marks the review dirty; the save replays
//! only those edits onto the live base (`review_with_edits`).

use std::cell::RefCell;
use std::rc::Rc;

use crosshook_view_model::profile::editor::{
    EditorIntent, EditorSection, OpenTarget, ProfileDraft, ProfileField,
};
use crosshook_widgets::focus::{FocusLayer, ModalZone};
use crosshook_widgets::overlay::ModalCx;
use gpui::{AnyElement, App, AppContext as _, Entity, Subscription, WeakEntity, Window};

use super::{InstallScreen, ReviewSession};
use crate::bridge::{review_base, ProfileBase};
use crate::screens::profiles::editor::ProfileEditorView;

/// Fields the review edits with its own controls (and the working directory
/// derived from the chosen executable), left out of the embedded sections.
pub(super) const OWN_FIELDS: [ProfileField; 3] = [
    ProfileField::ProfileName,
    ProfileField::ExecutablePath,
    ProfileField::WorkingDirectory,
];

/// The session's embedded editor.
pub(in crate::screens::install) struct ReviewEditor {
    pub(super) view: Entity<ProfileEditorView>,
    /// The last draft seen, to tell an edit from an unrelated notify.
    last_draft: Option<ProfileDraft>,
    /// Whether the editor's draft differs from its seed.
    pub(super) dirty: bool,
    _observe: Subscription,
}

impl ReviewEditor {
    /// The editor's seed and current draft, once loaded.
    pub(super) fn edits(&self, cx: &App) -> Option<(ProfileBase, ProfileDraft)> {
        let editor = self.view.read(cx).editor();
        Some((editor.base()?.clone(), editor.draft().clone()))
    }
}

/// The session's editor, built on first draw when the host has a factory and
/// the install produced a profile.
pub(super) fn ensure(
    state: &Rc<RefCell<Option<ReviewSession>>>,
    weak: &WeakEntity<InstallScreen>,
    window: &mut Window,
    cx: &mut App,
) -> Option<Entity<ProfileEditorView>> {
    {
        let state = state.borrow();
        let session = state.as_ref()?;
        if let Some(editor) = &session.editor {
            return Some(editor.view.clone());
        }
    }
    let screen = weak.upgrade()?;
    let name = state.borrow().as_ref()?.name.clone();
    let (runtime, overlays) = {
        let screen = screen.read(cx);
        let factory = screen.host.review_editor.clone()?;
        let generated = screen.install.generated.clone()?;
        let base = review_base(
            screen.install.model.form(),
            screen.install.launch.launch(),
            &generated,
        );
        (factory(&base, &name, cx), screen.overlays.clone())
    };
    let view = cx.new(|cx| {
        let mut view = ProfileEditorView::new(runtime, window, cx);
        view.set_overlays(overlays);
        view.open(OpenTarget::New, cx);
        view
    });
    let observed_state = state.clone();
    let observed_screen = weak.clone();
    let observe = cx.observe(&view, move |view, cx| {
        let (draft, dirty) = {
            let editor = view.read(cx).editor();
            (editor.draft().clone(), editor.is_dirty())
        };
        let mut changed = false;
        if let Some(session) = observed_state.borrow_mut().as_mut() {
            if let Some(editor) = session.editor.as_mut() {
                editor.dirty = dirty;
                // Changes after the first notify are edits (the seed load may
                // count once too, which only clears an absent save state).
                if editor
                    .last_draft
                    .as_ref()
                    .is_some_and(|last| *last != draft)
                {
                    changed = true;
                }
                editor.last_draft = Some(draft);
            }
            if changed {
                session.edited();
            }
        }
        observed_screen.update(cx, |_, cx| cx.notify()).ok();
    });
    if let Some(session) = state.borrow_mut().as_mut() {
        session.editor = Some(ReviewEditor {
            view: view.clone(),
            last_draft: None,
            dirty: false,
            _observe: observe,
        });
    }
    Some(view)
}

/// The embedded sections, in the modal's focus scope. The review's final
/// executable is mirrored into the editor first, so editor actions that read
/// it (Steam Auto-populate) see the review's choice; the save writes the
/// review's own value over it anyway.
pub(super) fn sections(
    view: &Entity<ProfileEditorView>,
    executable: &str,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    focus.with_modal_scope(ModalZone::Overlay, mcx.layer, |focus| {
        view.update(cx, |view, cx| {
            let loaded = view.editor().base().is_some();
            if loaded && view.editor().draft().identity.executable_path != executable {
                view.send(
                    EditorIntent::SetText {
                        field: ProfileField::ExecutablePath,
                        value: executable.to_owned(),
                    },
                    cx,
                );
            }
            view.build_sections(EditorSection::ALL, &OWN_FIELDS, focus, window, cx)
        })
    })
}
