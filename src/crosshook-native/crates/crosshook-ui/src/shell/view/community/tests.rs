use std::rc::Rc;

use gpui::{AppContext as _, TestAppContext};

use super::Shell;
use crate::bridge::community::AppCommunity;
use crate::shell::Route;
use crate::testing;

#[gpui::test]
fn community_route_mounts_native_taps_with_the_classic_handoff(cx: &mut TestAppContext) {
    let app = testing::fixture_app().unwrap();
    let session = testing::fixture_session(&app);
    let mut host = testing::fixture_shell_host(&session, None);
    host.community = Some(Rc::new(AppCommunity::new(&session)));
    let (sim, shell) = testing::open_at(cx, (1440., 900.), |window, cx| {
        cx.new(|cx| Shell::new(host, window, cx))
    })
    .unwrap();

    sim.click(cx, "nav.community");
    shell.update(cx, |shell, _| assert_eq!(shell.route(), Route::Community));
    assert!(sim.try_find(cx, "community.search").is_some());
    assert_eq!(sim.find(cx, "community.tap.add").label(), Some("Add tap"));
    assert_eq!(
        sim.find(cx, super::super::OPEN_CLASSIC_ID).label(),
        Some("Open in Classic UI")
    );
}
