//! Frame-budget gate for the install log replay (YAN-905): a Wine installer's
//! long output stays within the 16 ms per-update test budget of
//! `bridge::stall` (every reduce the log feed drives is timed, and this
//! crate's tests panic above the budget).

use gpui::TestAppContext;

use super::tests_support::*;

/// A line shaped like Wine installer output, numbered so the tail is known.
fn line(n: usize) -> String {
    format!("0024:fixme:ver:GetCurrentPackageId ({n:05}) stub, installing data{n}.cab")
}

#[gpui::test]
fn a_long_install_log_replay_stays_within_the_frame_budget(cx: &mut TestAppContext) {
    let mut o = open(
        cx,
        InstallFake::default(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    o.fill();
    o.start();
    assert_eq!(o.run_tasks(), 1);

    // Steady output: 50 batches of 200 lines, one update each.
    let mut next = 0;
    for _ in 0..50 {
        let batch: Vec<String> = (next..next + 200).map(line).collect();
        next += 200;
        let refs: Vec<&str> = batch.iter().map(String::as_str).collect();
        o.install.lines(0, &refs);
        o.cx.run_until_parked();
    }
    // A burst of 5,000 lines in one batch, as after a slow frame.
    let burst: Vec<String> = (next..next + 5_000).map(line).collect();
    next += 5_000;
    let refs: Vec<&str> = burst.iter().map(String::as_str).collect();
    o.install.lines(0, &refs);
    o.cx.run_until_parked();

    let text = o.install_log_text();
    assert!(
        text.contains(&line(next - 1)),
        "the last replayed line is shown"
    );
    assert_eq!(o.run_tasks(), 1, "the run is still streaming");
}

/// YAN-3237: E1 drew the review's first frames over budget with 34 discovered executables, each a
/// card with a long wrapped path. The cost was gpui's layout and paint, which the update gate
/// above never sees, so this gate bounds what the review builds per frame instead: however many
/// candidates the install finds, only the rows in view are built, and every one stays reachable.
#[gpui::test]
fn the_review_builds_only_the_candidate_rows_in_view(cx: &mut TestAppContext) {
    // The candidates E1's review showed (a fresh Proton prefix), and many more.
    for count in [34, 400] {
        cx.update(crate::a11y_support::record);
        let mut o = open(
            cx,
            InstallFake::default(),
            UpdateFake::default(),
            ReviewFake::default(),
        );
        o.fill();
        o.start();
        o.install
            .finish(0, Some(Ok(installed_with_candidates(count))));
        o.cx.run_until_parked();
        assert!(o.review_open());
        let built = crate::screens::a11y_names::recorded(o.cx)
            .into_iter()
            .filter(|(key, _, _)| key.contains("candidate"))
            .count();
        assert!(
            built <= MAX_CANDIDATE_ROWS_BUILT,
            "{count} candidates: {built} candidate rows built in one frame"
        );

        // The last candidate is still reachable from the keyboard and selects as before.
        o.focus_review_candidates();
        o.key("end");
        o.key("enter");
        let last = candidate_path(count - 1);
        let selected = o.screen.read_with(o.cx, |screen, _| {
            screen
                .install
                .review
                .executable_path()
                .expect("the review is open")
        });
        assert_eq!(selected, last);
    }
}

/// A reopened review's candidate list starts on the selected candidate, not on
/// the row the cursor was left on.
#[gpui::test]
fn a_reopened_review_starts_the_candidate_list_on_the_selection(cx: &mut TestAppContext) {
    let mut o = open(
        cx,
        InstallFake::default(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    o.fill();
    o.start();
    o.install.finish(0, Some(Ok(installed_with_candidates(34))));
    o.cx.run_until_parked();
    o.focus_review_candidates();
    o.key("end");
    o.key("enter");
    // Move the cursor away from the selection without selecting.
    o.key("home");
    let cursor = |o: &Opened| {
        o.screen
            .read_with(o.cx, |screen, _| screen.install.review.candidate_cursor())
    };
    assert_eq!(cursor(&o), Some(0));
    o.key("escape");
    o.confirm();
    assert!(!o.review_open());
    o.send_install(crosshook_view_model::install::InstallIntent::OpenReviewPressed);
    assert!(o.review_open());
    assert_eq!(cursor(&o), Some(33));
}

/// Rows the candidate list may build per frame: the visible rows plus overdraw.
const MAX_CANDIDATE_ROWS_BUILT: usize = 12;

fn candidate_path(index: usize) -> String {
    format!(
        "/home/user/.local/share/crosshook/prefixes/a-long-profile-name/pfx/drive_c/Program Files \
         (x86)/A Long Vendor Name/A Long Game Name {index}/bin/x64/game-launcher-{index}.exe"
    )
}

fn installed_with_candidates(count: usize) -> crate::bridge::InstalledGame {
    let mut game = super::tests_install::installed("game");
    let candidates: Vec<String> = (0..count).map(candidate_path).collect();
    game.result.executable_path = candidates[0].clone();
    game.result.discovered_game_executable_candidates = candidates;
    game
}
