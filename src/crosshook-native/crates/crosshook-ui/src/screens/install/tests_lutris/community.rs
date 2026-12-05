//! Import from Lutris on the Community page (YAN-3041; Classic
//! `CommunityProfilesSection` → `LutrisImportModal`): the button opens the
//! same Lutris flow in place over Community, and the outcome shows there.

use std::rc::Rc;

use crosshook_widgets::focus::FocusId;
use gpui::{Entity, TestAppContext, VisualTestContext};
use gpui_kit::test::TestWindowExt;

use super::*;
use crate::bridge::community::AppCommunity;
use crate::shell::{Route, Shell};

fn press(shell: &Entity<Shell>, cx: &mut VisualTestContext, id: &str) {
    let target = FocusId::from(id.to_owned());
    let focused = shell.update_in(cx, |shell, window, cx| {
        shell.focus_control(&target, window, cx)
    });
    assert!(focused, "{id} is drawn");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
}

#[gpui::test]
fn community_opens_the_lutris_import_in_place_and_shows_the_outcome(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let app = crate::testing::fixture_app().unwrap();
    let session = crate::testing::fixture_session(&app);
    let fake = LutrisFake::with_previews(vec![preview()]);
    let install = InstallFake::default();
    let mut host = shell_host(&install, &UpdateFake::default(), &ReviewFake::default());
    host.community = Some(Rc::new(AppCommunity::new(&session)));
    host.install.as_mut().unwrap().lutris = Some(Rc::new(fake.clone()));
    let (shell, cx) = open_shell(cx, host, Route::Community);
    assert!(
        shell.read_with(cx, |shell, _| shell.install().is_none()),
        "the Install page is not built before it is needed"
    );

    press(&shell, cx, "community.import.lutris");
    assert_eq!(fake.calls(), ["prepare:auto"]);
    let screen = shell
        .read_with(cx, |shell, _| shell.install().cloned())
        .expect("the Lutris flow lives on the Install screen");
    let stage = |cx: &mut VisualTestContext| {
        screen.read_with(cx, |screen, _| screen.lutris_model().stage())
    };
    assert_eq!(stage(cx), LutrisImportStage::Selecting);
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.route()),
        Route::Community,
        "the modal opens in place"
    );

    screen.update(cx, |screen, cx| {
        screen.send_lutris(LutrisImportIntent::ConfirmImport, cx);
    });
    cx.run_until_parked();
    fake.finish(0, result());
    cx.run_until_parked();
    screen.update(cx, |screen, cx| {
        screen.send_lutris(LutrisImportIntent::Close, cx);
    });
    cx.run_until_parked();
    assert_eq!(stage(cx), LutrisImportStage::Idle);
    cx.update(TestWindowExt::render_frame);
    let notice = cx.update(|window, _| window.find("community.import.lutris-notice"));
    assert_eq!(notice.label(), Some("Imported 1 Lutris profile."));

    // The first visit of the page itself refreshes the Proton discovery
    // that ran when Community built the screen.
    let proton_scans = |install: &InstallFake| {
        install
            .calls()
            .iter()
            .filter(|call| *call == "proton")
            .count()
    };
    let before = proton_scans(&install);
    shell.update_in(cx, |shell, window, cx| {
        shell.navigate(Route::Install, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(proton_scans(&install), before + 1);
}

#[gpui::test]
fn without_a_lutris_port_community_draws_no_lutris_button(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let app = crate::testing::fixture_app().unwrap();
    let session = crate::testing::fixture_session(&app);
    let mut host = shell_host(
        &InstallFake::default(),
        &UpdateFake::default(),
        &ReviewFake::default(),
    );
    host.community = Some(Rc::new(AppCommunity::new(&session)));
    let (shell, cx) = open_shell(cx, host, Route::Community);
    let target = FocusId::from("community.import.lutris".to_owned());
    let drawn = shell.update_in(cx, |shell, window, cx| {
        shell.focus_control(&target, window, cx)
    });
    assert!(!drawn);
}
