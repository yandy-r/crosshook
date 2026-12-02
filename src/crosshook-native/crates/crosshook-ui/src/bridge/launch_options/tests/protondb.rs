//! The ProtonDB port against the real services on the fixture stores: an
//! accepted suggestion is re-validated by the service before anything is
//! written, and the optimization catalog's env pairs are indexed.

use crosshook_view_model::launch::options::protondb::Acceptance;

use super::super::protondb::{AppProtonDb, ProtonDbPort};
use super::*;

#[test]
fn an_unsafe_env_suggestion_is_refused_by_the_service_without_writing() {
    let fixture = fixture_app().expect("fixture app");
    let port = AppProtonDb::for_fixture(&fixture);
    let before = toml_text(&fixture, GAME);
    for (key, value) in [
        ("LD_PRELOAD", "/tmp/evil.so"),
        ("PATH", "/tmp"),
        ("BAD KEY", "1"),
    ] {
        let error = wait(port.accept(
            GAME.to_owned(),
            Acceptance::EnvVar {
                key: key.into(),
                value: value.into(),
            },
        ))
        .expect_err("refused");
        assert!(
            matches!(error.kind, ServiceErrorKind::Validation { .. }),
            "{key}: {error:?}"
        );
    }
    assert_eq!(toml_text(&fixture, GAME), before, "nothing was written");
}

#[test]
fn a_safe_env_suggestion_is_written_to_the_profile() {
    let fixture = fixture_app().expect("fixture app");
    let port = AppProtonDb::for_fixture(&fixture);
    wait(port.accept(
        GAME.to_owned(),
        Acceptance::EnvVar {
            key: "DXVK_ASYNC".into(),
            value: "1".into(),
        },
    ))
    .expect("accepted");
    assert_eq!(
        on_disk(&fixture, GAME).launch.custom_env_vars,
        record(&[("DXVK_ASYNC", "1")])
    );
}

#[test]
fn a_catalog_suggestion_enables_its_optimization_and_an_unknown_one_is_refused() {
    let fixture = fixture_app().expect("fixture app");
    let port = AppProtonDb::for_fixture(&fixture);
    let index = wait(port.catalog_env_index()).expect("catalog");
    let entry = crosshook_core::launch::catalog::global_catalog()
        .entries
        .iter()
        .find(|entry| !entry.env.is_empty())
        .expect("a catalog entry with env pairs")
        .clone();
    let [key, value] = entry.env[0].clone();
    assert!(index.entry_for(&key, &value).is_some());
    wait(port.accept(
        GAME.to_owned(),
        Acceptance::Catalog {
            entry_id: entry.id.clone(),
        },
    ))
    .expect("accepted");
    assert!(on_disk(&fixture, GAME)
        .launch
        .optimizations
        .enabled_option_ids
        .contains(&entry.id));
    let error = wait(port.accept(
        GAME.to_owned(),
        Acceptance::Catalog {
            entry_id: "not-in-the-catalog".into(),
        },
    ))
    .expect_err("refused");
    assert!(matches!(error.kind, ServiceErrorKind::Validation { .. }));
}
