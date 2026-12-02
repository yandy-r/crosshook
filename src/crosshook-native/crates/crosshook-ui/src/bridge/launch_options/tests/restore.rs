//! Restoring replaced variables on a profile that is not shown, against the
//! real `ProfileWriter`: values saved since are kept, and the Environment
//! validation (not the ProtonDB suggestion one) applies.
#![allow(clippy::disallowed_methods)]

use std::rc::Rc;

use super::{on_disk, record, save_job, wait, GAME};
use crate::bridge::fixture::fixture_app;
use crate::bridge::{
    restore_missing_env, AppLaunchOptions, EnvironmentSaveOutcome, LaunchOptionsPort,
};

#[test]
fn restoring_keeps_newer_values_and_puts_back_missing_ones() {
    let fixture = fixture_app().expect("fixture app");
    let port: Rc<dyn LaunchOptionsPort> = Rc::new(AppLaunchOptions::for_fixture(&fixture));
    // The profile was saved after the apply: A has a newer value.
    let loaded = wait(port.load_environment(GAME.to_owned())).expect("load");
    let outcome = wait(port.save_environment(save_job(
        loaded.base,
        record(&[("A", "newer"), ("C", "keep")]),
        Some(loaded.revision),
    )));
    assert!(matches!(outcome, EnvironmentSaveOutcome::Committed { .. }));
    // B's value has a space: valid for the Environment tab.
    wait(Box::pin(restore_missing_env(
        port.clone(),
        GAME.to_owned(),
        vec![("A".into(), "old".into()), ("B".into(), "x y".into())],
    )))
    .expect("restored");
    assert_eq!(
        on_disk(&fixture, GAME).launch.custom_env_vars,
        record(&[("A", "newer"), ("B", "x y"), ("C", "keep")])
            .into_iter()
            .collect()
    );
    // Nothing missing: nothing is written.
    let before = wait(port.load_environment(GAME.to_owned()))
        .expect("load")
        .revision;
    wait(Box::pin(restore_missing_env(
        port.clone(),
        GAME.to_owned(),
        vec![("B".into(), "other".into())],
    )))
    .expect("nothing to restore");
    assert_eq!(
        wait(port.load_environment(GAME.to_owned()))
            .expect("load")
            .revision,
        before
    );
}
