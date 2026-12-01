//! Dry-run preview and diagnostic report: the modals open from the flow, feed the pipeline
//! detail, and copy only on an explicit activation through the clipboard seam.

use crosshook_view_model::launch::LaunchAction;
use crosshook_widgets::focus::{FocusId, FocusLayer};
use crosshook_widgets::theme::Theme;

use super::{open, Opened, PROFILE};
use crate::bridge::SessionUpdate;
use crate::platform::clipboard::Clipboard as _;
use crate::screens::launch::actions::{self, PREVIEW_ID};
use crate::screens::launch::diagnostic_modal::sample_report;
use crate::screens::launch::pipeline::detail;
use crate::screens::launch::preview_modal::sample_dry_run;

impl Opened<'_> {
    fn copied(&mut self) -> Option<String> {
        let clipboard = self.clipboard.clone();
        self.cx.update(|_, cx| clipboard.read_text(cx))
    }

    fn preview(&mut self) {
        self.flow.update(
            self.cx,
            crate::screens::launch::flow::LaunchFlow::request_preview,
        );
        self.cx.run_until_parked();
    }
}

#[gpui::test]
fn dry_run_opens_the_preview_feeds_the_detail_and_copies_only_on_click(
    cx: &mut gpui::TestAppContext,
) {
    let mut o = open(cx);
    o.fake.0.borrow_mut().preview = Some(sample_dry_run());
    assert!(o.flow.read_with(o.cx, |f, _| f.can_preview()));
    o.preview();
    assert!(o.fake.calls().contains(&format!("preview {PROFILE}")));
    assert_eq!(o.overlays(), 1);
    let has_detail = o
        .flow
        .read_with(o.cx, |f, cx| f.panel().read(cx).detail().is_some());
    assert!(has_detail, "the preview feeds the pipeline detail");
    assert_eq!(o.copied(), None, "opening copies nothing");

    // Copy Command sits before Close, which has the initial focus.
    o.cx.simulate_keystrokes("shift-tab enter");
    o.cx.run_until_parked();
    assert_eq!(
        o.copied().as_deref(),
        sample_dry_run().preview.effective_command.as_deref()
    );
    o.cx.simulate_keystrokes("escape");
    o.cx.run_until_parked();
    assert_eq!(o.overlays(), 0);

    // The detail toggle and the Dry-run button are focus stops of the launch section.
    let flow = o.flow.clone();
    let (section, vcx) = o.cx.add_window_view(|_, cx| Section {
        flow,
        focus: FocusLayer::new("test", cx),
    });
    vcx.run_until_parked();
    for id in [detail::TOGGLE_ID, PREVIEW_ID] {
        let focused = section.update_in(vcx, |s, window, cx| {
            s.focus.focus(&FocusId::from(id), window, cx)
        });
        assert!(focused, "{id} is a focus stop");
    }
}

/// The launch section alone, drawn with its own focus layer.
struct Section {
    flow: gpui::Entity<crate::screens::launch::flow::LaunchFlow>,
    focus: FocusLayer,
}

impl gpui::Render for Section {
    fn render(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        self.focus.begin_frame(window, cx);
        let theme = Theme::global(cx).clone();
        actions::build(&self.flow, &theme, &mut self.focus, window, cx)
    }
}

#[gpui::test]
fn a_failed_dry_run_shows_no_modal_and_keeps_no_preview(cx: &mut gpui::TestAppContext) {
    let mut o = open(cx);
    o.preview();
    assert!(o.fake.calls().contains(&format!("preview {PROFILE}")));
    assert_eq!(o.overlays(), 0);
    let (loading, detail) = o.flow.read_with(o.cx, |f, cx| {
        (f.preview_loading(), f.panel().read(cx).detail().is_some())
    });
    assert!(!loading);
    assert!(!detail);
}

#[gpui::test]
fn an_own_launchs_diagnostic_opens_the_report_and_copies_only_on_click(
    cx: &mut gpui::TestAppContext,
) {
    let mut o = open(cx);
    o.launch(LaunchAction::Game);
    let report = sample_report("The game crashed.");
    o.send(
        0,
        SessionUpdate::Diagnostic {
            summary: report.summary.clone(),
            report: Box::new(report.clone()),
        },
    );
    assert_eq!(
        o.flow.read_with(o.cx, |f, _| f.diagnostic().cloned()),
        Some(report.clone())
    );
    o.flow.update(
        o.cx,
        crate::screens::launch::flow::LaunchFlow::open_diagnostic,
    );
    o.cx.run_until_parked();
    assert_eq!(o.overlays(), 1);
    assert_eq!(o.copied(), None);
    o.cx.simulate_keystrokes("shift-tab enter");
    o.cx.run_until_parked();
    assert_eq!(o.copied(), Some(report.copy_text));
}

#[gpui::test]
fn a_new_launch_or_a_reset_clears_the_report(cx: &mut gpui::TestAppContext) {
    let mut o = open(cx);
    o.launch(LaunchAction::Game);
    let diagnostic = || SessionUpdate::Diagnostic {
        summary: "crash".into(),
        report: Box::new(sample_report("crash")),
    };
    o.send(0, diagnostic());
    o.send(
        0,
        SessionUpdate::Exited {
            code: Some(1),
            signal: None,
        },
    );
    assert!(o.flow.read_with(o.cx, |f, _| f.diagnostic().is_some()));
    o.launch(LaunchAction::Game);
    assert!(o.flow.read_with(o.cx, |f, _| f.diagnostic().is_none()));

    o.send(1, diagnostic());
    assert!(o.flow.read_with(o.cx, |f, _| f.diagnostic().is_some()));
    o.flow
        .update(o.cx, crate::screens::launch::flow::LaunchFlow::reset);
    o.cx.run_until_parked();
    assert!(o.flow.read_with(o.cx, |f, _| f.diagnostic().is_none()));
}

#[gpui::test]
fn a_dry_run_dropped_by_a_profile_switch_or_closed_hero_opens_nothing(
    cx: &mut gpui::TestAppContext,
) {
    let mut o = open(cx);
    o.fake.0.borrow_mut().preview = Some(sample_dry_run());
    o.flow.update(o.cx, |f, cx| {
        f.request_preview(cx);
        f.set_profile(Some("Other Quest"), cx);
    });
    o.cx.run_until_parked();
    assert_eq!(o.overlays(), 0);
    let detail = o
        .flow
        .read_with(o.cx, |f, cx| f.panel().read(cx).detail().is_some());
    assert!(!detail, "a stale preview never reaches the panel");

    o.flow.update(o.cx, |f, cx| {
        f.request_preview(cx);
        f.hero_closed(cx);
    });
    o.cx.run_until_parked();
    assert_eq!(o.overlays(), 0);
    assert!(!o.flow.read_with(o.cx, |f, _| f.preview_loading()));
}

#[gpui::test]
fn a_diagnostic_of_a_session_no_longer_followed_is_ignored(cx: &mut gpui::TestAppContext) {
    let mut o = open(cx);
    o.launch(LaunchAction::Game);
    o.flow
        .update(o.cx, crate::screens::launch::flow::LaunchFlow::reset);
    o.cx.run_until_parked();
    o.send(
        0,
        SessionUpdate::Diagnostic {
            summary: "crash".into(),
            report: Box::new(sample_report("crash")),
        },
    );
    assert!(o.flow.read_with(o.cx, |f, _| f.diagnostic().is_none()));
}
