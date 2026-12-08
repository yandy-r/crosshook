//! The restart notice for a crash from an earlier run, shown as an overlay
//! dialog (M1-16) with **Copy report**, **Open folder** and **Dismiss**.
//!
//! Dismiss deletes the marker through `on_dismiss`; Escape, gamepad B and
//! closing the window hide the dialog but keep the marker, so the notice
//! shows again on the next start.

use std::rc::Rc;

use crosshook_widgets::focus::{A11y, Role};
use crosshook_widgets::overlay::{DialogRole, ModalSpec, Overlays};
use crosshook_widgets::parts::button_face;
use crosshook_widgets::theme::styles::{text, ButtonSize, ButtonVariant, TextRole};
use crosshook_widgets::theme::Theme;
use gpui::{div, App, ClipboardItem, IntoElement as _, ParentElement as _, Styled as _, Window};

use crate::crash::CrashNotice;

/// Fixed, path-free wording (the overlay layer's rule for user text).
pub const TITLE: &str = "CrossHook hit an unexpected error";
const BODY: &str = "A crash report from the last run was saved. Copy it or open its folder to \
                    attach it to a bug report.";
const BODY_NO_REPORT: &str = "A crash report from the last run was saved, but it is no longer \
                              available.";
/// Focus suffixes of the three actions.
pub const COPY: &str = "copy";
pub const OPEN: &str = "open";
pub const DISMISS: &str = "dismiss";
/// Dialog width, in logical pixels.
const WIDTH: f32 = 520.0;

/// Opens the notice on `overlays`. Returns whether it opened (the stack can
/// be full). `on_closed` runs when it closes any way (Dismiss, Escape, the overlay stack), after
/// the focus layer has left it; it never runs when the notice did not open.
pub fn open(
    overlays: &Overlays,
    notice: CrashNotice,
    on_dismiss: impl Fn(&CrashNotice, &mut App) + 'static,
    on_closed: impl Fn(&mut Window, &mut App) + 'static,
    cx: &mut App,
) -> bool {
    let notice = Rc::new(notice);
    let on_dismiss: Rc<dyn Fn(&CrashNotice, &mut App)> = Rc::new(on_dismiss);
    let weak = overlays.downgrade();
    let spec = ModalSpec::new(TITLE)
        .role(DialogRole::AlertDialog)
        .width(WIDTH)
        .initial_focus(DISMISS)
        .on_dismiss(move |_, _, window, cx| on_closed(window, cx))
        .description(body(&notice));
    overlays
        .open_modal(
            spec,
            move |mcx, focus, window, cx| {
                let theme = Theme::global(cx).clone();
                let mut buttons = Vec::with_capacity(3);
                if let Some(report) = notice.report.clone() {
                    buttons.push(
                        mcx.focusable(
                            COPY,
                            A11y::new(Role::Button, "Copy report"),
                            face(&theme, ButtonVariant::Secondary, "Copy report"),
                        )
                        .on_activate(move |_, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(report.clone()));
                        })
                        .build(focus, window, cx),
                    );
                }
                let log_path = notice.log_path.clone();
                buttons.push(
                    mcx.focusable(
                        OPEN,
                        A11y::new(Role::Button, "Open folder"),
                        face(&theme, ButtonVariant::Secondary, "Open folder"),
                    )
                    // Portal-first (OpenURI `OpenDirectory`), so it works in Flatpak.
                    .on_activate(move |_, cx| cx.reveal_path(&log_path))
                    .build(focus, window, cx),
                );
                let (id, weak) = (mcx.id, weak.clone());
                let (notice_for_dismiss, on_dismiss) = (notice.clone(), on_dismiss.clone());
                buttons.push(
                    mcx.focusable(
                        DISMISS,
                        A11y::new(Role::Button, "Dismiss"),
                        face(&theme, ButtonVariant::Primary, "Dismiss"),
                    )
                    .on_activate(move |_, cx| {
                        on_dismiss(&notice_for_dismiss, cx);
                        if let Some(overlays) = weak.upgrade() {
                            overlays.close(id, cx);
                        }
                    })
                    .build(focus, window, cx),
                );
                div()
                    .flex()
                    .flex_col()
                    .gap(theme.spacing(16.0))
                    .child(text(&theme, TextRole::Heading).apply(div()).child(TITLE))
                    .child(
                        text(&theme, TextRole::Muted)
                            .apply(div())
                            .child(body(&notice)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .justify_end()
                            .gap(theme.spacing(8.0))
                            .children(buttons),
                    )
                    .into_any_element()
            },
            cx,
        )
        .is_some()
}

fn body(notice: &CrashNotice) -> &'static str {
    if notice.report.is_some() {
        BODY
    } else {
        BODY_NO_REPORT
    }
}

fn face(theme: &Theme, variant: ButtonVariant, label: &'static str) -> gpui::Stateful<gpui::Div> {
    button_face(theme, variant, ButtonSize::Regular, true, label)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::path::PathBuf;

    use gpui::{px, size, Entity, TestAppContext, VisualTestContext};

    use super::*;
    use crate::shell::layout::{LayoutLimits, LayoutPrefs};
    use crate::shell::{Shell, ShellHost};

    fn host() -> ShellHost {
        ShellHost {
            prefs: LayoutPrefs {
                sidebar_collapsed: false,
                inspector_width: 320,
                console_drawer_height: 280,
            },
            limits: LayoutLimits {
                inspector_width: (240, 640),
                console_drawer_height: (120, 800),
            },
            persist: Rc::new(|_| {}),
            open_classic: Rc::new(|_, _, _| {}),
            detail: "test".into(),
            library: None,
            hero: None,
            launch: None,
            settings: None,
            proton_manager: None,
            community: None,
            health: None,
            compatibility: None,
            discover: None,
            host_tools: None,
            install: None,
            onboarding: None,
            instance_unguarded: false,
            nags: None,
            controller_mode: false,
            collections: None,
            pad_layout: crosshook_widgets::icons::PadLayout::Xbox,
        }
    }

    /// Opens a shell with the notice; returns the dismissed notices.
    fn open_notice<'a>(
        cx: &'a mut TestAppContext,
        report: Option<&str>,
    ) -> (
        Entity<Shell>,
        &'a mut VisualTestContext,
        Rc<RefCell<Vec<PathBuf>>>,
    ) {
        let (view, cx, dismissed, _) = open_notice_counting(cx, report);
        (view, cx, dismissed)
    }

    /// Like [`open_notice`], also returning how many times `on_closed` ran.
    #[allow(clippy::type_complexity)]
    fn open_notice_counting<'a>(
        cx: &'a mut TestAppContext,
        report: Option<&str>,
    ) -> (
        Entity<Shell>,
        &'a mut VisualTestContext,
        Rc<RefCell<Vec<PathBuf>>>,
        Rc<std::cell::Cell<u32>>,
    ) {
        cx.update(|cx| {
            Theme::set_global(Theme::default(), cx);
            crosshook_widgets::focus::bind_keys(cx);
            crosshook_widgets::overlay::bind_keys(cx);
            crate::shell::actions::bind_keys(cx);
        });
        let (view, cx) = cx.add_window_view(|window, cx| Shell::new(host(), window, cx));
        cx.simulate_resize(size(px(1280.0), px(800.0)));
        let dismissed = Rc::new(RefCell::new(Vec::new()));
        let log = dismissed.clone();
        let closed = Rc::new(std::cell::Cell::new(0));
        let counted = closed.clone();
        let notice = CrashNotice {
            report: report.map(str::to_owned),
            log_path: PathBuf::from("/logs/crashes/crash-1.log"),
        };
        let opened = view.update(cx, |shell, cx| {
            let overlays = shell.overlays().clone();
            open(
                &overlays,
                notice,
                move |notice, _| log.borrow_mut().push(notice.log_path.clone()),
                move |_, _| counted.set(counted.get() + 1),
                cx,
            )
        });
        assert!(opened);
        cx.run_until_parked();
        (view, cx, dismissed, closed)
    }

    fn depth(view: &Entity<Shell>, cx: &mut VisualTestContext) -> usize {
        view.read_with(cx, |shell, cx| shell.overlays().depth(cx))
    }

    fn focused(view: &Entity<Shell>, cx: &mut VisualTestContext) -> Option<String> {
        view.read_with(cx, |shell, _| {
            shell
                .focus()
                .zones()
                .focused()
                .map(|id| id.as_str().to_owned())
        })
    }

    #[gpui::test]
    fn crash_notice_opens_on_dismiss_and_enter_dismisses(cx: &mut TestAppContext) {
        let (view, cx, dismissed) = open_notice(cx, Some("report"));
        assert_eq!(depth(&view, cx), 1);
        assert!(
            focused(&view, cx).is_some_and(|id| id.ends_with(DISMISS)),
            "{:?}",
            focused(&view, cx)
        );
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(depth(&view, cx), 0);
        assert_eq!(
            *dismissed.borrow(),
            [PathBuf::from("/logs/crashes/crash-1.log")]
        );
    }

    #[gpui::test]
    fn crash_notice_escape_closes_without_dismissing(cx: &mut TestAppContext) {
        let (view, cx, dismissed) = open_notice(cx, None);
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert_eq!(depth(&view, cx), 0);
        assert!(dismissed.borrow().is_empty());
    }

    #[gpui::test]
    fn dismiss_reports_the_close_once(cx: &mut TestAppContext) {
        let (view, cx, _, closed) = open_notice_counting(cx, Some("report"));
        assert_eq!(closed.get(), 0, "open is not closed");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!((depth(&view, cx), closed.get()), (0, 1));
    }

    #[gpui::test]
    fn escape_reports_the_close_once(cx: &mut TestAppContext) {
        let (view, cx, _, closed) = open_notice_counting(cx, None);
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert_eq!((depth(&view, cx), closed.get()), (0, 1));
    }

    #[gpui::test]
    fn crash_notice_copy_report_fills_the_clipboard(cx: &mut TestAppContext) {
        let (view, cx, _) = open_notice(cx, Some("the report"));
        // Tab order: Copy report, Open folder, Dismiss; from Dismiss, wrap to Copy.
        cx.simulate_keystrokes("tab");
        cx.run_until_parked();
        assert!(
            focused(&view, cx).is_some_and(|id| id.ends_with(COPY)),
            "{:?}",
            focused(&view, cx)
        );
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        let copied = cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
        assert_eq!(copied.as_deref(), Some("the report"));
        assert_eq!(depth(&view, cx), 1);
    }
}
