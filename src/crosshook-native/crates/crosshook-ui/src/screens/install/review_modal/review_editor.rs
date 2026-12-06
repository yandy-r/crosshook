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
    EditorIntent, EditorSection, LoadState, OpenTarget, ProfileDraft, ProfileField,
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
    /// Sections drawn so far: the first draw after the profile loads shows one, and each later
    /// frame one more (see [`sections`]).
    shown: usize,
    /// Every draw's section count once loaded (tests).
    #[cfg(test)]
    drawn: Vec<usize>,
    _observe: Subscription,
}

impl ReviewEditor {
    /// Draws the sections progressively again the next time the review opens:
    /// a retained (edited) editor must not build the whole form in one frame.
    pub(super) fn restart_sections(&mut self) {
        self.shown = 0;
    }

    /// The section count of every draw since the profile loaded (tests).
    #[cfg(all(test, feature = "test-support"))]
    pub(in crate::screens::install) fn drawn(&self) -> Vec<usize> {
        self.drawn.clone()
    }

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
            shown: 0,
            #[cfg(test)]
            drawn: Vec::new(),
            _observe: observe,
        });
    }
    Some(view)
}

/// The embedded sections, in the modal's focus scope. The review's final
/// executable is mirrored into the editor first, so editor actions that read
/// it (Steam Auto-populate) see the review's choice; the save writes the
/// review's own value over it anyway.
///
/// The sections arrive one per frame once the profile loads (YAN-3237): their
/// first draw shapes and rasterizes every label and builds every input, and
/// all of it at once put the review's opening frames over budget on E1. The
/// returned flag is true while sections are still to come; the environment
/// table follows the last one.
pub(super) fn sections(
    state: &Rc<RefCell<Option<ReviewSession>>>,
    view: &Entity<ProfileEditorView>,
    executable: &str,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> (AnyElement, bool) {
    let (loaded, settled) = {
        let editor = view.read(cx).editor();
        let loaded = editor.base().is_some();
        // A load that ended without a profile draws no sections; the
        // environment table must not wait for them.
        let settled =
            loaded || matches!(editor.load_state(), LoadState::Ready | LoadState::Failed(_));
        (loaded, settled)
    };
    let shown = {
        let mut state = state.borrow_mut();
        let editor = state.as_mut().and_then(|session| session.editor.as_mut());
        match editor {
            Some(editor) if loaded => {
                // Two sections first: one alone would draw without its heading.
                editor.shown = (editor.shown + 1).clamp(2, EditorSection::ALL.len() + 1);
                #[cfg(test)]
                editor.drawn.push(editor.shown);
                editor.shown
            }
            Some(editor) => editor.shown,
            None => EditorSection::ALL.len() + 1,
        }
    };
    let drawn = &EditorSection::ALL[..shown.min(EditorSection::ALL.len())];
    let element = focus.with_modal_scope(ModalZone::Overlay, mcx.layer, |focus| {
        view.update(cx, |view, cx| {
            if loaded && view.editor().draft().identity.executable_path != executable {
                view.send(
                    EditorIntent::SetText {
                        field: ProfileField::ExecutablePath,
                        value: executable.to_owned(),
                    },
                    cx,
                );
            }
            view.build_sections(drawn, &OWN_FIELDS, focus, window, cx)
        })
    });
    let pending = (loaded || !settled) && shown <= EditorSection::ALL.len();
    if loaded && pending {
        window.request_animation_frame();
    }
    (element, pending)
}
