use super::*;
use crate::testing::Script;
use crate::{ServiceErrorKind, ViewModel};

/// Opens `profile` without a Steam App ID (no metadata lookup).
fn open(profile: &str, tab: TabRequest) -> HeroIntent {
    open_with(profile, "", tab)
}

fn open_with(profile: &str, app_id: &str, tab: TabRequest) -> HeroIntent {
    HeroIntent::Open {
        profile: profile.into(),
        app_id: app_id.into(),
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

fn selects(generation: u64, name: &str) -> Vec<HeroEffect> {
    let mut effects = loads(generation, name).to_vec();
    effects.push(HeroEffect::RecordLastUsedProfile(name.into()));
    effects
}

fn selects_and_loads_metadata(
    generation: u64,
    name: &str,
    meta: u64,
    app_id: &str,
) -> Vec<HeroEffect> {
    let mut effects = selects(generation, name);
    effects.push(HeroEffect::LoadMetadata {
        generation: meta,
        app_id: app_id.into(),
    });
    effects
}

fn loads_and_metadata(generation: u64, name: &str, meta: u64, app_id: &str) -> Vec<HeroEffect> {
    let mut effects = loads(generation, name).to_vec();
    effects.push(HeroEffect::LoadMetadata {
        generation: meta,
        app_id: app_id.into(),
    });
    effects
}

fn profile() -> HeroProfile {
    HeroProfile {
        game_name: "Elden Ring".into(),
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

fn store() -> StoreMetadata {
    StoreMetadata {
        available: true,
        name: Some("ELDEN RING".into()),
        ..StoreMetadata::default()
    }
}

fn error() -> ServiceError {
    ServiceError::new(ServiceErrorKind::NotFound, "profile not found")
}

fn profile_loaded(generation: u64) -> HeroIntent {
    HeroIntent::ProfileLoaded {
        generation,
        result: Ok(profile()),
    }
}

fn health_loaded(generation: u64) -> HeroIntent {
    HeroIntent::HealthLoaded {
        generation,
        result: Ok(health()),
    }
}

fn metadata_loaded(generation: u64, result: Result<StoreMetadata, ServiceError>) -> HeroIntent {
    HeroIntent::MetadataLoaded { generation, result }
}

#[test]
fn opening_loads_the_profile_health_and_store_metadata_in_parallel() {
    Script::new(HeroDetailViewModel::default())
        .step(
            open_with("elden", " 1245620 ", TabRequest::Remembered),
            selects_and_loads_metadata(1, "elden", 1, "1245620"),
        )
        .assert_state(|vm| {
            assert_eq!(vm.game(), Some("elden"));
            assert_eq!(vm.active_profile(), Some("elden"));
            assert_eq!(vm.tab(), Some(HeroTab::Overview));
            assert!(vm.profile().is_some_and(Load::is_loading));
            assert!(vm.metadata().is_some_and(Load::is_loading));
        })
        .step(profile_loaded(1), [])
        .step(health_loaded(1), [])
        .step(metadata_loaded(1, Ok(store())), [])
        .assert_state(|vm| {
            assert!(vm.profile().and_then(Load::ready).is_some());
            assert!(vm.health().and_then(Load::ready).is_some());
            assert_eq!(vm.metadata(), Some(&Load::Ready(store())));
        })
        .into_inner();
}

#[test]
fn no_metadata_lookup_without_a_numeric_app_id() {
    for app_id in ["", "abc", "12a", " ", "0x1"] {
        Script::new(HeroDetailViewModel::default())
            .step(
                open_with("game", app_id, TabRequest::Remembered),
                selects(1, "game"),
            )
            .assert_state(|vm| assert_eq!(vm.metadata(), Some(&Load::Idle)))
            .into_inner();
    }
}

#[test]
fn a_failed_profile_load_still_shows_store_metadata() {
    Script::new(HeroDetailViewModel::default())
        .step(
            open_with("gone", "10", TabRequest::Remembered),
            selects_and_loads_metadata(1, "gone", 1, "10"),
        )
        .step(
            HeroIntent::ProfileLoaded {
                generation: 1,
                result: Err(error()),
            },
            [],
        )
        .step(metadata_loaded(1, Err(error())), [])
        .assert_state(|vm| {
            assert_eq!(vm.profile(), Some(&Load::Failed(error())));
            assert_eq!(vm.metadata(), Some(&Load::Failed(error())));
        })
        .into_inner();
}

#[test]
fn a_blank_open_is_ignored_and_names_are_trimmed() {
    Script::new(HeroDetailViewModel::default())
        .step(open("  ", TabRequest::Remembered), [])
        .assert_state(|vm| assert!(!vm.is_open()))
        .step(open(" a ", TabRequest::Remembered), selects(1, "a"))
        .assert_state(|vm| assert_eq!(vm.game(), Some("a")))
        .into_inner();
}

#[test]
fn the_tab_is_remembered_per_game_and_explicit_requests_win() {
    Script::new(HeroDetailViewModel::default())
        .step(open("a", TabRequest::Remembered), selects(1, "a"))
        .step(HeroIntent::SelectTab(HeroTab::History), [])
        .step(HeroIntent::Close, [])
        .assert_state(|vm| {
            assert_eq!(vm.cycle_target(TabStep::Next), None);
            assert!(!vm.is_open());
            assert_eq!(vm.remembered_tab("a"), Some(HeroTab::History));
        })
        // Another game starts on Overview.
        .step(open("b", TabRequest::Remembered), selects(3, "b"))
        .assert_state(|vm| assert_eq!(vm.tab(), Some(HeroTab::Overview)))
        .step(HeroIntent::Close, [])
        .step(open("a", TabRequest::Remembered), selects(5, "a"))
        .assert_state(|vm| assert_eq!(vm.tab(), Some(HeroTab::History)))
        .step(HeroIntent::Close, [])
        // The card's Edit button asks for Profiles explicitly.
        .step(
            open("a", TabRequest::Tab(HeroTab::Profiles)),
            selects(7, "a"),
        )
        .assert_state(|vm| {
            assert_eq!(vm.tab(), Some(HeroTab::Profiles));
            assert_eq!(vm.remembered_tab("a"), Some(HeroTab::Profiles));
        })
        .into_inner();
}

#[test]
fn opening_another_game_while_one_is_open_replaces_it() {
    Script::new(HeroDetailViewModel::default())
        .step(
            open_with("a", "1", TabRequest::Tab(HeroTab::Trainer)),
            selects_and_loads_metadata(1, "a", 1, "1"),
        )
        .step(
            open_with("b", "2", TabRequest::Remembered),
            selects_and_loads_metadata(2, "b", 2, "2"),
        )
        // Late replies for `a` are ignored.
        .step(profile_loaded(1), [])
        .step(metadata_loaded(1, Ok(store())), [])
        .assert_state(|vm| {
            assert_eq!(vm.game(), Some("b"));
            assert_eq!(vm.tab(), Some(HeroTab::Overview));
            assert_eq!(vm.remembered_tab("a"), Some(HeroTab::Trainer));
            assert!(vm.profile().is_some_and(Load::is_loading));
            assert!(vm.metadata().is_some_and(Load::is_loading));
        })
        .into_inner();
}

#[test]
fn reopening_the_open_game_only_changes_the_tab() {
    Script::new(HeroDetailViewModel::default())
        .step(open("a", TabRequest::Remembered), selects(1, "a"))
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
        // The shell routes a cycle through history with the same target.
        let target = vm.cycle_target(TabStep::Next);
        assert!(vm.reduce(HeroIntent::CycleTab(TabStep::Next)).is_empty());
        assert_eq!(target, vm.tab());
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
fn switching_profile_reloads_the_profile_but_keeps_store_metadata() {
    Script::new(HeroDetailViewModel::default())
        .step(
            open_with("a", "7", TabRequest::Remembered),
            selects_and_loads_metadata(1, "a", 1, "7"),
        )
        .step(
            HeroIntent::SelectProfile("a-alt".into()),
            selects(2, "a-alt"),
        )
        // The old profile's replies are stale; the game's metadata is not.
        .step(profile_loaded(1), [])
        .step(health_loaded(1), [])
        .step(metadata_loaded(1, Ok(store())), [])
        .assert_state(|vm| {
            assert_eq!(vm.active_profile(), Some("a-alt"));
            assert_eq!(vm.game(), Some("a"));
            assert!(vm.profile().is_some_and(Load::is_loading));
            assert!(vm.health().is_some_and(Load::is_loading));
            assert_eq!(vm.metadata(), Some(&Load::Ready(store())));
        })
        // A reply that lands after Close never applies.
        .step(HeroIntent::Close, [])
        .step(profile_loaded(2), [])
        .assert_state(|vm| assert!(!vm.is_open()))
        .into_inner();
}

#[test]
fn a_refresh_keeps_the_shown_values_and_ignores_older_metadata() {
    Script::new(HeroDetailViewModel::default())
        .step(
            open_with("a", "7", TabRequest::Remembered),
            selects_and_loads_metadata(1, "a", 1, "7"),
        )
        .step(profile_loaded(1), [])
        .step(health_loaded(1), [])
        .step(metadata_loaded(1, Ok(store())), [])
        .step(HeroIntent::Refresh, loads_and_metadata(2, "a", 2, "7"))
        .assert_state(|vm| {
            assert_eq!(vm.profile(), Some(&Load::Ready(profile())));
            assert_eq!(vm.health(), Some(&Load::Ready(health())));
            assert_eq!(vm.metadata(), Some(&Load::Ready(store())));
        })
        .step(metadata_loaded(1, Err(error())), [])
        .assert_state(|vm| assert_eq!(vm.metadata(), Some(&Load::Ready(store()))))
        .into_inner();
}

#[test]
fn selecting_the_active_or_a_blank_profile_does_not_reload() {
    Script::new(HeroDetailViewModel::default())
        .step(open("a", TabRequest::Remembered), selects(1, "a"))
        .step(HeroIntent::SelectProfile(" a ".into()), [])
        .step(HeroIntent::SelectProfile("  ".into()), [])
        .into_inner();
}

#[test]
fn profile_changes_reload_only_when_the_active_profile_may_be_affected() {
    Script::new(HeroDetailViewModel::default())
        .step(open("a", TabRequest::Remembered), selects(1, "a"))
        .step(profile_loaded(1), [])
        .step(HeroIntent::ProfilesChanged(vec!["b".into()]), [])
        .step(
            HeroIntent::ProfilesChanged(vec!["b".into(), "a".into()]),
            loads(2, "a"),
        )
        // A save of the shown profile keeps the summary on screen.
        .assert_state(|vm| assert_eq!(vm.profile(), Some(&Load::Ready(profile()))))
        .step(HeroIntent::ProfilesChanged(Vec::new()), loads(3, "a"))
        .step(HeroIntent::Close, [])
        .step(HeroIntent::ProfilesChanged(Vec::new()), [])
        .into_inner();
}

#[test]
fn launch_targets_the_active_profile_and_shows_the_launch_tab() {
    Script::new(HeroDetailViewModel::default())
        .step(open("a", TabRequest::Remembered), selects(1, "a"))
        .step(
            HeroIntent::SelectProfile("a-alt".into()),
            selects(2, "a-alt"),
        )
        // The profile is still loading: the launch flow validates on its own.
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
        .step(
            open("a", TabRequest::Tab(HeroTab::History)),
            selects(1, "a"),
        )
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

#[test]
fn a_rename_follows_the_hero_anchor_without_replacing_another_active_profile() {
    let _ = Script::new(HeroDetailViewModel::default())
        .step(
            open("a", TabRequest::Tab(HeroTab::Profiles)),
            selects(1, "a"),
        )
        .step(
            HeroIntent::SelectProfile("alternate".into()),
            selects(2, "alternate"),
        )
        .step(
            HeroIntent::ProfileRenamed {
                from: "a".into(),
                to: "renamed".into(),
            },
            [],
        )
        .assert_state(|vm| {
            assert_eq!(vm.game(), Some("renamed"));
            assert_eq!(vm.active_profile(), Some("alternate"));
            assert_eq!(vm.remembered_tab("a"), None);
            assert_eq!(vm.remembered_tab("renamed"), Some(HeroTab::Profiles));
        })
        .step(
            HeroIntent::ProfileRenamed {
                from: "alternate".into(),
                to: "a-alt".into(),
            },
            loads(3, "a-alt"),
        )
        .assert_state(|vm| assert_eq!(vm.active_profile(), Some("a-alt")));
}
