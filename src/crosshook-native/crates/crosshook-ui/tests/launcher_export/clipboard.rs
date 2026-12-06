//! Clipboard feedback exercised at the launcher preview's Copy control.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crosshook_ui::platform::clipboard::{Clipboard, CopyOutcome, MemoryClipboard};
use crosshook_ui::screens::profiles::workspace::launcher_dialog::{CLOSE, COPY_SCRIPT, PREVIEW};
use crosshook_ui::screens::profiles::workspace::LAUNCHER_ACTION;
use crosshook_widgets::overlay::{Announcer, Politeness};
use gpui::TestAppContext;

use super::harness;

/// The clipboard the dialog copies into, readable by the test.
#[derive(Default)]
pub(super) struct SharedClipboard {
    contents: MemoryClipboard,
    reject_writes: Cell<bool>,
}

impl Clipboard for SharedClipboard {
    fn write_text(&self, text: &str, cx: &mut gpui::App) {
        if !self.reject_writes.get() {
            self.contents.write_text(text, cx);
        }
    }
    fn read_text(&self, cx: &gpui::App) -> Option<String> {
        self.contents.read_text(cx)
    }

    fn copy_text(&self, text: &str, cx: &mut gpui::App) -> CopyOutcome {
        if self.reject_writes.get() {
            CopyOutcome::Unconfirmed
        } else {
            self.contents.copy_text(text, cx)
        }
    }
}

struct ToastLog(Rc<RefCell<Vec<String>>>);

impl Announcer for ToastLog {
    fn announce(&self, title: &str, _: Politeness, _: &mut gpui::App) {
        self.0.borrow_mut().push(title.to_owned());
    }
}

#[gpui::test]
fn rejected_script_copy_shows_retry_in_the_preview(cx: &mut TestAppContext) {
    let h = harness(cx);
    let messages = Rc::new(RefCell::new(Vec::new()));
    h.view.update(cx, |view, cx| {
        let _ = view
            .overlays()
            .clone()
            .with_announcer(ToastLog(messages.clone()), cx);
    });
    h.ready(cx, "proton_run");
    h.sim
        .click(cx, format!("profile-workspace.{LAUNCHER_ACTION}"));
    h.idle(cx);
    let prefix = h.dialog_prefix(cx);
    h.sim.click(cx, format!("{prefix}{PREVIEW}"));
    h.settle(cx, |view, _| {
        view.launcher_model().is_some_and(|m| m.preview().is_some())
    });

    cx.update(|cx| h.clipboard.write_text("previous clipboard", cx));
    h.clipboard.reject_writes.set(true);
    let path = h.sim.focus_path(cx).expect("preview control is focused");
    let close = path
        .iter()
        .map(ToString::to_string)
        .find(|id| id.starts_with("overlay.") && id.ends_with(CLOSE))
        .expect("preview opens on Close");
    let prefix = close.strip_suffix(CLOSE).unwrap();
    h.sim.click(cx, format!("{prefix}{COPY_SCRIPT}"));
    assert_eq!(
        cx.update(|cx| h.clipboard.read_text(cx)).as_deref(),
        Some("previous clipboard")
    );
    assert_eq!(h.depth(cx), 2, "the preview stays open to retry");

    assert!(!messages
        .borrow()
        .iter()
        .any(|message| message == "Script copied"));
    let help =
        "alert:Could not confirm the copy. If pasting fails, press Enter or click Copy again.";
    assert!(
        h.sim.drawn(cx, help).is_some(),
        "the preview tells the user how to retry"
    );

    h.clipboard.reject_writes.set(false);
    h.sim.click(cx, format!("{prefix}{COPY_SCRIPT}"));
    assert!(
        h.sim.drawn(cx, help).is_none(),
        "a confirmed retry clears the message"
    );
    assert!(messages
        .borrow()
        .iter()
        .any(|message| message == "Script copied"));
}
