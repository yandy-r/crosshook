use super::*;
use crate::install::InstallTab;
use crate::launch::options::LaunchSubTab;
use crate::library::LibraryFilter;
use crate::settings::SettingsSection;
use crate::testing::Script;

fn library_with(filter: LibraryFilter) -> RouteState<&'static str> {
    let mut state = RouteState::page("library");
    state.library_filter = filter;
    state
}

const TRANSITION: [NavigationEffect; 2] = [
    NavigationEffect::Autosave(AutosaveEvent::Flush),
    NavigationEffect::RestoreRoute,
];

#[test]
fn navigation_restores_library_viewport_and_hero_tab() {
    let library = RouteState::page("library");
    let mut hero = library.clone();
    hero.hero = Some(HeroLocation::new("game", HeroTab::Trainer));

    let viewport = Viewport {
        scroll_y: -540.0,
        selection: Some("game".into()),
    };
    let _ = Script::new(NavHistory::new(library.clone()))
        .assert_state(|history| {
            assert!(!history.will_navigate(&Navigation::Back));
            assert!(!history.will_navigate(&Navigation::Forward));
            assert!(!history.will_navigate(&Navigation::Push(library.clone())));
            assert!(!history.will_navigate(&Navigation::RememberViewport(viewport.clone())));
            assert!(history.will_navigate(&Navigation::Push(hero.clone())));
        })
        .step(Navigation::RememberViewport(viewport.clone()), [])
        .step(Navigation::Back, [])
        .step(Navigation::Push(library.clone()), [])
        .assert_state(|history| assert_eq!(history.current().viewport, viewport))
        .step(Navigation::Push(hero.clone()), TRANSITION)
        .assert_state(|history| assert!(history.will_navigate(&Navigation::Back)))
        .step(Navigation::Back, TRANSITION)
        .assert_state(|history| {
            assert_eq!(history.current().viewport, viewport);
            assert!(history.will_navigate(&Navigation::Forward));
        })
        .step(Navigation::Forward, TRANSITION)
        .assert_state(|history| assert_eq!(history.current(), &hero))
        .step(Navigation::Forward, [])
        .step(Navigation::Back, TRANSITION)
        .step(Navigation::Push(RouteState::page("settings")), TRANSITION)
        .step(Navigation::Forward, []);
}

#[test]
fn redirects_replace_the_current_entry_and_coalesce_matching_neighbors() {
    let page = RouteState::page;
    let _ = Script::new(NavHistory::new(page(0)))
        .step(Navigation::Push(page(1)), TRANSITION)
        .step(Navigation::Redirect(page(2)), TRANSITION)
        .step(Navigation::Redirect(page(2)), [])
        .step(Navigation::Back, TRANSITION)
        .assert_state(|history| assert_eq!(history.current(), &page(0)))
        .step(Navigation::Redirect(page(2)), TRANSITION)
        .step(Navigation::Forward, [])
        .step(Navigation::Push(page(3)), TRANSITION)
        .step(Navigation::Redirect(page(2)), TRANSITION)
        .step(Navigation::Back, []);
}

#[test]
fn history_discards_the_oldest_entry_at_the_cap() {
    let mut script = Script::new(NavHistory::new(RouteState::page(0)));
    for n in 1..=HISTORY_CAP + 10 {
        script = script.step(Navigation::Push(RouteState::page(n)), TRANSITION);
    }
    for _ in 0..HISTORY_CAP {
        script = script.step(Navigation::Back, TRANSITION);
    }
    script = script
        .step(Navigation::Back, [])
        .assert_state(|history| assert_eq!(history.current().route, 10));
    for _ in 0..HISTORY_CAP {
        script = script.step(Navigation::Forward, TRANSITION);
    }
    let _ = script
        .step(Navigation::Forward, [])
        .assert_state(|history| assert_eq!(history.current().route, HISTORY_CAP + 10));
}

#[test]
fn library_filter_is_a_location_so_back_returns_to_the_previous_filter() {
    let all = library_with(LibraryFilter::All);
    let favorites = library_with(LibraryFilter::Favorites);
    let running = library_with(LibraryFilter::CurrentlyRunning);
    let _ = Script::new(NavHistory::new(all.clone()))
        .assert_state(|history| {
            assert!(!history.will_navigate(&Navigation::Push(all.clone())));
            assert!(history.will_navigate(&Navigation::Push(favorites.clone())));
        })
        // Re-selecting the active filter is a no-op, not a history entry.
        .step(Navigation::Push(all.clone()), [])
        .step(Navigation::Push(favorites.clone()), TRANSITION)
        .assert_state(|history| assert_eq!(history.current(), &favorites))
        .step(Navigation::Push(running.clone()), TRANSITION)
        .step(Navigation::Back, TRANSITION)
        .assert_state(|history| assert_eq!(history.current(), &favorites))
        .step(Navigation::Back, TRANSITION)
        .assert_state(|history| assert_eq!(history.current(), &all))
        .step(Navigation::Forward, TRANSITION)
        .assert_state(|history| assert_eq!(history.current(), &favorites));
}

#[test]
fn a_toolbar_filter_change_is_remembered_without_a_history_entry() {
    let all = library_with(LibraryFilter::All);
    let favorites = library_with(LibraryFilter::Favorites);
    let running = library_with(LibraryFilter::CurrentlyRunning);
    // The toolbar sets Favorites on the All entry; a quick-filter Push to
    // Currently Playing must leave Favorites (not All) as the Back target,
    // and the Remember step itself adds no entry.
    let _ = Script::new(NavHistory::new(all))
        .step(
            Navigation::RememberLibraryFilter(LibraryFilter::Favorites),
            [],
        )
        .assert_state(|history| {
            assert_eq!(history.current(), &favorites);
            assert!(!history.can_go_back());
            assert!(!history.will_navigate(&Navigation::Push(favorites.clone())));
        })
        .step(Navigation::Push(running), TRANSITION)
        .step(Navigation::Back, TRANSITION)
        .assert_state(|history| assert_eq!(history.current(), &favorites));
}

#[test]
fn settings_section_is_a_location_so_back_returns_to_the_previous_section() {
    fn settings_with(section: SettingsSection) -> RouteState<&'static str> {
        let mut state = RouteState::page("settings");
        state.settings_section = Some(section);
        state
    }
    let general = settings_with(SettingsSection::General);
    let appearance = settings_with(SettingsSection::Appearance);
    let _ = Script::new(NavHistory::new(general.clone()))
        .assert_state(|history| {
            assert!(!history.will_navigate(&Navigation::Push(general.clone())));
            assert!(history.will_navigate(&Navigation::Push(appearance.clone())));
        })
        .step(Navigation::Push(general.clone()), [])
        .step(Navigation::Push(appearance.clone()), TRANSITION)
        .step(Navigation::Back, TRANSITION)
        .assert_state(|history| assert_eq!(history.current(), &general))
        .step(
            Navigation::RememberSettingsSection(SettingsSection::Profiles),
            [],
        )
        .assert_state(|history| {
            assert_eq!(
                history.current().settings_section,
                Some(SettingsSection::Profiles)
            );
            assert!(history.can_go_forward());
        });
}

#[test]
fn a_profile_rename_rewrites_old_entries_without_a_navigation_step() {
    let mut library = RouteState::page("library");
    library.viewport.selection = Some("old".into());
    let mut hero = RouteState::page("library");
    hero.hero = Some(HeroLocation::new("old", HeroTab::Profiles));
    let _ = Script::new(NavHistory::new(library))
        .step(Navigation::Push(hero), TRANSITION)
        .step(Navigation::Back, TRANSITION)
        .step(
            Navigation::ProfileRenamed {
                from: "old".into(),
                to: "new".into(),
            },
            [],
        )
        .assert_state(|history| {
            assert_eq!(history.current().viewport.selection.as_deref(), Some("new"));
        })
        .step(Navigation::Forward, TRANSITION)
        .assert_state(|history| {
            assert_eq!(history.current().hero.as_ref().unwrap().profile, "new");
            assert_eq!(history.back_len(), 1);
        });
}

#[test]
fn install_tab_is_a_location_so_back_returns_to_the_previous_tab() {
    fn install_with(tab: InstallTab) -> RouteState<&'static str> {
        let mut state = RouteState::page("install");
        state.install_tab = tab;
        state
    }
    let install = install_with(InstallTab::Install);
    let update = install_with(InstallTab::Update);
    let run = install_with(InstallTab::RunExecutable);
    let _ = Script::new(NavHistory::new(install.clone()))
        .assert_state(|history| {
            assert_eq!(history.current().install_tab, InstallTab::Install);
            assert!(!history.will_navigate(&Navigation::Push(install.clone())));
            assert!(history.will_navigate(&Navigation::Push(update.clone())));
        })
        .step(Navigation::Push(install.clone()), [])
        // Re-selecting the shown tab is the same location: no entry.
        .step(Navigation::Push(install.clone()), [])
        .step(Navigation::Push(update.clone()), TRANSITION)
        .step(Navigation::Push(run.clone()), TRANSITION)
        .assert_state(|history| assert_eq!(history.back_len(), 2))
        .step(Navigation::Back, TRANSITION)
        .assert_state(|history| {
            assert_eq!(history.current().install_tab, InstallTab::Update);
            assert!(history.can_go_forward());
        })
        .step(Navigation::Forward, TRANSITION)
        .assert_state(|history| {
            assert_eq!(history.current().install_tab, InstallTab::RunExecutable);
        })
        // A tab change captured on departure is remembered without an entry.
        .step(Navigation::RememberInstallTab(InstallTab::Update), [])
        .assert_state(|history| {
            assert_eq!(history.current().install_tab, InstallTab::Update);
            assert_eq!(history.forward_len(), 0, "no navigation happened");
        });
}

#[test]
fn other_routes_keep_the_default_install_tab_and_back_restores_the_tab() {
    let other = RouteState::page("health");
    assert_eq!(other.install_tab, InstallTab::Install, "the page default");
    let mut history = NavHistory::new(RouteState::page("install"));
    let _ = history.reduce(Navigation::RememberInstallTab(InstallTab::Update));
    let _ = history.reduce(Navigation::Push(other));
    assert_eq!(history.current().install_tab, InstallTab::Install);
    // A Back to the Install entry restores the tab it was left with.
    let _ = history.reduce(Navigation::Back);
    assert_eq!(history.current().route, "install");
    assert_eq!(history.current().install_tab, InstallTab::Update);
}

fn hero_at(tab: HeroTab, sub_tab: Option<LaunchSubTab>) -> RouteState<&'static str> {
    let mut route = RouteState::page("library");
    let location = HeroLocation::new("game", tab);
    route.hero = Some(match sub_tab {
        Some(sub_tab) => location.with_launch_tab(sub_tab),
        None => location,
    });
    route
}

#[test]
fn hero_tabs_and_launch_sub_tabs_are_locations_so_back_and_forward_walk_them() {
    let overview = hero_at(HeroTab::Overview, None);
    let launch = hero_at(HeroTab::LaunchOptions, Some(LaunchSubTab::Offline));
    let mangohud = hero_at(HeroTab::LaunchOptions, Some(LaunchSubTab::MangoHud));
    let _ = Script::new(NavHistory::new(overview.clone()))
        .step(Navigation::Push(launch.clone()), TRANSITION)
        .step(Navigation::Push(mangohud.clone()), TRANSITION)
        // Re-selecting the shown sub-tab is the same location.
        .step(Navigation::Push(mangohud.clone()), [])
        .assert_state(|history| assert_eq!(history.back_len(), 2))
        .step(Navigation::Back, TRANSITION)
        .assert_state(|history| assert_eq!(history.current(), &launch))
        .step(Navigation::Back, TRANSITION)
        .assert_state(|history| assert_eq!(history.current(), &overview))
        .step(Navigation::Forward, TRANSITION)
        .step(Navigation::Forward, TRANSITION)
        .assert_state(|history| assert_eq!(history.current(), &mangohud));
}

#[test]
fn a_sub_tab_is_remembered_only_on_the_launch_options_tab() {
    let _ = Script::new(NavHistory::new(hero_at(HeroTab::LaunchOptions, None)))
        .step(
            Navigation::RememberLaunchSubTab(LaunchSubTab::Gamescope),
            [],
        )
        .assert_state(|history| {
            assert_eq!(
                history.current(),
                &hero_at(HeroTab::LaunchOptions, Some(LaunchSubTab::Gamescope))
            );
        })
        // Leaving the tab drops its sub-tab; other tabs never take one.
        .step(Navigation::RememberHeroTab(HeroTab::Overview), [])
        .step(Navigation::RememberLaunchSubTab(LaunchSubTab::MangoHud), [])
        .assert_state(|history| {
            assert_eq!(history.current(), &hero_at(HeroTab::Overview, None));
        })
        // Re-remembering the same tab keeps the captured sub-tab.
        .step(Navigation::RememberHeroTab(HeroTab::LaunchOptions), [])
        .step(Navigation::RememberLaunchSubTab(LaunchSubTab::Offline), [])
        .step(Navigation::RememberHeroTab(HeroTab::LaunchOptions), [])
        .assert_state(|history| {
            assert_eq!(
                history.current(),
                &hero_at(HeroTab::LaunchOptions, Some(LaunchSubTab::Offline))
            );
        });
    assert_eq!(
        HeroLocation::new("game", HeroTab::Trainer).with_launch_tab(LaunchSubTab::Offline),
        HeroLocation::new("game", HeroTab::Trainer)
    );
}

#[test]
fn back_by_leaves_every_tab_entry_of_a_hero_page_in_one_transition() {
    let library = RouteState::page("library");
    let overview = hero_at(HeroTab::Overview, None);
    let launch = hero_at(HeroTab::LaunchOptions, Some(LaunchSubTab::Offline));
    let mut history = Script::new(NavHistory::new(library.clone()))
        .step(Navigation::Push(overview.clone()), TRANSITION)
        .step(Navigation::Push(launch.clone()), TRANSITION)
        .step(Navigation::BackBy(3), [])
        .step(Navigation::BackBy(0), [])
        .into_inner();
    let steps = history.back_steps_to(|entry| entry.hero.is_none());
    assert_eq!(steps, Some(2));
    assert_eq!(
        history.back_steps_to(|entry| entry.route == "settings"),
        None
    );
    let _ = Script::new(std::mem::replace(
        &mut history,
        NavHistory::new(RouteState::page("x")),
    ))
    .step(Navigation::BackBy(2), TRANSITION)
    .assert_state(|history| {
        assert_eq!(history.current(), &library);
        assert_eq!(history.forward_len(), 2);
    })
    // Forward walks the skipped tabs back in order.
    .step(Navigation::Forward, TRANSITION)
    .assert_state(|history| assert_eq!(history.current(), &overview))
    .step(Navigation::Forward, TRANSITION)
    .assert_state(|history| assert_eq!(history.current(), &launch));
}

#[test]
fn a_push_after_back_by_clears_the_skipped_entries() {
    let library = RouteState::page("library");
    let launch = hero_at(HeroTab::LaunchOptions, Some(LaunchSubTab::Offline));
    let _ = Script::new(NavHistory::new(library))
        .step(
            Navigation::Push(hero_at(HeroTab::Overview, None)),
            TRANSITION,
        )
        .step(Navigation::Push(launch), TRANSITION)
        .step(Navigation::BackBy(2), TRANSITION)
        .step(Navigation::Push(RouteState::page("settings")), TRANSITION)
        .assert_state(|history| {
            assert_eq!(history.forward_len(), 0);
            assert_eq!(history.back_len(), 1);
        });
}
