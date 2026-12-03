//! Frame-budget gate for Proton install progress (YAN-905): a long
//! download's progress stream stays within the 16 ms per-update test budget
//! of `bridge::stall` (every reduce the feed drives is timed, and this
//! crate's tests panic above the budget).

use crosshook_view_model::proton_manager::InstallPhase;
use gpui::TestAppContext;

use super::available;
use super::tests::{focus, open, progress, screen};

#[gpui::test]
fn a_long_install_progress_stream_stays_within_the_frame_budget(cx: &mut TestAppContext) {
    let (view, cx, backend) = open(cx);
    focus(&view, cx, available::LIST_ID);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let feed = backend.borrow().feeds[0].clone();

    // One update per event, as a slow download delivers them.
    for phase in [InstallPhase::Resolving, InstallPhase::Downloading] {
        for done in 0..=100 {
            feed.send(progress(phase, done)).unwrap();
            cx.run_until_parked();
        }
    }
    // A burst, as a fast link (or a stalled UI thread catching up) delivers it.
    for phase in [
        InstallPhase::Verifying,
        InstallPhase::Extracting,
        InstallPhase::Finalizing,
    ] {
        for done in 0..=100 {
            feed.send(progress(phase, done)).unwrap();
        }
    }
    cx.run_until_parked();
    let label = screen(&view, cx).read_with(cx, |s, _| {
        s.vm.active_installs()[0]
            .progress
            .as_ref()
            .expect("the card shows progress")
            .phase_label()
    });
    assert!(label.starts_with("Finalizing"), "{label}");

    feed.send(progress(InstallPhase::Done, 100)).unwrap();
    cx.run_until_parked();
    let phase = screen(&view, cx).read_with(cx, |s, _| s.vm.active_installs()[0].phase());
    assert_eq!(phase, InstallPhase::Done);
}
