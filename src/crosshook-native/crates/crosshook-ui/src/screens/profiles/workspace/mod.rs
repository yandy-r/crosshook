//! The profile workspace (M2-05): the profile editor with autosave, the
//! actions bar (Duplicate, Rename, Delete; with [`ProfileWorkspaceView::attach_exchange`]
//! also Export TOML, Community Export, Import Legacy and Mark Known-Good; with
//! [`ProfileWorkspaceView::attach_launcher_export`] also Export Launcher; and
//! with [`ProfileWorkspaceView::set_favorite`] the favorite toggle), F2
//! rename, and the rename, delete-confirm and new-profile review dialogs.
//!
//! The Hero Profiles tab embeds one [`ProfileWorkspaceView`].
//! `--gallery=profile-editor` opens a standalone workspace. Pass the root view's
//! [`Overlays`] when embedding; a standalone workspace owns and draws its
//! own. Library cards and the M2-02 context menu call
//! [`ProfileWorkspaceView::request_rename`] / `request_duplicate` /
//! `request_delete`, route changes call [`ProfileWorkspaceView::leave_then`],
//! and hosts follow [`WorkspaceEvent`]s (select the next card after a
//! delete, refresh lists). The workspace never subscribes to
//! `profiles-changed` for lists of its own.
//!
//! Every mutation runs through the bridge's `ProfileActionsPort`
//! (`ProfileWriter`); pending autosave edits are written first (rename,
//! duplicate) or dropped after the user confirmed (delete), and no write
//! runs behind a delete. A rename the workspace does itself is opened by it
//! right away, so the autosave machine does not hear the event's echo
//! (`echo`).

mod actions;
mod echo;
mod library_actions;
pub use library_actions::ProfileAction;
mod exchange;
mod exchange_bar;
mod history;
mod launcher;
pub mod launcher_dialog;
mod rename;
pub mod rules;

use std::rc::Rc;

use crosshook_view_model::profile::autosave::ExternalChange;
use crosshook_view_model::profile::editor::OpenTarget;
use crosshook_widgets::a11y::Announcer;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::overlay::Overlays;
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, AppContext as _, Context, Entity, EventEmitter, InteractiveElement as _, IntoElement,
    KeyDownEvent, ParentElement as _, Render, Styled as _, Window,
};

use crate::bridge::{EventSource, ProfileActionsPort, ProfileAutosavePort, ProfileEditorRuntime};
use crate::screens::profiles::editor::ProfileEditorView;

use echo::RenameEchoes;
pub use exchange::{FavoriteState, OPEN_FOLDER_ACTION};
pub use launcher::LAUNCHER_ACTION;

/// Shown when pending edits could not be written before an action.
const UNSAVED: &str = "Pending edits could not be saved. Retry or resolve them first.";

/// Focus id prefix of the workspace's own controls.
pub const ID_PREFIX: &str = "profile-workspace";

/// What the workspace tells its host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkspaceEvent {
    /// A profile was renamed (also by Undo).
    Renamed {
        /// Old name.
        from: String,
        /// New name.
        to: String,
    },
    /// A profile was duplicated; the copy is open.
    Duplicated {
        /// Source profile.
        source: String,
        /// The copy's name.
        copy: String,
    },
    /// A profile was deleted; `next` is open (none: a new profile).
    Deleted {
        /// Deleted profile.
        name: String,
        /// The profile opened instead.
        next: Option<String>,
    },
    /// The user flipped the open profile's favorite flag; the host runs the
    /// Library's optimistic toggle (metadata only, no health re-validation).
    ToggleFavorite(String),
}

/// A lifecycle action in flight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Busy {
    /// Renaming.
    Renaming,
    /// Duplicating.
    Duplicating,
    /// Deleting.
    Deleting,
    /// Restoring a configuration snapshot.
    Restoring,
}

/// The profile workspace view. See the module docs.
pub struct ProfileWorkspaceView {
    overlays: Overlays,
    announcer: Announcer,
    editor: Entity<ProfileEditorView>,
    actions: Rc<dyn ProfileActionsPort>,
    busy: Option<Busy>,
    leaving: bool,
    host_selects_profile: bool,
    library_action: Option<(String, ProfileAction)>,
    /// Shared with the dialog's content, which draws while this view renders.
    rename: Rc<std::cell::RefCell<Option<rename::RenameDialog>>>,
    rename_input: Entity<crosshook_widgets::form::TextInputState>,
    /// The rename this workspace just performed, for the event stream to
    /// skip its echo ([`echo`]).
    echoes: Rc<RenameEchoes>,
    /// Exchange actions, when attached.
    exchange: Option<exchange::ExchangeHost>,
    /// The favorite toggle's state, when the host supplies it.
    favorite: Option<FavoriteState>,
    history: Option<Rc<dyn crate::bridge::profile_history::ProfileHistoryPort>>,
    /// Launcher export, when attached.
    launcher: Option<launcher::LauncherHost>,
}

impl EventEmitter<WorkspaceEvent> for ProfileWorkspaceView {}

impl ProfileWorkspaceView {
    /// A workspace whose editor runs effects through `runner`, autosaves
    /// through `autosave` while watching `changes`, and runs lifecycle calls
    /// through `actions`. `overlays` is the root view's host when embedded;
    /// `None` makes this view a root that owns its overlays.
    pub fn new(
        runner: Rc<dyn ProfileEditorRuntime>,
        autosave: impl ProfileAutosavePort,
        changes: impl EventSource<Item = ExternalChange>,
        actions: impl ProfileActionsPort,
        overlays: Option<Overlays>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let announcer = Announcer::new(cx);
        let owned = overlays.is_none();
        let overlays =
            overlays.unwrap_or_else(|| Overlays::new(cx).with_announcer(announcer.clone(), cx));
        let echoes = Rc::new(RenameEchoes::default());
        // The machine hears every outside write, but not the echo of a
        // rename this workspace did itself (it opens the result).
        let changes = echo::WithoutRenameEcho::new(changes, echoes.clone());
        let editor = cx.new(|cx| {
            let mut editor = ProfileEditorView::new(runner, window, cx);
            editor.attach_autosave(autosave, changes, cx);
            if owned {
                editor.host_overlays(overlays.clone(), window, cx);
            } else {
                editor.set_overlays(overlays.clone());
            }
            editor
        });
        cx.observe(&editor, Self::on_editor_changed).detach();
        let mut view = Self {
            overlays,
            announcer,
            editor,
            actions: Rc::new(actions),
            busy: None,
            leaving: false,
            host_selects_profile: false,
            library_action: None,
            rename: Rc::default(),
            rename_input: cx.new(|cx| crosshook_widgets::form::TextInputState::new(window, cx)),
            echoes,
            exchange: None,
            favorite: None,
            history: None,
            launcher: None,
        };
        view.install_hooks(cx);
        view
    }

    /// Leaves selection after a rename or delete to the host. Hero keeps it aligned with the editor.
    pub(crate) fn host_selects_profile(&mut self) {
        self.host_selects_profile = true;
    }

    /// The editor view.
    pub fn editor(&self) -> &Entity<ProfileEditorView> {
        &self.editor
    }

    /// Whether the workspace is still waiting to consume its own rename echo (test observation only).
    #[cfg(feature = "test-support")]
    pub fn rename_echo_pending_for_test(&self) -> bool {
        self.echoes.pending().is_some()
    }

    /// The overlay host dialogs open in.
    pub fn overlays(&self) -> &Overlays {
        &self.overlays
    }

    /// The control holding keyboard focus, if any (the workspace's
    /// controls live in the editor's focus layer).
    pub fn focused(&self, cx: &gpui::App) -> Option<crosshook_widgets::focus::FocusId> {
        self.editor.read(cx).focused().cloned()
    }

    /// Marks `busy` and keeps the editor read-only while an action runs, so
    /// no edit lands on a profile being renamed, copied or deleted.
    pub(super) fn set_busy(&mut self, busy: Option<Busy>, cx: &mut Context<Self>) {
        self.busy = busy;
        self.editor
            .update(cx, |editor, cx| editor.set_locked(busy.is_some(), cx));
        cx.notify();
    }

    /// The lifecycle action in flight.
    pub fn busy(&self) -> Option<Busy> {
        self.busy
    }

    /// Opens `target`, writing pending edits first; stays on the current
    /// profile when they cannot be written.
    pub fn open(&mut self, target: OpenTarget, cx: &mut Context<Self>) {
        self.editor
            .update(cx, |editor, cx| editor.open_after_save(target, cx));
    }

    /// Runs `then` once pending edits are on disk (route change, hero exit):
    /// `false` when they could not be written and the user must decide.
    pub fn leave_then(
        &mut self,
        cx: &mut Context<Self>,
        then: impl FnOnce(bool, &mut gpui::App) + 'static,
    ) {
        self.editor.update(cx, |editor, cx| {
            editor.settle_then(cx, move |_, saved, cx| {
                cx.defer(move |cx| then(saved, cx));
            });
        });
    }

    /// Returns true when the caller must wait or stay on this profile.
    /// A second departure during the same save leaves the first one in charge.
    pub(crate) fn defer_departure(
        &mut self,
        cx: &mut Context<Self>,
        on_saved: impl FnOnce(&mut gpui::App) + 'static,
    ) -> bool {
        if self.leaving || self.busy.is_some() || self.rename.borrow().is_some() {
            return true;
        }
        if !self.editor.read(cx).has_unsaved_changes() {
            return false;
        }
        self.leaving = true;
        let weak = cx.weak_entity();
        self.leave_then(cx, move |saved, cx| {
            if weak.update(cx, |view, _| view.leaving = false).is_ok() && saved {
                on_saved(cx);
            }
        });
        true
    }

    /// Keeps `window` open until pending edits are written.
    pub fn guard_window_close(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor
            .update(cx, |editor, cx| editor.guard_window_close(window, cx));
    }

    /// The open saved profile's name, when lifecycle actions may run on it.
    pub fn actionable(&self, cx: &gpui::App) -> Option<String> {
        if self.rename.borrow().is_some() {
            return None;
        }
        self.can_act(cx)
    }

    /// Like [`Self::actionable`] but ignoring an open rename dialog, so the
    /// bar's buttons stay enabled under it and focus can return to them.
    pub(super) fn can_act(&self, cx: &gpui::App) -> Option<String> {
        if self.leaving
            || self.busy.is_some()
            || self.exchange().is_some_and(|model| model.busy().is_some())
        {
            return None;
        }
        let editor = self.editor.read(cx);
        if !editor.is_actionable() {
            return None;
        }
        editor.editor().saved_name().map(str::to_owned)
    }

    fn install_hooks(&mut self, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        let review: crate::screens::profiles::editor::SaveReview = Rc::new(move |request, cx| {
            let weak = weak.clone();
            cx.defer(move |cx| {
                weak.update(cx, |view, cx| view.review_new_save(request, cx))
                    .ok();
            });
        });
        let toolbar = self.toolbar(cx);
        self.editor.update(cx, |editor, _| {
            editor.set_save_review(review);
            editor.set_toolbar(toolbar);
        });
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if keystroke.key != "f2" || keystroke.modifiers.modified() {
            return;
        }
        if self.overlays.depth(cx) > 0 || self.editor.read(cx).is_typing(window, cx) {
            return;
        }
        self.request_rename(cx);
        cx.stop_propagation();
    }

    /// Registers the editor and its toolbar in the containing page's focus layer.
    pub(crate) fn build_embedded(
        entity: &Entity<Self>,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> gpui::Div {
        let view = entity.read(cx);
        let editor = view.editor.clone();
        let announcer = view.announcer.clone();
        let form = editor.update(cx, |editor, cx| editor.build_embedded(focus, window, cx));
        let weak = entity.downgrade();
        div()
            .w_full()
            .min_w_0()
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                weak.update(cx, |view, cx| view.on_key(event, window, cx))
                    .ok();
            })
            .child(form)
            .child(announcer.view())
    }

    fn toast_error(&self, title: String, cx: &mut Context<Self>) {
        self.overlays
            .toast(crosshook_widgets::overlay::ToastSpec::error(title), cx);
    }
}

impl Render for ProfileWorkspaceView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::global(cx).clone();
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.color(ColorToken::Bg))
            .text_color(theme.color(ColorToken::Text))
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                view.on_key(event, window, cx);
            }))
            .child(div().flex_1().min_h_0().child(self.editor.clone()))
            .child(self.announcer.view())
    }
}
