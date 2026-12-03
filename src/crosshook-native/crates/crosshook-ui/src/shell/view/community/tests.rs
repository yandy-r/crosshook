use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{AppContext as _, Entity, TestAppContext};

use super::Shell;
use crate::bridge::community::AppCommunity;
use crate::screens::community::ProfileChosen;
use crate::shell::Route;
use crate::testing::{self, Simulator};

fn open(cx: &mut TestAppContext, app: &testing::FixtureApp) -> (Simulator, Entity<Shell>) {
    let session = testing::fixture_session(app);
    let mut host = testing::fixture_shell_host(&session, None);
    host.community = Some(Rc::new(AppCommunity::new(&session)));
    let (sim, shell) = testing::open_at(cx, (1440., 900.), |window, cx| {
        cx.new(|cx| Shell::new(host, window, cx))
    })
    .unwrap();
    sim.click(cx, "nav.community");
    (sim, shell)
}

#[gpui::test]
fn community_route_mounts_native_taps_with_the_classic_handoff(cx: &mut TestAppContext) {
    let app = testing::fixture_app().unwrap();
    let (sim, shell) = open(cx, &app);
    shell.update(cx, |shell, _| assert_eq!(shell.route(), Route::Community));
    assert!(sim.try_find(cx, "community.search").is_some());
    assert_eq!(sim.find(cx, "community.tap.add").label(), Some("Add tap"));
    assert_eq!(
        sim.find(cx, super::super::OPEN_CLASSIC_ID).label(),
        Some("Open in Classic UI")
    );
}

fn activate(shell: &Entity<Shell>, cx: &mut TestAppContext, path: std::path::PathBuf) {
    shell.update(cx, |shell, cx| {
        shell.community_page().unwrap().update(cx, |_, cx| {
            cx.emit(ProfileChosen(path));
        });
    });
}

#[allow(clippy::disallowed_methods)] // The test driver waits for the separate Tokio runtime.
fn await_element(sim: &Simulator, cx: &mut TestAppContext, id: &'static str) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        sim.render(cx);
        if sim.try_find(cx, id).is_some() {
            return;
        }
        assert!(Instant::now() < deadline, "{id} was never drawn");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[gpui::test]
fn community_path_error_is_attached_to_the_import_source(cx: &mut TestAppContext) {
    let app = testing::fixture_app().unwrap();
    let (sim, shell) = open(cx, &app);
    activate(&shell, cx, app.root().join("child/../outside.json"));
    await_element(&sim, cx, "field-error:community.import.file");
    let error = sim.find(cx, "field-error:community.import.file");
    assert_eq!(
        error.label(),
        Some("community profile path is not inside a known tap workspace")
    );
}

#[gpui::test]
fn community_import_opens_the_editor_in_a_dismissible_modal(cx: &mut TestAppContext) {
    let app = testing::fixture_app().unwrap();
    let manifest = app.community_manifest().unwrap();
    let (sim, shell) = open(cx, &app);
    activate(&shell, cx, manifest);
    await_element(&sim, cx, "profile-editor.profile");
    assert!(sim.drawn(cx, "community.import.reset-settings").is_some());
    assert!(sim
        .drawn(cx, "field-label:community.import.trainer-digest")
        .is_some());
    assert!(sim
        .drawn(cx, "community.import.prefix-dependencies")
        .is_none());
    let modal = shell.update(cx, |shell, cx| {
        shell
            .community_import
            .wizard
            .as_ref()
            .unwrap()
            .read(cx)
            .modal_id()
            .unwrap()
    });
    let next = format!("overlay.{}.next", modal.get());
    sim.click(cx, next.clone());
    sim.click(cx, next.clone());
    assert!(sim
        .try_find(cx, "profile-editor.game.executable_path")
        .is_some());
    assert!(sim
        .try_find(cx, "profile-editor.runtime.working_directory")
        .is_none());
    sim.click(cx, next);
    await_element(&sim, cx, "community.import.error");
    assert_eq!(
        sim.find(cx, "community.import.error").label(),
        Some("Select the game executable.")
    );
    sim.tap_key(cx, "escape");
    assert!(sim.try_find(cx, "profile-editor.profile").is_none());
    shell.update(cx, |shell, _| {
        assert!(shell.community_import.wizard.is_none());
    });
}
