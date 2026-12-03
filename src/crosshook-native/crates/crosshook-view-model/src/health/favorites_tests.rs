use std::sync::Arc;

use super::*;
use crate::testing::Script;
use crate::{ServiceError, ServiceErrorKind, ViewModel};

fn report(name: &str, favorite: bool) -> Report {
    Report {
        name: name.to_owned(),
        metadata: Some(Metadata {
            is_favorite: favorite,
            ..Metadata::default()
        }),
        ..Report::default()
    }
}

#[test]
fn live_favorites_override_the_batch_flags_and_pin_first() {
    let mut summary = Summary {
        profiles: Arc::new(vec![
            Arc::new(report("a", true)),
            Arc::new(report("b", false)),
        ]),
        ..Summary::default()
    };
    summary.recount();
    let mut renamed = Summary {
        profiles: Arc::new(vec![
            Arc::new(report("renamed", true)),
            Arc::new(report("b", false)),
        ]),
        ..Summary::default()
    };
    renamed.recount();
    let mut vm = HealthDashboard::default();
    vm.reduce(HealthIntent::StartupLoaded(Ok(StartupHealth::Complete(
        summary,
    ))));
    let _ = Script::new(vm)
        .step(
            HealthIntent::FavoritesChanged,
            [HealthEffect::LoadFavorites],
        )
        .step(HealthIntent::FavoritesLoaded(Ok(vec!["b".into()])), [])
        .assert_state(|vm| {
            assert_eq!(vm.rows()[vm.visible()[0]].name, "b", "favorites pin first");
            assert!(vm.report("b").is_some_and(Report::is_favorite));
            assert!(!vm.report("a").is_some_and(Report::is_favorite));
        })
        // A failed read keeps them.
        .step(
            HealthIntent::FavoritesLoaded(Err(ServiceError::new(ServiceErrorKind::Internal, "x"))),
            [],
        )
        .assert_state(|vm| assert!(vm.report("b").is_some_and(Report::is_favorite)))
        // A later batch keeps the live overlay (a toggle during its scan is newer than
        // its flags) and re-reads it, so a renamed favorite keeps its star.
        .step(
            HealthIntent::BatchLoaded {
                seq: 1,
                result: Ok(renamed),
            },
            [HealthEffect::LoadFavorites],
        )
        .assert_state(|vm| assert!(vm.report("b").is_some_and(Report::is_favorite)))
        .step(
            HealthIntent::FavoritesLoaded(Ok(vec!["renamed".into()])),
            [],
        )
        .assert_state(|vm| {
            assert!(vm.report("renamed").is_some_and(Report::is_favorite));
            assert!(!vm.report("a").is_some_and(Report::is_favorite));
        });
}

#[test]
fn reports_without_metadata_keep_no_favorite() {
    let bare = Arc::new(Report {
        name: "x".into(),
        ..Report::default()
    });
    let mut vm = HealthDashboard::default();
    vm.reduce(HealthIntent::FavoritesLoaded(Ok(vec!["x".into()])));
    vm.reduce(HealthIntent::StartupLoaded(Ok(StartupHealth::Complete(
        Summary {
            profiles: Arc::new(vec![bare]),
            ..Summary::default()
        },
    ))));
    assert!(!vm.report("x").is_some_and(Report::is_favorite));
}
