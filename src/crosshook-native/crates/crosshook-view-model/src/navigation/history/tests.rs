use super::*;
use crate::testing::Script;

const TRANSITION: [NavigationEffect; 2] = [
    NavigationEffect::Autosave(AutosaveEvent::Flush),
    NavigationEffect::RestoreRoute,
];

#[test]
fn navigation_restores_library_viewport_and_hero_tab() {
    let library = RouteState::page("library");
    let mut hero = library.clone();
    hero.hero = Some(HeroLocation {
        profile: "game".into(),
        tab: HeroTab::Trainer,
    });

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
fn a_profile_rename_rewrites_old_entries_without_a_navigation_step() {
    let mut library = RouteState::page("library");
    library.viewport.selection = Some("old".into());
    let mut hero = RouteState::page("library");
    hero.hero = Some(HeroLocation {
        profile: "old".into(),
        tab: HeroTab::Profiles,
    });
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
