//! YAN-2856: after an install whose Windows-version restore failed, the
//! launch-gate modal shows the Proton build the backend says a repair uses.

use crosshook_view_model::launch::{
    GateIntent, GateState, InstallCompletion, LaunchAction, RepairProton, RepairProtonSource,
    RepairStatus, RestoreState,
};

use super::{open, PREFIX, PROFILE};
use crate::bridge::InstallUpdate;

#[gpui::test]
fn a_failed_install_restore_names_the_repair_build_in_the_gate_modal(
    cx: &mut gpui::TestAppContext,
) {
    let mut o = open(cx);
    let build = RepairProton {
        source: RepairProtonSource::RequestingProfile,
        build_name: Some("GE-Proton11-16".into()),
        sets_up_prefix: true,
    };
    o.fake.0.borrow_mut().missing = vec!["vcrun2019".into()];
    o.launch(LaunchAction::Game);
    o.flow.update(o.cx, |f, cx| {
        f.gate_intent(GateIntent::InstallDependencies, cx);
    });
    o.cx.run_until_parked();
    let install = o.fake.0.borrow().install.clone().expect("install started");

    o.fake.0.borrow_mut().repair_reply = Some(RepairStatus {
        required: true,
        state: Some(RestoreState::Failed),
        last_error: Some("restore timed out".into()),
        in_progress: false,
        repair_proton: Some(build.clone()),
    });
    let reads_before = o.repair_status_reads();
    install
        .send(InstallUpdate::Completed(InstallCompletion {
            job_id: "job-1".into(),
            profile_name: PROFILE.into(),
            prefix_path: PREFIX.into(),
            install_succeeded: true,
            restore_state: RestoreState::Failed,
            restore_error: Some("restore timed out".into()),
        }))
        .unwrap();
    o.cx.run_until_parked();

    assert_eq!(
        o.repair_status_reads(),
        reads_before + 1,
        "the gate reads the status after the failed restore"
    );
    let GateState::RepairRequired { status, .. } = o.gate() else {
        panic!("the repair modal shows: {:?}", o.gate());
    };
    assert_eq!(status.repair_proton, Some(build.clone()));
    assert_eq!(o.overlays(), 1, "the gate modal stays open");
    assert!(
        build.notice().contains("GE-Proton11-16"),
        "the modal's notice names the build"
    );
    assert!(!o.fake.calls().iter().any(|c| c.starts_with("start")));
}

impl super::Opened<'_> {
    fn repair_status_reads(&self) -> usize {
        self.fake
            .calls()
            .iter()
            .filter(|call| call.starts_with("repair-status"))
            .count()
    }
}
