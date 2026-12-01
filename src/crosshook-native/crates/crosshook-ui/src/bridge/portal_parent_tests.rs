use std::cell::RefCell;
use std::rc::Rc;

use gpui::TestAppContext;

use super::*;

#[test]
fn only_handles_the_portal_takes_become_parents() {
    for handle in ["wayland:a1b2-c3", "x11:1a2b", "x11:0x1a2b"] {
        assert_eq!(
            ParentWindow::parse(handle).map(|parent| parent.as_str().to_owned()),
            Some(handle.to_owned())
        );
    }
    for handle in ["", "wayland:", "x11:0", "x11:zz", "win32:12", "1a2b"] {
        assert_eq!(ParentWindow::parse(handle), None, "handle: {handle:?}");
    }
}

#[test]
fn each_request_gets_a_fresh_identifier() {
    let parent = ParentWindow::parse(&WindowIdentifier::from_xid(0x1a2b).to_string()).unwrap();
    assert_eq!(parent.as_str(), "x11:1a2b");
    // The request drops its copy; the next request still gets one.
    drop(parent.identifier());
    assert_eq!(parent.identifier().unwrap().to_string(), "x11:1a2b");

    let wayland = WindowIdentifier::from_xdg_foreign_exported("a1b2-c3".into());
    assert_eq!(
        ParentWindow::parse(&wayland.to_string()).unwrap().as_str(),
        "wayland:a1b2-c3"
    );
}

/// Drives `future` on the test's foreground executor; the handle it got.
fn resolve(cx: &mut TestAppContext, future: LocalFuture<Option<ParentWindow>>) -> Option<String> {
    let slot = Rc::new(RefCell::new(None));
    let out = slot.clone();
    cx.foreground_executor()
        .spawn(async move {
            *out.borrow_mut() = Some(future.await.map(|parent| parent.as_str().to_owned()));
        })
        .detach();
    cx.run_until_parked();
    slot.take().expect("the parent future resolved")
}

#[gpui::test]
fn no_focused_window_means_no_parent(cx: &mut TestAppContext) {
    let parent = cx.update(parent_for_active_window);
    assert_eq!(resolve(cx, parent), None);
}

#[gpui::test]
fn a_window_without_a_raw_handle_means_no_parent(cx: &mut TestAppContext) {
    // The test platform's windows report no raw handle, like a window being
    // torn down.
    let window = cx.add_window(|_, _| gpui::EmptyView).into();
    let parent: LocalFuture<Option<ParentWindow>> =
        cx.update(|cx| Box::pin(export(cx.to_async(), window)));
    assert_eq!(resolve(cx, parent), None);
}

#[test]
fn each_window_is_exported_once() {
    let parent = ParentWindow::parse("wayland:a1b2").unwrap();
    let mut exports = WindowExports::<u32>::default();
    assert_eq!(exports.lookup(1), Lookup::Start);
    // A second request while the first export runs does not start another.
    assert_eq!(exports.lookup(1), Lookup::InFlight);
    // Another window is exported on its own.
    assert_eq!(exports.lookup(2), Lookup::Start);
    exports.finish(1, Some(parent.clone()));
    exports.finish(2, None);
    assert_eq!(exports.lookup(1), Lookup::Known(Some(parent)));
    // A window that could not be exported is not tried again.
    assert_eq!(exports.lookup(2), Lookup::Known(None));
}

#[gpui::test]
fn a_window_is_exported_once_and_its_handle_reused(cx: &mut TestAppContext) {
    let window: AnyWindowHandle = cx.add_window(|_, _| gpui::EmptyView).into();
    window
        .update(cx, |_, window, _| window.activate_window())
        .unwrap();
    assert_eq!(cx.update(|cx| cx.active_window()), Some(window));
    cx.update(|cx| {
        cx.default_global::<WindowExports<WindowId>>()
            .finish(window.window_id(), ParentWindow::parse("wayland:a1b2"));
    });
    // The test window has no raw handle, so only the remembered export can
    // answer.
    let parent = cx.update(parent_for_active_window);
    assert_eq!(resolve(cx, parent).as_deref(), Some("wayland:a1b2"));
}
