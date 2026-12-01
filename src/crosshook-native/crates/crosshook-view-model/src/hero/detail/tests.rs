use super::*;
use crate::testing::Script;
use crate::{ServiceErrorKind, ViewModel};

fn open(profile: &str, tab: TabRequest) -> HeroIntent {
    HeroIntent::Open {
        profile: profile.into(),
        tab,
    }
}

fn loads(generation: u64, name: &str) -> [HeroEffect; 2] {
    [
        HeroEffect::LoadProfile {
            generation,
            name: name.into(),
        },
        HeroEffect::LoadHealth {
            generation,
            name: name.into(),
        },
    ]
}

fn profile(app_id: &str) -> HeroProfile {
    HeroProfile {
        game_name: "Elden Ring".into(),
        art_app_id: app_id.into(),
        method: Some(LaunchMethod::ProtonRun),
        ..HeroProfile::default()
    }
}

fn health() -> HeroHealth {
    HeroHealth {
        level: HealthLevel::Healthy,
        launch_method: "proton_run".into(),
        checked_at: "now".into(),
        issues: Vec::new(),
        offline: None,
    }
}

fn error() -> ServiceError {
    ServiceError::new(ServiceErrorKind::NotFound, "profile not found")
}

#[test]
fn opening_loads_the_profile_and_health_then_metadata() {
    Script::new(HeroDetailViewModel::default())
        .step(open("elden", TabRequest::Remembered), loads(1, "elden"))
        .assert_state(|vm| {
            assert_eq!(vm.game(), Some("elden"));
            assert_eq!(vm.active_profile(), Some("elden"));
            assert_eq!(vm.tab(), Some(HeroTab::Overview));
            assert!(vm.profile().is_some_and(Load::is_loading));
            assert_eq!(vm.metadata(), Some(&Load::Idle));
        })
        .step(
            HeroIntent::ProfileLoaded {
                generation: 1,
                result: Ok(profile(" 1245620 ")),
            },
            [HeroEffect::LoadMetadata {
                generation: 1,
                app_id: "1245620".into(),
            }],
        )
        .step(
            HeroIntent::HealthLoaded {
                generation: 1,
                result: Ok(health()),
            },
            [],
        )
        .step(
            HeroIntent::MetadataLoaded {
                generation: 1,
                result: Ok(StoreMetadata::default()),
            },
            [],
        )
        .assert_state(|vm| {
            assert!(vm.profile().and_then(Load::ready).is_some());
            assert!(vm.health().and_then(Load::ready).is_some());
            assert_eq!(vm.metadata(), Some(&Load::Ready(StoreMetadata::default())));
        })
        .into_inner();
}

#[test]
fn no_metadata_lookup_without_a_numeric_app_id() {
    for app_id in ["", "abc", "12a", " "] {
        Script::new(HeroDetailViewModel::default())
            .step(open("game", TabRequest::Remembered), loads(1, "game"))
            .step(
                HeroIntent::ProfileLoaded {
                    generation: 1,
                    result: Ok(profile(app_id)),
                },
                [],
            )
            .assert_state(|vm| assert_eq!(vm.metadata(), Some(&Load::Idle)))
            .into_inner();
    }
}

#[test]
fn a_failed_profile_load_is_shown_and_skips_metadata() {
    Script::new(HeroDetailViewModel::default())
        .step(open("gone", TabRequest::Remembered), loads(1, "gone"))
        .step(
            HeroIntent::ProfileLoaded {
                generation: 1,
                result: Err(error()),
            },
            [],
        )
        .assert_state(|vm| assert_eq!(vm.profile(), Some(&Load::Failed(error()))))
        .into_inner();
}

#[test]
fn the_tab_is_remembered_per_game_and_explicit_requests_win() {
    Script::new(HeroDetailViewModel::default())
        .step(open("a", TabRequest::Remembered), loads(1, "a"))
        .step(HeroIntent::SelectTab(HeroTab::History), [])
        .step(HeroIntent::Close, [])
        .assert_state(|vm| {
            assert!(!vm.is_open());
            assert_eq!(vm.remembered_tab("a"), Some(HeroTab::History));
        })
        // Another game starts on Overview.
        .step(open("b", TabRequest::Remembered), loads(3, "b"))
        .assert_state(|vm| assert_eq!(vm.tab(), Some(HeroTab::Overview)))
        .step(HeroIntent::Close, [])
        .step(open("a", TabRequest::Remembered), loads(5, "a"))
        .assert_state(|vm| assert_eq!(vm.tab(), Some(HeroTab::History)))
        .step(HeroIntent::Close, [])
        // The card's Edit button asks for Profiles explicitly.
        .step(open("a", TabRequest::Tab(HeroTab::Profiles)), loads(7, "a"))
        .assert_state(|vm| {
            assert_eq!(vm.tab(), Some(HeroTab::Profiles));
            assert_eq!(vm.remembered_tab("a"), Some(HeroTab::Profiles));
        })
        .into_inner();
}

#[test]
fn reopening_the_open_game_only_changes_the_tab() {
    Script::new(HeroDetailViewModel::default())
        .step(open("a", TabRequest::Remembered), loads(1, "a"))
        .step(open("a", TabRequest::Tab(HeroTab::Trainer)), [])
        .assert_state(|vm| assert_eq!(vm.tab(), Some(HeroTab::Trainer)))
        .into_inner();
}

#[test]
fn cycling_wraps_through_the_visible_tabs() {
    let mut vm = HeroDetailViewModel::default();
    vm.reduce(open("a", TabRequest::Remembered));
    let mut seen = vec![vm.tab().unwrap()];
    for _ in 0..HeroTab::ALL.len() {
        assert!(vm.reduce(HeroIntent::CycleTab(TabStep::Next)).is_empty());
        seen.push(vm.tab().unwrap());
    }
    let mut expected = HeroTab::ALL.to_vec();
    expected.push(HeroTab::Overview);
    assert_eq!(seen, expected);

    vm.reduce(HeroIntent::CycleTab(TabStep::Prev));
    assert_eq!(vm.tab(), Some(HeroTab::Compatibility));
    assert_eq!(vm.remembered_tab("a"), Some(HeroTab::Compatibility));
}

#[test]
fn tab_intents_do_nothing_while_closed() {
    Script::new(HeroDetailViewModel::default())
        .step(HeroIntent::SelectTab(HeroTab::History), [])
        .step(HeroIntent::CycleTab(TabStep::Next), [])
        .step(HeroIntent::Launch, [])
        .step(HeroIntent::OpenInClassic, [])
        .step(HeroIntent::Refresh, [])
        .step(HeroIntent::SelectProfile("x".into()), [])
        .assert_state(|vm| {
            assert!(!vm.is_open());
            assert_eq!(vm.remembered_tab("x"), None);
        })
        .into_inner();
}

#[test]
fn replies_from_an_older_generation_are_ignored() {
    Script::new(HeroDetailViewModel::default())
        .step(open("a", TabRequest::Remembered), loads(1, "a"))
        .step(HeroIntent::SelectProfile("a-alt".into()), loads(2, "a-alt"))
        .step(
            HeroIntent::ProfileLoaded {
                generation: 1,
                result: Ok(profile("1")),
            },
            [],
        )
        .step(
            HeroIntent::HealthLoaded {
                generation: 1,
                result: Ok(health()),
            },
            [],
        )
        .assert_state(|vm| {
            assert_eq!(vm.active_profile(), Some("a-alt"));
            assert_eq!(vm.game(), Some("a"));
            assert!(vm.profile().is_some_and(Load::is_loading));
            assert!(vm.health().is_some_and(Load::is_loading));
        })
        // A reply that lands after Close never applies.
        .step(HeroIntent::Close, [])
        .step(
            HeroIntent::ProfileLoaded {
                generation: 2,
                result: Ok(profile("1")),
            },
            [],
        )
        .assert_state(|vm| assert!(!vm.is_open()))
        .into_inner();
}

#[test]
fn selecting_the_active_or_a_blank_profile_does_not_reload() {
    Script::new(HeroDetailViewModel::default())
        .step(open("a", TabRequest::Remembered), loads(1, "a"))
        .step(HeroIntent::SelectProfile(" a ".into()), [])
        .step(HeroIntent::SelectProfile("  ".into()), [])
        .into_inner();
}

#[test]
fn profile_changes_reload_only_when_the_active_profile_may_be_affected() {
    Script::new(HeroDetailViewModel::default())
        .step(open("a", TabRequest::Remembered), loads(1, "a"))
        .step(HeroIntent::ProfilesChanged(vec!["b".into()]), [])
        .step(
            HeroIntent::ProfilesChanged(vec!["b".into(), "a".into()]),
            loads(2, "a"),
        )
        .step(HeroIntent::ProfilesChanged(Vec::new()), loads(3, "a"))
        .step(HeroIntent::Refresh, loads(4, "a"))
        .step(HeroIntent::Close, [])
        .step(HeroIntent::ProfilesChanged(Vec::new()), [])
        .into_inner();
}

#[test]
fn launch_targets_the_active_profile_and_shows_the_launch_tab() {
    Script::new(HeroDetailViewModel::default())
        .step(open("a", TabRequest::Remembered), loads(1, "a"))
        .step(HeroIntent::SelectProfile("a-alt".into()), loads(2, "a-alt"))
        .step(
            HeroIntent::Launch,
            [HeroEffect::Launch {
                profile: "a-alt".into(),
            }],
        )
        .assert_state(|vm| {
            assert_eq!(vm.tab(), Some(HeroTab::LaunchOptions));
            assert_eq!(vm.remembered_tab("a"), Some(HeroTab::LaunchOptions));
        })
        .into_inner();
}

#[test]
fn open_in_classic_names_the_current_tab_and_game() {
    Script::new(HeroDetailViewModel::default())
        .step(open("a", TabRequest::Tab(HeroTab::History)), loads(1, "a"))
        .step(
            HeroIntent::OpenInClassic,
            [HeroEffect::OpenInClassic {
                tab: HeroTab::History,
                profile: "a".into(),
            }],
        )
        .assert_state(|vm| assert!(vm.is_open()))
        .into_inner();
}

#[test]
fn visible_tabs_follow_the_loaded_profile() {
    let mut vm = HeroDetailViewModel::default();
    assert_eq!(vm.visible_tabs(), &HeroTab::ALL);
    vm.reduce(open("a", TabRequest::Remembered));
    vm.reduce(HeroIntent::ProfileLoaded {
        generation: 1,
        result: Ok(HeroProfile {
            method: Some(LaunchMethod::SteamApplaunch),
            trainer_path: "/t.exe".into(),
            ..HeroProfile::default()
        }),
    });
    assert_eq!(
        vm.visible_tabs(),
        visible_tabs(LaunchMethod::SteamApplaunch, true)
    );
}

#[test]
fn offline_readiness_label_matches_classic() {
    let offline = OfflineReadiness {
        score: 100,
        state: "ready".into(),
        checked_at: String::new(),
        blocking_reasons: Vec::new(),
    };
    assert_eq!(offline.label(), "ready (100%)");
    assert_eq!(HealthLevel::Broken.label(), "broken");
}
