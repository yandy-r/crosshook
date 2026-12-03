//! The probe-state selectors the Host Tools page shares the probe through.

use super::tests_support::{everything, load};
use super::*;

#[test]
fn probe_state_and_answers_track_each_answered_probe() {
    let broken = ServiceError::new(crate::ServiceErrorKind::Io, "readiness probe failed");
    let mut vm = NagRegistry::default();
    assert!(!vm.is_probing());
    assert_eq!(vm.probe_answers(), 0);
    assert_eq!(vm.reduce(Intent::Reload), vec![Effect::Load(1)]);
    assert!(vm.is_probing());
    // A superseded probe's answer counts for nothing.
    assert_eq!(vm.reduce(Intent::Reload), vec![Effect::Load(2)]);
    vm.reduce(Intent::Loaded(1, Err(broken.clone())));
    assert_eq!(vm.probe_answers(), 0);
    assert!(vm.is_probing());
    vm.reduce(Intent::Loaded(2, Err(broken.clone())));
    assert!(!vm.is_probing());
    assert_eq!(vm.probe_answers(), 1);
    assert_eq!(vm.load_error(), Some(&broken));
    load(&mut vm, everything(false, false));
    assert_eq!(vm.probe_answers(), 2);
    assert!(vm.load_error().is_none());
}
