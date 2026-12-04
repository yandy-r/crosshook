//! The Overview's effective-command line: built from a dry-run whenever the target loads,
//! refreshed when the profile is saved, path-free on failure, and stale replies dropped.

use super::{open, PROFILE};
use crate::bridge::UiEvent;
use crate::screens::launch::flow::{CommandSummary, PREVIEW_FAILED};
use crate::screens::launch::preview_modal::sample_dry_run;

fn summary(o: &mut super::Opened<'_>) -> CommandSummary {
    o.flow
        .read_with(o.cx, |flow, _| flow.command_summary().clone())
}

#[gpui::test]
fn the_summary_shows_the_command_and_refreshes_when_launch_options_are_saved(
    cx: &mut gpui::TestAppContext,
) {
    let mut o = open(cx);
    // The fake's dry-run fails with a path in its message; the line stays path-free.
    assert!(o.fake.calls().contains(&format!("preview {PROFILE}")));
    assert_eq!(summary(&mut o), CommandSummary::Failed(PREVIEW_FAILED));

    // A saved launch option reloads the target, which rebuilds the summary.
    o.fake.0.borrow_mut().preview = Some(sample_dry_run());
    o.flow.update(o.cx, |flow, cx| {
        flow.on_ui_event(
            &UiEvent::ProfilesChanged {
                names: vec![PROFILE.to_owned()],
                favorite_only: false,
            },
            cx,
        );
    });
    o.cx.run_until_parked();
    let expected = sample_dry_run()
        .preview
        .effective_command
        .expect("the sample has a command");
    assert_eq!(summary(&mut o), CommandSummary::Ready(expected));
    let previews = o
        .fake
        .calls()
        .iter()
        .filter(|call| call.starts_with("preview "))
        .count();
    assert_eq!(previews, 2, "one dry-run per target load");
    assert_eq!(o.overlays(), 0, "the summary opens no modal");
}

#[gpui::test]
fn the_summary_reads_building_while_loading_and_drops_a_stale_reply(cx: &mut gpui::TestAppContext) {
    let mut o = open(cx);
    o.fake.0.borrow_mut().preview = Some(sample_dry_run());
    let loading = o.flow.update(o.cx, |flow, cx| {
        flow.refresh_summary(cx);
        flow.command_summary().clone()
    });
    assert_eq!(loading, CommandSummary::Loading);

    // A profile switch while the dry-run builds drops its reply.
    o.flow.update(o.cx, |flow, cx| {
        flow.refresh_summary(cx);
        flow.clear_summary();
    });
    o.cx.run_until_parked();
    assert_eq!(summary(&mut o), CommandSummary::Unavailable);
}
