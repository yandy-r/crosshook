//! Manage Launchers (M4-08) through the shell, driven like a keyboard or
//! controller user: the list with stale flags, Re-export, Delete behind the
//! confirm dialog (Cancel, Escape and B delete nothing), the bulk actions,
//! and the toasts that follow.

use std::future::ready;

use crosshook_view_model::settings::launchers::{
    BatchReport, LauncherRow, LaunchersEffect, LaunchersIntent, LaunchersModel,
};
use crosshook_view_model::settings::SettingsSection;
use crosshook_widgets::a11y::snapshot;
use crosshook_widgets::focus::FocusId;
use crosshook_widgets::overlay::DismissOverlayBack;
use gpui::{Entity, TestAppContext, VisualTestContext};

use super::launchers::{
    delete_focus_id, reexport_focus_id, DELETE_ALL_ID, REEXPORT_STALE_ID, REFRESH_ID,
};
use super::nav_focus_id;
use super::tests::{depth, open, page, press, Shared};
use super::tests_traversal::{name_of, names};
use crate::bridge::{EffectRunner, LocalFuture};
use crate::shell::Shell;

/// Lists `log.launchers`; re-exports clear the stale flag and deletes
/// remove the rows, like the service.
pub(super) struct FakeLaunchers(pub(super) Shared);

impl EffectRunner<LaunchersModel> for FakeLaunchers {
    fn run(&self, effect: LaunchersEffect) -> LocalFuture<Option<LaunchersIntent>> {
        let mut log = self.0.borrow_mut();
        log.launcher_effects.push(effect.clone());
        let answer = match effect {
            LaunchersEffect::List => {
                let listed = LaunchersIntent::Listed(Ok(log.launchers.clone()));
                if let Some(pending) = log.pending_launcher_list.take() {
                    return Box::pin(async move {
                        pending.await.expect("complete the test listing");
                        Some(listed)
                    });
                }
                listed
            }
            LaunchersEffect::Reexport(slugs) => {
                for row in &mut log.launchers {
                    if slugs.contains(&row.slug) {
                        row.is_stale = false;
                    }
                }
                LaunchersIntent::Finished(BatchReport {
                    done: slugs,
                    ..BatchReport::default()
                })
            }
            LaunchersEffect::Delete(slugs) => {
                log.launchers.retain(|row| !slugs.contains(&row.slug));
                LaunchersIntent::Finished(BatchReport {
                    done: slugs,
                    ..BatchReport::default()
                })
            }
        };
        Box::pin(ready(Some(answer)))
    }
}

fn row(slug: &str, name: &str, is_stale: bool) -> LauncherRow {
    LauncherRow {
        slug: slug.into(),
        display_name: name.into(),
        script: Some(format!(
            "$HOME/.local/share/crosshook/launchers/{slug}-trainer.sh"
        )),
        desktop_entry: Some(format!(
            "$HOME/.local/share/applications/crosshook-{slug}-trainer.desktop"
        )),
        is_stale,
    }
}

fn open_listed(cx: &mut TestAppContext) -> (Entity<Shell>, &mut VisualTestContext, Shared) {
    let (view, cx, log) = open(cx, SettingsSection::General);
    log.borrow_mut().launchers = vec![
        row("elden-ring", "Elden Ring - Trainer", true),
        row("orphan", "Orphan - Trainer", false),
    ];
    view.update_in(cx, |shell, window, cx| {
        shell.navigate_to_settings_section(SettingsSection::ManageLaunchers, window, cx);
    });
    cx.run_until_parked();
    (view, cx, log)
}

fn mutations(log: &Shared) -> Vec<LaunchersEffect> {
    log.borrow()
        .launcher_effects
        .iter()
        .filter(|effect| !matches!(effect, LaunchersEffect::List))
        .cloned()
        .collect()
}

fn drawn(view: &Entity<Shell>, cx: &mut VisualTestContext, id: impl Into<FocusId>) -> bool {
    let id = id.into();
    view.update_in(cx, |shell, window, cx| shell.focus_control(&id, window, cx))
}

fn focused(view: &Entity<Shell>, cx: &mut VisualTestContext) -> Option<String> {
    view.read_with(cx, |shell, _| {
        shell.focus().zones().focused().map(ToString::to_string)
    })
}

#[gpui::test]
fn gamepad_back_from_a_launcher_returns_to_its_section_entry(cx: &mut TestAppContext) {
    let (view, cx, _) = open_listed(cx);
    assert!(drawn(&view, cx, delete_focus_id("elden-ring")));
    cx.dispatch_action(DismissOverlayBack);
    cx.run_until_parked();
    assert_eq!(
        focused(&view, cx),
        Some(nav_focus_id(SettingsSection::ManageLaunchers))
    );
    assert_eq!(
        page(&view, cx).read_with(cx, |s, _| s.view_model().section()),
        SettingsSection::ManageLaunchers,
    );
}

#[gpui::test]
fn reopening_manage_launchers_refreshes_the_rows_for_delete_all(cx: &mut TestAppContext) {
    let (view, cx, log) = open_listed(cx);
    press(&view, cx, nav_focus_id(SettingsSection::General));
    log.borrow_mut()
        .launchers
        .push(row("new", "New launcher", false));
    press(&view, cx, nav_focus_id(SettingsSection::ManageLaunchers));
    press(&view, cx, DELETE_ALL_ID);
    let targets = page(&view, cx).read_with(cx, |s, _| {
        s.launchers_model().confirm().unwrap().targets.clone()
    });
    assert_eq!(targets.len(), 3);
    assert!(targets.iter().any(|(slug, _)| slug == "new"));
}

#[gpui::test]
fn reopening_manage_launchers_queues_a_read_after_an_older_list(cx: &mut TestAppContext) {
    let (view, cx, log) = open_listed(cx);
    let (complete, pending) = tokio::sync::oneshot::channel();
    log.borrow_mut().pending_launcher_list = Some(pending);
    press(&view, cx, REFRESH_ID);

    press(&view, cx, nav_focus_id(SettingsSection::General));
    log.borrow_mut()
        .launchers
        .push(row("new", "New launcher", false));
    press(&view, cx, nav_focus_id(SettingsSection::ManageLaunchers));

    complete.send(()).unwrap();
    cx.run_until_parked();
    press(&view, cx, DELETE_ALL_ID);
    let targets = page(&view, cx).read_with(cx, |s, _| {
        s.launchers_model().confirm().unwrap().targets.clone()
    });
    assert!(targets.iter().any(|(slug, _)| slug == "new"));
}

#[gpui::test]
fn the_section_lists_launchers_with_stale_flags_and_re_export_only_on_stale_rows(
    cx: &mut TestAppContext,
) {
    let (view, cx, log) = open_listed(cx);
    assert_eq!(
        log.borrow().launcher_effects,
        [LaunchersEffect::List],
        "showing the section lists once"
    );
    let rows = page(&view, cx).read_with(cx, |s, _| s.launchers_model().rows().to_vec());
    assert_eq!(rows.len(), 2);
    assert!(drawn(&view, cx, reexport_focus_id("elden-ring")));
    // The orphan is listed without a flag and cannot be re-exported (Classic).
    assert!(!drawn(&view, cx, reexport_focus_id("orphan")));
    assert!(drawn(&view, cx, delete_focus_id("orphan")));

    press(&view, cx, reexport_focus_id("elden-ring"));
    assert_eq!(
        mutations(&log),
        [LaunchersEffect::Reexport(vec!["elden-ring".into()])]
    );
    // The list is refreshed after the change and the stale flag is gone.
    let (stale, toasts) = page(&view, cx).read_with(cx, |s, _| {
        (s.launchers_model().stale_count(), s.launchers_notice_shown)
    });
    assert_eq!(stale, 0);
    assert_eq!(toasts, 1, "the result is a toast");
    assert!(!drawn(&view, cx, reexport_focus_id("elden-ring")));

    press(&view, cx, REFRESH_ID);
    assert_eq!(
        log.borrow().launcher_effects.last(),
        Some(&LaunchersEffect::List)
    );
}

#[gpui::test]
fn delete_needs_the_confirm_and_cancel_escape_and_b_delete_nothing(cx: &mut TestAppContext) {
    let (view, cx, log) = open_listed(cx);
    let delete = delete_focus_id("elden-ring");

    press(&view, cx, delete.clone());
    assert_eq!(depth(&view, cx), 1, "the confirmation is open");
    cx.dispatch_action(DismissOverlayBack);
    cx.run_until_parked();
    assert_eq!(depth(&view, cx), 0);
    assert_eq!(focused(&view, cx).as_deref(), Some(delete.as_str()));

    press(&view, cx, delete.clone());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(depth(&view, cx), 0);

    press(&view, cx, delete.clone());
    // Focus opens on Cancel: Enter (A) answers no.
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(mutations(&log).is_empty(), "nothing was deleted");

    press(&view, cx, delete);
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.simulate_keystrokes("tab enter");
    cx.run_until_parked();
    assert_eq!(
        mutations(&log),
        [LaunchersEffect::Delete(vec!["elden-ring".into()])],
        "exactly the confirmed launcher"
    );
    let slugs: Vec<String> = page(&view, cx).read_with(cx, |s, _| {
        s.launchers_model()
            .rows()
            .iter()
            .map(|row| row.slug.clone())
            .collect()
    });
    assert_eq!(slugs, ["orphan"]);
    assert_eq!(focused(&view, cx), Some(delete_focus_id("orphan")));
}

#[gpui::test]
fn bulk_re_export_and_delete_all_cover_every_launcher(cx: &mut TestAppContext) {
    let (view, cx, log) = open_listed(cx);
    press(&view, cx, REEXPORT_STALE_ID);
    assert_eq!(
        mutations(&log),
        [LaunchersEffect::Reexport(vec!["elden-ring".into()])]
    );

    press(&view, cx, DELETE_ALL_ID);
    assert_eq!(depth(&view, cx), 1);
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.simulate_keystrokes("tab enter");
    cx.run_until_parked();
    assert_eq!(
        mutations(&log).last(),
        Some(&LaunchersEffect::Delete(vec![
            "elden-ring".into(),
            "orphan".into()
        ]))
    );
    let empty = page(&view, cx).read_with(cx, |s, _| s.launchers_model().rows().is_empty());
    assert!(empty);
    assert_eq!(focused(&view, cx).as_deref(), Some(REFRESH_ID));
    // Nothing left: the bulk actions are disabled.
    let names = {
        cx.update(|_, cx| cx.set_global(snapshot::Recorder::default()));
        names(cx)
    };
    assert_eq!(name_of(&names, REEXPORT_STALE_ID), "Re-export stale (0)");
}

#[gpui::test]
fn every_launcher_control_has_an_accessible_name(cx: &mut TestAppContext) {
    let (view, cx, _) = open_listed(cx);
    cx.update(|_, cx| cx.set_global(snapshot::Recorder::default()));
    let _ = drawn(&view, cx, REFRESH_ID);
    let names = names(cx);
    assert_eq!(name_of(&names, REFRESH_ID), "Refresh");
    assert_eq!(
        name_of(&names, "settings.launchers.count"),
        "2 launchers on disk"
    );
    assert_eq!(
        name_of(&names, "settings.launchers.row.elden-ring"),
        "Elden Ring - Trainer"
    );
    assert_eq!(
        name_of(&names, "settings.launchers.row.orphan"),
        "Orphan - Trainer"
    );
    assert_eq!(
        name_of(&names, "settings.launchers.stale.elden-ring"),
        "Stale"
    );
    assert_eq!(name_of(&names, REEXPORT_STALE_ID), "Re-export stale (1)");
    assert_eq!(name_of(&names, DELETE_ALL_ID), "Delete all");
    assert_eq!(
        name_of(&names, &reexport_focus_id("elden-ring")),
        "Re-export"
    );
    assert_eq!(
        name_of(&names, &delete_focus_id("elden-ring")),
        "Delete Elden Ring - Trainer"
    );
    assert_eq!(
        name_of(&names, &delete_focus_id("orphan")),
        "Delete Orphan - Trainer"
    );

    let (update, keys) = cx.update(|_, cx| snapshot::tree(cx));
    for (slug, description) in [
        (
            "elden-ring",
            "Slug: elden-ring. $HOME/.local/share/crosshook/launchers/elden-ring-trainer.sh | $HOME/.local/share/applications/crosshook-elden-ring-trainer.desktop",
        ),
        (
            "orphan",
            "Slug: orphan. $HOME/.local/share/crosshook/launchers/orphan-trainer.sh | $HOME/.local/share/applications/crosshook-orphan-trainer.desktop",
        ),
    ] {
        let key = format!("settings.launchers.row.{slug}");
        let id = keys
            .iter()
            .find_map(|(recorded, id)| (recorded == &key).then_some(*id))
            .unwrap_or_else(|| panic!("{key} was not recorded"));
        let node = update
            .nodes
            .iter()
            .find_map(|(node_id, node)| (*node_id == id).then_some(node))
            .expect("recorded launcher row");
        assert_eq!(node.description(), Some(description), "{key}");
    }
}
