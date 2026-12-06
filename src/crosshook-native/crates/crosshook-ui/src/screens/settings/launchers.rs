//! Manage Launchers (Classic `ManageLaunchersSection`): the exported
//! launchers on disk with their stale flags, Refresh, per-row Re-export
//! (stale rows only) and Delete, and the bulk "Re-export stale" and
//! "Delete all".
//!
//! State lives in [`LaunchersModel`]. Deletes open a destructive confirm
//! dialog naming the launchers (focus opens on Cancel; B / Escape answers
//! no), replacing Classic's inline Confirm/Cancel swap. Finished operations
//! post a toast on the window's notification queue; a failure also stays
//! on the section, like Classic's inline error.

use crosshook_view_model::settings::launchers::{
    DeleteConfirm, LauncherRow, LaunchersIntent, LaunchersModel, ListPhase, Notice, OpKind,
};
use crosshook_view_model::settings::SettingsSection;
use crosshook_widgets::focus::{FocusId, FocusLayer};
use crosshook_widgets::overlay::{ConfirmSpec, ToastSpec};
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{self, ButtonVariant, TextRole, Tone};
use crosshook_widgets::theme::{LengthToken, Theme};
use gpui::{
    div, AnyElement, App, Context, InteractiveElement as _, IntoElement as _, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window,
};

use super::prefix_storage::{danger, muted};
use super::SettingsScreen;
use crate::bridge::dispatch_observed;

/// Focus ids of the section's controls.
pub const REFRESH_ID: &str = "settings.launchers.refresh";
pub const REEXPORT_STALE_ID: &str = "settings.launchers.reexport-stale";
pub const DELETE_ALL_ID: &str = "settings.launchers.delete-all";

/// Focus id of a row's Re-export button.
pub fn reexport_focus_id(slug: &str) -> String {
    format!("settings.launchers.reexport.{slug}")
}

const ROW_DELETE_PREFIX: &str = "settings.launchers.delete.";

/// Focus id of a row's Delete button.
pub fn delete_focus_id(slug: &str) -> String {
    format!("{ROW_DELETE_PREFIX}{slug}")
}

/// Longest name listed in the confirm dialog (characters).
const NAME_CHARS: usize = 80;

impl SettingsScreen {
    /// Reduces a Manage Launchers intent and runs its effects; opens the
    /// delete confirmation and posts notices when the model asks. Without a
    /// host the section is unavailable and nothing runs.
    pub fn launchers_send(&mut self, intent: LaunchersIntent, cx: &mut Context<Self>) {
        let Some(runner) = self.launchers.clone() else {
            return;
        };
        dispatch_observed(
            self,
            intent,
            |view: &mut SettingsScreen| &mut view.launchers_vm,
            SettingsScreen::observe_launchers,
            &runner,
            cx,
        );
    }

    /// The model (tests).
    pub fn launchers_model(&self) -> &LaunchersModel {
        &self.launchers_vm
    }

    fn observe_launchers(&mut self, cx: &mut Context<Self>) {
        if let Some(notice) = self.launchers_vm.notice() {
            if notice.seq != self.launchers_notice_shown {
                self.launchers_notice_shown = notice.seq;
                self.overlays.toast(toast(notice), cx);
            }
        }
        let Some(request) = self.launchers_vm.confirm() else {
            return;
        };
        if request.seq == self.launchers_confirm_shown {
            return;
        }
        self.launchers_confirm_shown = request.seq;
        let me = cx.entity().downgrade();
        let answer_me = me.clone();
        let opened =
            self.overlays
                .confirm_then(confirm_spec(request), cx, move |confirmed, _, cx| {
                    answer_me
                        .update(cx, |view, cx| {
                            view.launchers_send(LaunchersIntent::AnswerDelete(confirmed), cx);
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
                    view.launchers_send(LaunchersIntent::AnswerDelete(false), cx);
                })
                .ok();
            });
        }
    }

    pub(super) fn launchers_section(
        &mut self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let title = "Manage Launchers";
        let section = SettingsSection::ManageLaunchers;
        if self.launchers.is_none() {
            let rows = vec![muted(
                theme,
                "Launcher management is unavailable in this build.",
            )];
            return self.section_card(theme, title, section, focus, window, cx, rows);
        }
        self.restore_launcher_focus(focus, window, cx);
        let mut rows = vec![muted(
            theme,
            "Trainer launcher scripts and desktop entries exported from your profiles. A stale launcher no longer matches its profile; re-export it to update the files.",
        )];
        rows.push(self.launcher_toolbar(theme, focus, window, cx));
        if let Some(error) = self.launchers_vm.error() {
            rows.push(danger(theme, error.to_owned()));
        }
        let launchers = self.launchers_vm.rows().to_vec();
        if launchers.is_empty() && self.launchers_vm.phase() == ListPhase::Ready {
            rows.push(muted(theme, "No exported launchers on disk."));
        }
        for launcher in &launchers {
            rows.push(self.launcher_row(theme, launcher, focus, window, cx));
        }
        self.section_card(theme, title, section, focus, window, cx, rows)
    }

    fn restore_launcher_focus(
        &mut self,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut App,
    ) {
        let rows = self.launchers_vm.rows();
        if self.launchers_vm.idle() {
            let target = match focus.zones().focused().map(FocusId::as_str) {
                Some(DELETE_ALL_ID) if rows.is_empty() => Some(REFRESH_ID.to_owned()),
                Some(id) => id
                    .strip_prefix(ROW_DELETE_PREFIX)
                    .filter(|slug| !rows.iter().any(|row| row.slug == *slug))
                    .and_then(|slug| self.launcher_row_order.iter().position(|old| old == slug))
                    .map(|index| {
                        let next = self.launcher_row_order[index + 1..].iter();
                        let previous = self.launcher_row_order[..index].iter().rev();
                        next.chain(previous)
                            .find(|slug| rows.iter().any(|row| &row.slug == *slug))
                            .map_or_else(|| REFRESH_ID.to_owned(), |slug| delete_focus_id(slug))
                    }),
                None => None,
            };
            if let Some(target) = target {
                focus.request_focus_and_reveal(target.into());
                // Delete all remains drawn and can still hold focus while disabled.
                window.defer(cx, |window, _| window.refresh());
            }
        }
        if rows
            .iter()
            .map(|row| &row.slug)
            .ne(self.launcher_row_order.iter())
        {
            self.launcher_row_order = rows.iter().map(|row| row.slug.clone()).collect();
        }
    }

    fn launcher_toolbar(
        &mut self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let vm = &self.launchers_vm;
        let count = vm.rows().len();
        let stale = vm.stale_count();
        let idle = vm.idle();
        let listing = vm.is_listing();
        const COUNT_ID: &str = "settings.launchers.count";
        let summary = SharedString::from(format!(
            "{count} launcher{} on disk",
            if count == 1 { "" } else { "s" }
        ));
        let count_line = styles::text(theme, TextRole::Caption)
            .apply(div())
            .id(COUNT_ID)
            .role(gpui::Role::Status)
            .aria_label(summary.clone())
            .flex_1()
            .child(summary);
        #[cfg(any(test, feature = "test-support"))]
        crosshook_widgets::a11y::snapshot::record_element(
            COUNT_ID.to_owned(),
            None,
            &count_line,
            false,
            cx,
        );
        let refresh_label = if listing { "Refreshing…" } else { "Refresh" };
        let reexporting_all =
            matches!(vm.busy(), Some((OpKind::Reexport, slugs)) if slugs.len() > 1);
        let deleting_all = matches!(vm.busy(), Some((OpKind::Delete, slugs)) if slugs.len() > 1);
        let reexport_label = if reexporting_all {
            "Re-exporting…".to_owned()
        } else {
            format!("Re-export stale ({stale})")
        };
        let delete_label = if deleting_all {
            "Deleting…"
        } else {
            "Delete all"
        };
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(theme.spacing(8.0))
            .child(count_line)
            .child(self.screen_button(
                REFRESH_ID.to_owned(),
                refresh_label.to_owned(),
                ButtonVariant::Ghost,
                !listing && self.launchers_vm.busy().is_none(),
                |view, cx| view.launchers_send(LaunchersIntent::Refresh, cx),
                focus,
                window,
                cx,
            ))
            .child(self.screen_button(
                REEXPORT_STALE_ID.to_owned(),
                reexport_label,
                ButtonVariant::Secondary,
                idle && stale > 0,
                |view, cx| view.launchers_send(LaunchersIntent::ReexportStale, cx),
                focus,
                window,
                cx,
            ))
            .child(self.screen_button(
                DELETE_ALL_ID.to_owned(),
                delete_label.to_owned(),
                ButtonVariant::Danger,
                idle && count > 0,
                |view, cx| view.launchers_send(LaunchersIntent::RequestDeleteAll, cx),
                focus,
                window,
                cx,
            ))
            .into_any_element()
    }

    fn launcher_row(
        &mut self,
        theme: &Theme,
        launcher: &LauncherRow,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let vm = &self.launchers_vm;
        let idle = vm.idle();
        let running = vm.busy_on(&launcher.slug);
        let row_id = format!("settings.launchers.row.{}", launcher.slug);
        let display_name = one_line(&launcher.display_name, 120);
        let accessible_name = if display_name.trim().is_empty() {
            launcher.slug.as_str()
        } else {
            &display_name
        };
        let mut label = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(theme.spacing(8.0))
            .child(
                styles::text(theme, TextRole::Body)
                    .apply(div())
                    .child(SharedString::from(display_name.clone())),
            );
        if launcher.is_stale {
            label = label.child(stale_chip(theme, &launcher.slug, &row_id, cx));
        }
        let paths = [
            launcher.script.as_deref(),
            launcher.desktop_entry.as_deref(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" | ");
        let description = if paths.is_empty() {
            format!("Slug: {}.", launcher.slug)
        } else {
            format!("Slug: {}. {paths}", launcher.slug)
        };
        let info = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(theme.spacing(2.0))
            .child(label)
            .child(
                styles::text(theme, TextRole::Caption)
                    .apply(div())
                    .child(SharedString::from(launcher.slug.clone())),
            )
            .child(
                styles::text(theme, TextRole::Mono)
                    .apply(div())
                    .child(SharedString::from(paths)),
            );
        let mut actions = div().flex().items_center().gap(theme.spacing(8.0));
        if launcher.is_stale {
            let slug = launcher.slug.clone();
            let label = if running == Some(OpKind::Reexport) {
                "Re-exporting…"
            } else {
                "Re-export"
            };
            actions = actions.child(self.screen_button(
                reexport_focus_id(&launcher.slug),
                label.to_owned(),
                ButtonVariant::Secondary,
                idle,
                move |view, cx| view.launchers_send(LaunchersIntent::Reexport(slug.clone()), cx),
                focus,
                window,
                cx,
            ));
        }
        let slug = launcher.slug.clone();
        let (label, delete_name) = if running == Some(OpKind::Delete) {
            ("Deleting…", format!("Deleting {accessible_name}…"))
        } else {
            ("Delete", format!("Delete {accessible_name}"))
        };
        actions = actions.child(self.screen_button_named(
            delete_focus_id(&launcher.slug),
            label.to_owned(),
            delete_name,
            ButtonVariant::Ghost,
            idle,
            move |view, cx| view.launchers_send(LaunchersIntent::RequestDelete(slug.clone()), cx),
            focus,
            window,
            cx,
        ));
        let row = styles::surface(theme, styles::SurfaceKind::Inset)
            .apply(div())
            .id(SharedString::from(row_id.clone()))
            .role(gpui::Role::Group)
            .aria_label(accessible_name.to_owned())
            .aria_description(description)
            .flex()
            .flex_wrap()
            .items_center()
            .gap(theme.spacing(12.0))
            .p(theme.spacing(8.0))
            .child(info)
            .child(actions);
        #[cfg(any(test, feature = "test-support"))]
        crosshook_widgets::a11y::snapshot::record_element(row_id, None, &row, false, cx);
        row.into_any_element()
    }
}

fn stale_chip(theme: &Theme, slug: &str, row_id: &str, cx: &App) -> AnyElement {
    let id = format!("settings.launchers.stale.{slug}");
    let chip = styles::tone(theme, Tone::Warning)
        .apply(styles::text(theme, TextRole::Caption).apply(div()))
        .id(SharedString::from(id.clone()))
        .role(gpui::Role::Status)
        .aria_label("Stale")
        .border(theme.scaled(1.0))
        .rounded(theme.length(LengthToken::RadiusMd))
        .px(theme.spacing(8.0))
        .py(theme.spacing(2.0))
        .child("Stale");
    #[cfg(any(test, feature = "test-support"))]
    crosshook_widgets::a11y::snapshot::record_element(
        id,
        Some(row_id.to_owned()),
        &chip,
        false,
        cx,
    );
    #[cfg(not(any(test, feature = "test-support")))]
    let _ = (row_id, cx);
    chip.into_any_element()
}

/// The destructive confirm for `request`, naming every launcher by display
/// name (never by path; dialogs stay path-free).
pub fn confirm_spec(request: &DeleteConfirm) -> ConfirmSpec {
    let count = request.targets.len();
    let (title, body) = if let [(_, name)] = request.targets.as_slice() {
        (
            "Delete launcher?".to_owned(),
            format!(
                "This deletes the launcher script and desktop entry of ‘{}’. Files CrossHook did not write are kept. The profile is not changed.",
                one_line(name, NAME_CHARS)
            ),
        )
    } else {
        (
            format!("Delete {count} launchers?"),
            format!(
                "This deletes the launcher scripts and desktop entries of {count} launchers. Files CrossHook did not write are kept. Profiles are not changed."
            ),
        )
    };
    let spec = ConfirmSpec::destructive(&title, &body, "Delete");
    if count > 1 {
        let names: Vec<String> = request
            .targets
            .iter()
            .map(|(_, name)| format!("• {}", one_line(name, NAME_CHARS)))
            .collect();
        spec.details(&names.join("  "))
    } else {
        spec
    }
}

fn toast(notice: &Notice) -> ToastSpec {
    let spec = if notice.failed {
        ToastSpec::error(notice.title.clone())
    } else {
        ToastSpec::success(notice.title.clone())
    };
    match &notice.body {
        Some(body) => spec.body(body.clone()),
        None => spec,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(names: &[&str]) -> DeleteConfirm {
        DeleteConfirm {
            targets: names
                .iter()
                .map(|name| (name.to_lowercase(), (*name).to_owned()))
                .collect(),
            seq: 1,
        }
    }

    #[test]
    fn one_delete_names_the_launcher_and_no_path() {
        let spec = confirm_spec(&request(&["Elden Ring - Trainer"]));
        assert!(spec.destructive);
        assert_eq!(spec.title, "Delete launcher?");
        assert!(spec.body.contains("‘Elden Ring - Trainer’"));
        assert!(!spec.body.contains('/'));
        assert_eq!(spec.details, None);
    }

    #[test]
    fn bulk_delete_lists_every_name() {
        let spec = confirm_spec(&request(&["A - Trainer", "B - Trainer"]));
        assert_eq!(spec.title, "Delete 2 launchers?");
        let details = spec.details.expect("details");
        assert!(details.contains("• A - Trainer") && details.contains("• B - Trainer"));
    }
}
