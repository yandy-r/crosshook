//! A failed dependency check in the panel: Classic's fixed error text (never
//! the service's message), and the actions are usable again.

use crosshook_view_model::prefix_deps::Action;
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use crosshook_widgets::a11y::snapshot;
use gpui::accesskit::Role;
use gpui::{Entity, TestAppContext, VisualTestContext};

use super::a11y::spoken;
use super::{activate, open, Harness};

fn error(host: &Entity<Harness>, cx: &mut VisualTestContext) -> Option<String> {
    host.read_with(cx, |view, cx| {
        view.panel.read(cx).model.error().map(str::to_owned)
    })
}

#[gpui::test]
fn a_failed_check_shows_its_error_and_check_now_comes_back(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(snapshot::Recorder::default()));
    let (host, fake, cx) = open(cx);
    fake.check.replace(Some(Err(ServiceError::new(
        ServiceErrorKind::Io,
        "winetricks died reading /home/someone/pfx",
    ))));
    let reads = fake.reads.get();
    activate(&host, cx, "prefix-deps.check");
    assert!(fake.check.borrow().is_none(), "the check ran");
    assert_eq!(
        error(&host, cx).as_deref(),
        Some("The dependency check failed. Verify the prefix and host tool, then try again.")
    );
    assert!(
        fake.reads.get() > reads,
        "the status is re-read after the failure"
    );
    host.read_with(cx, |view, cx| {
        let model = &view.panel.read(cx).model;
        assert!(model.active().is_none());
        assert!(model.allows(&Action::Check), "the check can be retried");
    });
    let nodes = spoken(cx);
    assert!(
        nodes
            .iter()
            .any(|(r, n)| *r == Role::Button && n == "Check Now"),
        "{nodes:?}"
    );
    assert!(
        !nodes.iter().any(|(_, n)| n.contains("/home/someone")),
        "no service path reaches the UI: {nodes:?}"
    );

    // A retry that succeeds clears the error.
    fake.check.replace(Some(Ok(Vec::new())));
    activate(&host, cx, "prefix-deps.check");
    assert_eq!(error(&host, cx), None);
}

#[gpui::test]
fn a_check_refused_for_the_steam_app_id_names_the_fix(cx: &mut TestAppContext) {
    let (host, fake, cx) = open(cx);
    fake.check.replace(Some(Err(ServiceError::validation(
        "steam_app_id",
        "invalid",
    ))));
    activate(&host, cx, "prefix-deps.check");
    assert_eq!(
        error(&host, cx).as_deref(),
        Some("Protontricks needs a valid Steam App ID for this profile. You can also install Winetricks on the host.")
    );
}

// YAN-3199: a check refused because the profile has no usable Proton build
// names the fix, like Classic, with a fixed text (never the service's).
#[gpui::test]
fn a_check_refused_for_the_proton_build_names_the_fix(cx: &mut TestAppContext) {
    let (host, fake, cx) = open(cx);
    fake.check.replace(Some(Err(ServiceError::validation(
        "proton_path",
        "the profile's Proton build has no wine and wineserver binaries",
    ))));
    activate(&host, cx, "prefix-deps.check");
    assert_eq!(
        error(&host, cx).as_deref(),
        Some(crate::screens::launch::flow::MSG_PROTON_BUILD_REQUIRED)
    );
    assert!(crate::screens::launch::flow::MSG_PROTON_BUILD_REQUIRED
        .starts_with("winetricks must run with this profile's Proton build"));
}
