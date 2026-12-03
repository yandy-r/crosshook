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
