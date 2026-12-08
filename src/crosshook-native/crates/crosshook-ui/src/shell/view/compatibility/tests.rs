use std::future::ready;
use std::rc::Rc;

use crosshook_view_model::compatibility::{Loaded, Report};
use crosshook_view_model::ServiceError;
use crosshook_widgets::focus::FocusId;
use gpui::TestAppContext;

use super::super::tests::{self, DEFAULTS};
use crate::bridge::community::ReportsPort;
use crate::bridge::LocalFuture;
use crate::screens::compatibility::{CompatibilityHost, DEFAULT_FOCUS};
use crate::shell::Route;

struct Fixed;

impl ReportsPort for Fixed {
    fn reports(&self) -> LocalFuture<Result<Loaded, ServiceError>> {
        Box::pin(ready(Ok(Loaded::new(vec![Report {
            id: "tap::hades.json".into(),
            game: "Hades".into(),
            trainer: "FLiNG".into(),
            ..Report::default()
        }]))))
    }
}

#[gpui::test]
fn the_compatibility_route_hosts_the_native_page_and_draws_its_default_focus(
    cx: &mut TestAppContext,
) {
    let (view, cx, _) = tests::open_with(cx, DEFAULTS, (1440., 900.), |shell, _, _| {
        shell.host.compatibility = Some(CompatibilityHost {
            reports: Rc::new(Fixed),
            events: None,
            proton: None,
        });
    });
    tests::navigate(&view, cx, Route::Compatibility);
    view.update_in(cx, |shell, window, cx| {
        assert!(shell.page_hosted());
        assert!(shell.compatibility_page().is_some());
        assert!(
            shell.focus_control(&FocusId::from(DEFAULT_FOCUS), window, cx),
            "the declared default focus is drawn"
        );
    });
    cx.run_until_parked();
    assert_eq!(tests::focused(&view, cx).as_deref(), Some(DEFAULT_FOCUS));
    assert_eq!(
        DEFAULT_FOCUS,
        Route::Compatibility.info().gamepad.default_focus
    );
    // The page is native: no Classic handoff button.
    view.update_in(cx, |shell, window, cx| {
        assert!(!shell.focus_control(&FocusId::from(crate::shell::OPEN_CLASSIC_ID), window, cx));
    });
}

#[gpui::test]
fn without_a_host_the_route_keeps_the_classic_placeholder(cx: &mut TestAppContext) {
    let (view, cx, _) = tests::open(cx, DEFAULTS, (1440., 900.));
    tests::navigate(&view, cx, Route::Compatibility);
    view.update_in(cx, |shell, window, cx| {
        assert!(!shell.page_hosted());
        assert!(shell.focus_control(&FocusId::from(crate::shell::OPEN_CLASSIC_ID), window, cx));
    });
}

#[gpui::test]
fn entering_the_route_again_reads_the_reports_again(cx: &mut TestAppContext) {
    let calls = Rc::new(std::cell::Cell::new(0));
    struct Counting(Rc<std::cell::Cell<u32>>);
    impl ReportsPort for Counting {
        fn reports(&self) -> LocalFuture<Result<Loaded, ServiceError>> {
            self.0.set(self.0.get() + 1);
            Box::pin(ready(Ok(Loaded::default())))
        }
    }
    let port = Counting(calls.clone());
    let (view, cx, _) = tests::open_with(cx, DEFAULTS, (1440., 900.), move |shell, _, _| {
        shell.host.compatibility = Some(CompatibilityHost {
            reports: Rc::new(port),
            events: None,
            proton: None,
        });
    });
    tests::navigate(&view, cx, Route::Compatibility);
    assert_eq!(
        calls.get(),
        1,
        "the first visit builds the page, which reads"
    );
    tests::navigate(&view, cx, Route::Library);
    tests::navigate(&view, cx, Route::Compatibility);
    assert_eq!(calls.get(), 2, "the next visit reads again");
}
