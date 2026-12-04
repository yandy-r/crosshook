//! Storage Health (Classic `PrefixStorageHealthSection`): scan, select
//! cleanup targets, confirm, clean up, and the cleanup history.
//!
//! State lives in [`PrefixStorageModel`]; this module draws it. Every
//! control is a focusable on the content zone (controller-navigable), the
//! cleanup confirmation is a destructive overlay dialog focused on Cancel
//! (B / Escape closes it, answering no), and the prefix table is a culled
//! [`VirtualList`] so a long scan stays cheap to draw.

mod confirm;
mod history;
mod prefixes;

pub use prefixes::ROW_HEIGHT;
#[cfg(test)]
pub use prefixes::SORT_ID;

use crosshook_view_model::settings::prefix_storage::{
    CleanupOutcome, History, PrefixStorageModel, ScanPhase, StorageIntent, StorageScan,
    MAX_CLEANUP_TARGETS,
};
use crosshook_view_model::settings::SettingsSection;
use crosshook_widgets::focus::{A11y, FocusId, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::overlay::ToastSpec;
use crosshook_widgets::theme::styles::{self, ButtonVariant, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, AnyElement, Context, IntoElement as _, ParentElement as _, SharedString, Styled as _,
    Window,
};

use super::SettingsScreen;
use crate::bridge::dispatch_observed;
use crate::format::{format_bytes, format_timestamp};

/// Focus ids of the section's controls.
pub const SCAN_ID: &str = "settings.storage.scan";
pub const CANCEL_SCAN_ID: &str = "settings.storage.cancel-scan";
pub const SELECT_ALL_ID: &str = "settings.storage.select-all";
pub const CLEAR_ID: &str = "settings.storage.clear";
pub const REMOVE_ID: &str = "settings.storage.remove";

/// Focus id of the `index`-th cleanup target checkbox.
pub fn target_focus_id(index: usize) -> String {
    format!("settings.storage.target.{index}")
}

fn bytes(value: u64) -> String {
    format_bytes(value as f64)
}

impl SettingsScreen {
    /// Reduces a Storage Health intent and runs its effects; opens the
    /// cleanup confirmation when the model asks for one. Without a host the
    /// section is unavailable and nothing runs.
    pub fn storage_send(&mut self, intent: StorageIntent, cx: &mut Context<Self>) {
        let Some(runner) = self.storage.clone() else {
            return;
        };
        dispatch_observed(
            self,
            intent,
            |view: &mut SettingsScreen| &mut view.storage_vm,
            SettingsScreen::open_storage_confirm,
            &runner,
            cx,
        );
    }

    /// Opens the cleanup confirmation once per request. Every way it closes
    /// answers the model; only an armed Delete answers yes.
    fn open_storage_confirm(&mut self, cx: &mut Context<Self>) {
        let Some(request) = self.storage_vm.confirm() else {
            return;
        };
        if request.seq == self.storage_confirm_shown {
            return;
        }
        self.storage_confirm_shown = request.seq;
        let spec = confirm::spec(request);
        let me = cx.entity().downgrade();
        let answer_me = me.clone();
        let opened = self
            .overlays
            .confirm_then(spec, cx, move |confirmed, _, cx| {
                answer_me
                    .update(cx, |view, cx| {
                        view.storage_send(StorageIntent::AnswerCleanup(confirmed), cx);
                    })
                    .ok();
            });
        if opened.is_none() {
            // The overlay stack is full: nothing was shown, so nothing is confirmed.
            self.overlays.toast(
                ToastSpec::error("Could not open the confirmation")
                    .body("Close the open dialogs and try again. Nothing was deleted."),
                cx,
            );
            cx.defer(move |cx| {
                me.update(cx, |view, cx| {
                    view.storage_send(StorageIntent::AnswerCleanup(false), cx);
                })
                .ok();
            });
        }
    }

    /// The model (tests).
    pub fn storage_model(&self) -> &PrefixStorageModel {
        &self.storage_vm
    }

    pub(super) fn prefix_storage_section(
        &mut self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.storage.is_none() {
            let rows = vec![muted(
                theme,
                "Prefix storage health is unavailable in this build.",
            )];
            return self.section_card(
                theme,
                "Prefix Storage Health",
                SettingsSection::StorageHealth,
                focus,
                window,
                cx,
                rows,
            );
        }
        // First show loads the history (like the page's `start`); the model
        // ignores repeats.
        if self.storage_vm.history() == &History::NotLoaded {
            self.storage_send(StorageIntent::Mount, cx);
        }
        let mut rows = vec![muted(
            theme,
            "Scans are local-only. Cleanup is always manual, confirmation-gated, and limited to CrossHook-managed prefix paths.",
        )];
        if self.storage_vm.history_unavailable() {
            rows.push(warning(
                theme,
                "Cleanup history is unavailable (metadata database offline). Scanning and cleanup still work, but cleanups are not recorded.",
            ));
        }
        rows.push(self.scan_controls(theme, focus, window, cx));
        if let Some(error) = self.storage_vm.error() {
            rows.push(danger(theme, error.to_owned()));
        }
        if let Some(notice) = self.storage_vm.notice() {
            rows.push(muted(theme, notice.to_owned()));
        }
        let scan_facts = self.storage_vm.scan().map(|scan| {
            (
                summary_line(
                    theme,
                    &self.locale,
                    scan,
                    self.storage_vm.reclaimable_bytes(),
                ),
                scan.inventory_incomplete,
            )
        });
        let outcome = self
            .storage_vm
            .outcome()
            .map(|outcome| outcome_block(theme, outcome));
        match scan_facts {
            Some((summary, incomplete)) => {
                rows.push(summary);
                if incomplete {
                    rows.push(warning(
                        theme,
                        "Some profiles could not be read, so orphan detection may be incomplete.",
                    ));
                }
                rows.push(self.targets_block(theme, focus, window, cx));
                rows.extend(outcome);
                rows.push(self.prefixes_block(theme, focus, window, cx));
            }
            None => {
                rows.extend(outcome);
                rows.push(muted(
                    theme,
                    "Run a scan to view prefix sizes and cleanup targets.",
                ));
            }
        }
        rows.push(history::block(
            theme,
            &self.locale,
            self.storage_vm.history(),
        ));
        self.section_card(
            theme,
            "Prefix Storage Health",
            SettingsSection::StorageHealth,
            focus,
            window,
            cx,
            rows,
        )
    }

    fn scan_controls(
        &mut self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let phase = self.storage_vm.phase();
        let busy = self.storage_vm.is_busy();
        let label = match phase {
            ScanPhase::Scanning => "Scanning…",
            ScanPhase::Cancelling => "Cancelling…",
            ScanPhase::Idle if self.storage_vm.is_cleaning() => "Cleaning…",
            ScanPhase::Idle if self.storage_vm.scan().is_some() => "Refresh Scan",
            ScanPhase::Idle => "Run Scan",
        };
        let scan = self.screen_button(
            SCAN_ID.to_owned(),
            label.to_owned(),
            ButtonVariant::Secondary,
            !busy,
            |view, cx| view.storage_send(StorageIntent::Scan, cx),
            focus,
            window,
            cx,
        );
        let mut row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(theme.spacing(8.0))
            .child(scan);
        if phase == ScanPhase::Scanning {
            row = row.child(self.screen_button(
                CANCEL_SCAN_ID.to_owned(),
                "Cancel scan".to_owned(),
                ButtonVariant::Ghost,
                true,
                |view, cx| view.storage_send(StorageIntent::CancelScan, cx),
                focus,
                window,
                cx,
            ));
        }
        row.into_any_element()
    }

    fn targets_block(
        &mut self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let targets = self.storage_vm.targets().to_vec();
        let mut block = div().flex().flex_col().gap(theme.spacing(6.0)).child(
            styles::text(theme, TextRole::Eyebrow)
                .apply(div())
                .child("CLEANUP TARGETS"),
        );
        if targets.is_empty() {
            return block
                .child(muted(
                    theme,
                    "Nothing to clean up: no orphan prefixes or stale staged trainers.",
                ))
                .into_any_element();
        }
        let busy = self.storage_vm.is_busy();
        let selected_count = self.storage_vm.selected_targets().len();
        let remove_label = format!(
            "Remove selected ({selected_count}, {})",
            bytes(self.storage_vm.selected_bytes())
        );
        let actions = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(theme.spacing(8.0))
            .child(self.screen_button(
                SELECT_ALL_ID.to_owned(),
                if targets.len() > MAX_CLEANUP_TARGETS {
                    format!("Select largest {MAX_CLEANUP_TARGETS}")
                } else {
                    "Select all".to_owned()
                },
                ButtonVariant::Ghost,
                !busy,
                |view, cx| view.storage_send(StorageIntent::SelectAll, cx),
                focus,
                window,
                cx,
            ))
            .child(self.screen_button(
                CLEAR_ID.to_owned(),
                "Clear selection".to_owned(),
                ButtonVariant::Ghost,
                !busy && selected_count > 0,
                |view, cx| view.storage_send(StorageIntent::ClearSelection, cx),
                focus,
                window,
                cx,
            ))
            .child(self.screen_button(
                REMOVE_ID.to_owned(),
                remove_label,
                ButtonVariant::Warning,
                self.storage_vm.can_request_cleanup(),
                |view, cx| view.storage_send(StorageIntent::RequestCleanup, cx),
                focus,
                window,
                cx,
            ));
        block = block.child(actions);
        if self.storage_vm.selection_too_large() {
            block = block.child(warning(
                theme,
                format!("Select at most {MAX_CLEANUP_TARGETS} items per cleanup so the confirmation can list each one."),
            ));
        }
        for (index, target) in targets.iter().enumerate() {
            let checked = self.storage_vm.is_selected(&target.target_path);
            let mut text = format!(
                "{} — {}, {}",
                target.display,
                target.kind.label(),
                bytes(target.bytes)
            );
            if self.storage_vm.is_covered(target) {
                text.push_str(" (deleted with its orphan prefix)");
            }
            let face = div()
                .flex()
                .items_center()
                .gap(theme.spacing(8.0))
                .child(
                    div()
                        .text_color(theme.color(ColorToken::AccentStrong))
                        .child(if checked { "☑" } else { "☐" }),
                )
                .child(
                    styles::text(theme, TextRole::Mono)
                        .apply(div())
                        .flex_1()
                        .min_w_0()
                        .child(SharedString::from(text.clone())),
                );
            let path = target.target_path.clone();
            let view = cx.weak_entity();
            let control = Focusable::new(
                FocusId::from(target_focus_id(index)),
                Zone::Content,
                A11y::new(Role::Checkbox, text).checked(checked),
                face,
            )
            .disabled(busy)
            .on_activate(move |_, cx| {
                let path = path.clone();
                view.update(cx, |view, cx| {
                    view.storage_send(StorageIntent::ToggleTarget(path), cx);
                })
                .ok();
            })
            .build(focus, window, cx);
            block = block.child(control);
        }
        block.into_any_element()
    }
}

fn summary_line(
    theme: &Theme,
    locale: &crate::format::FormatLocale,
    scan: &StorageScan,
    reclaimable: u64,
) -> AnyElement {
    styles::text(theme, TextRole::Caption)
        .apply(div())
        .child(SharedString::from(format!(
            "Last scan: {} · Prefixes: {} · Orphans: {} · Stale staged: {} · Reclaimable: {}",
            format_timestamp(Some(&scan.scanned_at), locale),
            scan.prefixes.len(),
            scan.orphan_count(),
            scan.stale_count(),
            bytes(reclaimable)
        )))
        .into_any_element()
}

fn outcome_block(theme: &Theme, outcome: &CleanupOutcome) -> AnyElement {
    let mut block = div().flex().flex_col().gap(theme.spacing(4.0)).child(
        styles::text(theme, TextRole::Body)
            .apply(div())
            .child(SharedString::from(format!(
                "Cleanup result: deleted {}, skipped {}, freed {}.",
                outcome.deleted,
                outcome.skipped.len(),
                bytes(outcome.reclaimed_bytes)
            ))),
    );
    for skip in &outcome.skipped {
        block = block.child(muted(
            theme,
            format!("Skipped ({}): {}", skip.reason, skip.display),
        ));
    }
    block.into_any_element()
}

pub(super) fn muted(theme: &Theme, text: impl Into<SharedString>) -> AnyElement {
    styles::text(theme, TextRole::Muted)
        .apply(div())
        .child(text.into())
        .into_any_element()
}

fn warning(theme: &Theme, text: impl Into<SharedString>) -> AnyElement {
    div()
        .text_color(theme.color(ColorToken::Warning))
        .child(text.into())
        .into_any_element()
}

pub(super) fn danger(theme: &Theme, text: impl Into<SharedString>) -> AnyElement {
    div()
        .text_color(theme.color(ColorToken::Danger))
        .child(text.into())
        .into_any_element()
}
