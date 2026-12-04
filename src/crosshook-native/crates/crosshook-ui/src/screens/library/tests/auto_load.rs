//! The startup auto-load (YAN-3103, Classic `startup-report.spec.ts` › "auto-load selects
//! report.auto_load_profile"): the report's profile is selected once the list has loaded; a
//! name the library no longer holds, or one that arrives after the user picked a card, changes
//! nothing.

use std::rc::Rc;

use crosshook_view_model::library::{LibraryIntent, LoadState};
use gpui::{Entity, TestAppContext, VisualTestContext};
use tokio::sync::oneshot;

use super::{library_backend, open_host, screen, send, shell_host};
use crate::bridge::LocalFuture;
use crate::screens::library::AutoLoadFn;
use crate::shell::Shell;

/// Opens the Library with `read` as its startup auto-load.
fn with_auto_load(
    cx: &mut TestAppContext,
    read: AutoLoadFn,
) -> (Entity<Shell>, &mut VisualTestContext) {
    let (mut host, _harness) = shell_host(library_backend(), true);
    host.library.as_mut().expect("a library host").auto_load = Some(read);
    open_host(cx, host)
}

/// A read that answers `name` at once.
fn answers(name: Option<&str>) -> AutoLoadFn {
    let name = name.map(str::to_owned);
    Rc::new(move || -> LocalFuture<Option<String>> { Box::pin(std::future::ready(name.clone())) })
}

fn selected(view: &Entity<Shell>, cx: &mut VisualTestContext) -> Option<String> {
    screen(view, cx).read_with(cx, |s, _| s.view_model().selected_name().map(str::to_owned))
}

#[gpui::test]
fn the_reports_profile_is_selected_on_start(cx: &mut TestAppContext) {
    let (view, cx) = with_auto_load(cx, answers(Some("beta")));
    assert_eq!(selected(&view, cx).as_deref(), Some("beta"));
    let card = screen(&view, cx).read_with(cx, |s, _| {
        s.view_model().selected().map(|card| card.name.clone())
    });
    assert_eq!(card.as_deref(), Some("beta"), "the card itself is selected");
}

#[gpui::test]
fn a_missing_or_deleted_profile_is_ignored_without_an_error(cx: &mut TestAppContext) {
    let (view, cx) = with_auto_load(cx, answers(Some("deleted-game")));
    assert_eq!(selected(&view, cx), None, "no dangling selection");
    screen(&view, cx).read_with(cx, |s, _| {
        let vm = s.view_model();
        assert_eq!(vm.load_state(), LoadState::Loaded, "no load error");
        assert_eq!(vm.notices_after(0).count(), 0, "no notice or toast");
        assert_eq!(
            vm.visible_names().collect::<Vec<_>>(),
            ["alpha", "beta", "gamma"]
        );
    });
}

#[gpui::test]
fn no_auto_load_profile_selects_nothing(cx: &mut TestAppContext) {
    let (view, cx) = with_auto_load(cx, answers(None));
    assert_eq!(selected(&view, cx), None);
}

#[gpui::test]
fn a_late_report_never_overrides_the_users_pick(cx: &mut TestAppContext) {
    let (answer, pending) = oneshot::channel::<Option<String>>();
    let pending = std::cell::Cell::new(Some(pending));
    let read: AutoLoadFn = Rc::new(move || -> LocalFuture<Option<String>> {
        let pending = pending.take().expect("read once");
        Box::pin(async move { pending.await.ok().flatten() })
    });
    let (view, cx) = with_auto_load(cx, read);
    send(&view, cx, LibraryIntent::Select(Some("gamma".into())));
    answer
        .send(Some("beta".into()))
        .expect("the screen is waiting");
    cx.run_until_parked();
    assert_eq!(selected(&view, cx).as_deref(), Some("gamma"));
}
