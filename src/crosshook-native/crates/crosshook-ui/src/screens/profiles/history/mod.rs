//! Configuration history for one saved profile. The body can be embedded in
//! Hero Detail or hosted by the profile workspace's history dialog.

mod diff;
mod row;
mod view;
pub(super) use view::open_dialog;

use std::rc::Rc;

use crosshook_view_model::ServiceError;
use crosshook_widgets::overlay::{ConfirmSpec, Overlays, ToastSpec};
use crosshook_widgets::r#virtual::{Layout, VirtualListState};
use crosshook_widgets::text::one_line;
use gpui::{px, App, Context, Task};

use crate::bridge::profile_history::{DiffMode, ProfileHistoryPort, Revision, RevisionDiff};
use crate::bridge::{call, LocalFuture};
use crate::platform::clipboard::Clipboard;

/// The host gates restore against the currently open editor and can hold its
/// write lock until the returned callback is run.
pub(crate) type FinishRestore = Box<dyn FnOnce(&mut App)>;
pub(crate) type BeginRestore = Rc<dyn Fn(&str, &mut App) -> Option<FinishRestore>>;

pub(crate) struct HistoryPanel {
    profile: String,
    port: Rc<dyn ProfileHistoryPort>,
    overlays: Overlays,
    clipboard: Rc<dyn Clipboard>,
    begin_restore: BeginRestore,
    revisions: Option<Result<Rc<[Revision]>, ServiceError>>,
    selection: Option<i64>,
    mode: DiffMode,
    diff: Option<Result<Rc<RevisionDiff>, ServiceError>>,
    loading_diff: Option<Task<()>>,
    loading_revisions: Option<Task<()>>,
    timeline_rows: VirtualListState,
    diff_rows: VirtualListState,
    semantic_rows: VirtualListState,
    hunks: diff::VisibleHunks,
    writing: bool,
}

impl HistoryPanel {
    pub(crate) fn new(
        profile: String,
        port: Rc<dyn ProfileHistoryPort>,
        overlays: Overlays,
        clipboard: Rc<dyn Clipboard>,
        begin_restore: BeginRestore,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut panel = Self {
            profile,
            port,
            overlays,
            clipboard,
            begin_restore,
            revisions: None,
            selection: None,
            mode: DiffMode::Unified,
            diff: None,
            loading_diff: None,
            loading_revisions: None,
            timeline_rows: VirtualListState::new(Layout::Rows { height: px(58.) }, 0),
            diff_rows: VirtualListState::new(Layout::Rows { height: px(24.) }, 0),
            semantic_rows: VirtualListState::new(Layout::Measured, 0),
            hunks: diff::VisibleHunks::default(),
            writing: false,
        };
        panel.reload(cx);
        panel
    }

    pub(crate) fn is_writing(&self) -> bool {
        self.writing
    }

    /// Marks a write as running or ended, as `run_write` does (tests).
    #[cfg(all(test, feature = "test-support"))]
    pub(crate) fn set_writing_for_test(&mut self, writing: bool, cx: &mut Context<Self>) {
        self.writing = writing;
        cx.notify();
    }

    pub(crate) fn reload(&mut self, cx: &mut Context<Self>) {
        self.loading_revisions = Some(call(
            cx,
            self.port.list(self.profile.clone()),
            |panel: &mut Self, result, cx| {
                let result: Result<Rc<[Revision]>, _> = result.map(Into::into);
                let rows = result.as_deref().unwrap_or_default();
                if panel
                    .selection
                    .is_some_and(|id| !rows.iter().any(|row| row.id == id))
                {
                    panel.selection = None;
                }
                panel.timeline_rows.set_count(rows.len());
                panel.revisions = Some(result);
                panel.load_diff(cx);
            },
        ));
    }

    fn select(&mut self, id: i64, cx: &mut Context<Self>) {
        if !self.writing && self.selection != Some(id) {
            self.selection = Some(id);
            self.load_diff(cx);
        }
    }

    fn select_mode(&mut self, mode: DiffMode, cx: &mut Context<Self>) {
        if self.mode != mode {
            self.mode = mode;
            self.load_diff(cx);
        }
    }

    fn comparison(&self) -> Option<i64> {
        let rows = self.revisions.as_ref()?.as_ref().ok()?;
        match rows.as_ref() {
            [latest, previous, ..] if Some(latest.id) == self.selection => Some(previous.id),
            _ => None,
        }
    }

    fn load_diff(&mut self, cx: &mut Context<Self>) {
        // Dropping the old delivery task prevents a reply from a prior selection
        // or mode from overwriting the currently selected comparison.
        self.loading_diff = None;
        self.diff = None;
        self.hunks = diff::VisibleHunks::default();
        self.diff_rows.restore_fixed_viewport(px(0.), None);
        self.semantic_rows.set_count(0);
        if let Some(id) = self.selection {
            let request = self
                .port
                .diff(self.profile.clone(), id, self.comparison(), self.mode);
            self.loading_diff = Some(call(cx, request, |panel: &mut Self, result, cx| {
                panel.diff = Some(result.map(Rc::new));
                cx.notify();
            }));
        }
        cx.notify();
    }

    fn copy_diff(&self, cx: &mut App) {
        if let Some(Ok(diff)) = &self.diff {
            if !diff.unified.text.is_empty() {
                self.clipboard.write_text(&diff.unified.text, cx);
                self.overlays.toast(ToastSpec::success("Diff copied"), cx);
            }
        }
    }

    fn mark(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.selection.filter(|_| !self.writing) else {
            return;
        };
        let work = self.port.mark(self.profile.clone(), id);
        self.run_write(
            work,
            "Marked known-good",
            "Could not mark this revision known-good",
            None,
            cx,
        );
    }

    fn confirm_restore(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.selection.filter(|_| !self.writing) else {
            return;
        };
        let name = one_line(&self.profile, 80);
        let spec = ConfirmSpec::destructive(
            "Restore this configuration snapshot?",
            &format!(
                "Restore revision #{id} for ‘{name}’? This replaces the current configuration."
            ),
            "Restore snapshot",
        )
        .cancel_label("Keep current config");
        let weak = cx.weak_entity();
        let opened = self
            .overlays
            .confirm_then(spec, cx, move |confirmed, _, cx| {
                if confirmed {
                    _ = weak.update(cx, |panel, cx| panel.restore(id, cx));
                }
            });
        if opened.is_none() {
            self.overlays
                .toast(ToastSpec::error("Close the open dialog first."), cx);
        }
    }

    fn restore(&mut self, id: i64, cx: &mut Context<Self>) {
        if self.writing {
            return;
        }
        let Some(finish) = (self.begin_restore)(&self.profile, cx) else {
            self.overlays.toast(
                ToastSpec::error("The profile changed. Reopen history before restoring."),
                cx,
            );
            return;
        };
        let work = self.port.restore(self.profile.clone(), id);
        self.run_write(
            work,
            "Configuration restored",
            "Could not restore this revision",
            Some(finish),
            cx,
        );
    }

    fn run_write(
        &mut self,
        work: LocalFuture<Result<(), ServiceError>>,
        success: &'static str,
        error: &'static str,
        finish_restore: Option<FinishRestore>,
        cx: &mut Context<Self>,
    ) {
        self.writing = true;
        cx.notify();
        // Keep completion and the shell notification alive if the user closes
        // history while the write is running.
        let keep_alive = cx.entity();
        call(cx, work, move |panel: &mut Self, result, cx| {
            if let Some(finish) = finish_restore {
                finish(cx);
            }
            panel.writing = false;
            let toast = match result {
                Ok(()) => {
                    panel.reload(cx);
                    ToastSpec::success(success)
                }
                Err(_) => ToastSpec::error(error),
            };
            panel.overlays.toast(toast, cx);
            cx.notify();
            drop(keep_alive);
        })
        .detach();
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests;
