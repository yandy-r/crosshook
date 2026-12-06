//! The editors a window close waits for: the Hero's launch options, its
//! Trainer tab and its mounted profile editor.

use std::cell::RefCell;
use std::rc::Rc;

use crosshook_view_model::profile::autosave::{AutosaveTone, ConflictResolution};
use gpui::{App, Entity};

use crate::screens::hero::trainer_tab::TrainerTab;
use crate::screens::hero::HeroScreen;
use crate::screens::launch::subtabs::LaunchSubTabs;
use crate::screens::profiles::editor::ProfileEditorView;

/// A settle's answer: whether every edit is on disk.
type Settled = Box<dyn FnOnce(bool, &mut App)>;

/// The editors whose writes the close waits for.
pub(super) struct Targets {
    options: Option<Entity<LaunchSubTabs>>,
    trainer: Entity<TrainerTab>,
    editor: Option<Entity<ProfileEditorView>>,
}

impl Targets {
    pub(super) fn of(hero: &Entity<HeroScreen>, cx: &App) -> Self {
        let hero = hero.read(cx);
        Self {
            options: hero.launch_options().cloned(),
            trainer: hero.trainer().clone(),
            editor: hero
                .profile_workspace()
                .map(|workspace| workspace.read(cx).editor().clone()),
        }
    }

    /// Whether the close must wait: mounted launch options always settle
    /// (a row typed without a blur is reported only by the settle), the
    /// Trainer tab and the profile editor when they hold edits.
    pub(super) fn must_wait(&self, cx: &App) -> bool {
        self.options.is_some() || self.trainer.read(cx).has_unsaved() || self.editor_pending(cx)
    }

    fn editor_pending(&self, cx: &App) -> bool {
        self.editor
            .as_ref()
            .is_some_and(|editor| editor.read(cx).has_unsaved_changes())
    }

    /// Whether an editor reports edits that are not on disk (checked once
    /// every settle answered, so an edit made meanwhile is not dropped).
    pub(super) fn dirty(&self, cx: &App) -> bool {
        self.options
            .as_ref()
            .is_some_and(|options| options.read(cx).has_unsaved(cx))
            || self.trainer.read(cx).has_unsaved()
            || self.editor_pending(cx)
    }

    /// Whether typed rows need correction before they can be saved.
    pub(super) fn blocked(&self, cx: &App) -> bool {
        self.options
            .as_ref()
            .is_some_and(|options| options.read(cx).has_invalid_row_edits(cx))
    }

    /// Whether a conflict with the file on disk waits for the user.
    pub(super) fn conflict(&self, cx: &App) -> bool {
        self.options
            .as_ref()
            .is_some_and(|options| options.read(cx).has_conflict(cx))
            || self.trainer.read(cx).conflict()
            || self
                .editor
                .as_ref()
                .is_some_and(|editor| editor.read(cx).has_conflict())
    }

    /// Whether a write failed (a conflict aside), so Retry has work to do.
    pub(super) fn failed(&self, cx: &App) -> bool {
        let trainer = self.trainer.read(cx);
        self.options
            .as_ref()
            .is_some_and(|options| options.read(cx).has_failed(cx))
            || (!trainer.conflict() && trainer.autosave_status().tone == AutosaveTone::Error)
            || self
                .editor
                .as_ref()
                .is_some_and(|editor| editor_failed(editor.read(cx)))
    }

    /// The profile the edits belong to, for the prompt's text.
    pub(super) fn profile_name(&self, cx: &App) -> Option<String> {
        self.options
            .as_ref()
            .and_then(|options| options.read(cx).profile().map(|p| p.name.clone()))
            .or_else(|| self.trainer.read(cx).profile().map(str::to_owned))
            .or_else(|| {
                self.editor
                    .as_ref()
                    .and_then(|editor| editor.read(cx).editor().saved_name().map(str::to_owned))
            })
    }

    /// Writes pending edits, then runs `then` with whether every edit is on
    /// disk: the launch options, the Trainer tab, the profile editor, then,
    /// when all of them landed, the launch options once more (a row typed
    /// meanwhile without a blur is reported only by a settle). Each step is
    /// deferred: a settle can answer at once, inside an update.
    pub(super) fn settle_then(
        self: &Rc<Self>,
        current: impl Fn() -> bool + 'static,
        then: impl FnOnce(bool, &mut App) + 'static,
        cx: &mut App,
    ) {
        // A pending write can outlive the close attempt. Its waiter should
        // neither keep the other editors alive nor start another settle.
        let targets = Rc::downgrade(self);
        self.settle_options(
            Box::new(move |options_ok, cx| {
                let Some(targets) = targets.upgrade().filter(|_| current()) else {
                    return;
                };
                let next = Rc::downgrade(&targets);
                targets.settle_trainer(
                    Box::new(move |trainer_ok, cx| {
                        let Some(targets) = next.upgrade().filter(|_| current()) else {
                            return;
                        };
                        let next = Rc::downgrade(&targets);
                        targets.settle_editor(
                            Box::new(move |editor_ok, cx| {
                                let Some(targets) = next.upgrade().filter(|_| current()) else {
                                    return;
                                };
                                if options_ok && trainer_ok && editor_ok {
                                    targets.settle_options(Box::new(then), cx);
                                } else {
                                    then(false, cx);
                                }
                            }),
                            cx,
                        );
                    }),
                    cx,
                );
            }),
            cx,
        );
    }

    fn settle_options(&self, then: Settled, cx: &mut App) {
        match self.options.clone() {
            Some(options) => {
                let then = once(then);
                options.update(cx, |options, cx| options.settle_then(then, cx));
            }
            None => defer(then, true, cx),
        }
    }

    fn settle_trainer(&self, then: Settled, cx: &mut App) {
        let then = once(then);
        self.trainer
            .update(cx, |trainer, cx| trainer.settle_then(then, cx));
    }

    fn settle_editor(&self, then: Settled, cx: &mut App) {
        match self.editor.clone() {
            Some(editor) if editor.read(cx).has_unsaved_changes() => {
                editor.update(cx, |editor, cx| {
                    editor.settle_then(cx, move |_, saved, cx| defer(then, saved, cx));
                });
            }
            _ => defer(then, true, cx),
        }
    }

    /// Resolves every open conflict: `keep_mine` writes the edits over the
    /// newer file, otherwise the file replaces them.
    pub(super) fn resolve(&self, keep_mine: bool, cx: &mut App) {
        if let Some(options) = &self.options {
            options.update(cx, |options, cx| options.resolve_conflicts(keep_mine, cx));
        }
        if self.trainer.read(cx).conflict() {
            self.trainer
                .update(cx, |trainer, cx| trainer.resolve_conflict(keep_mine, cx));
        }
        if let Some(editor) = &self.editor {
            if editor.read(cx).has_conflict() {
                let resolution = if keep_mine {
                    ConflictResolution::KeepMine
                } else {
                    ConflictResolution::ReloadTheirs
                };
                editor.update(cx, |editor, cx| {
                    editor.resolve_open_conflict(resolution, cx);
                });
            }
        }
    }

    /// Retries every failed write.
    pub(super) fn retry(&self, cx: &mut App) {
        if let Some(options) = &self.options {
            options.update(cx, LaunchSubTabs::retry_failed);
        }
        let trainer = self.trainer.read(cx);
        if !trainer.conflict() && trainer.autosave_status().tone == AutosaveTone::Error {
            self.trainer.update(cx, TrainerTab::retry);
        }
        if let Some(editor) = &self.editor {
            if editor_failed(editor.read(cx)) {
                editor.update(cx, ProfileEditorView::retry_autosave);
            }
        }
    }

    /// Drops queued edits in every editor before waiting for the profile
    /// editor's running write.
    pub(super) fn discard_then(&self, then: impl FnOnce(&mut App) + 'static, cx: &mut App) {
        if let Some(options) = &self.options {
            options.update(cx, LaunchSubTabs::discard_for_close);
        }
        self.trainer.update(cx, TrainerTab::discard_for_close);
        match &self.editor {
            Some(editor) => editor.update(cx, |editor, cx| {
                editor.discard_autosave_then(cx, move |_, cx| then(cx));
            }),
            None => then(cx),
        }
    }
}

/// Whether the editor's last write failed in a way Retry can run again: a
/// draft its save checks refuse fails before any write, until it is fixed.
fn editor_failed(editor: &ProfileEditorView) -> bool {
    !editor.has_conflict()
        && editor.autosave_status().tone == AutosaveTone::Error
        && editor.editor().draft_errors().is_empty()
}

/// Runs `then` with `ok` on the next turn.
fn defer(then: Settled, ok: bool, cx: &mut App) {
    cx.defer(move |cx| then(ok, cx));
}

/// `then` as the settle callback the autosaved tabs take, answering once
/// (deferred).
fn once(then: Settled) -> Rc<dyn Fn(bool, &mut App)> {
    let then = RefCell::new(Some(then));
    Rc::new(move |ok, cx| {
        if let Some(then) = then.borrow_mut().take() {
            defer(then, ok, cx);
        }
    })
}
