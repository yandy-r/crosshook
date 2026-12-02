use super::*;
use crate::launch::LaunchMethod;
use crate::testing::Script;

fn guidance(command: &str) -> InstallGuidance {
    InstallGuidance {
        description: format!("Install {command} on the host."),
        install_command: Some(format!("sudo pacman -S {command}")),
        docs_url: Some("https://example.test/docs".to_owned()),
    }
}

fn deck_caveats() -> DeckCaveats {
    DeckCaveats {
        description: "CrossHook works on Steam Deck desktop mode today.".to_owned(),
        items: vec!["Black screen until Shader Pre-Caching completes".to_owned()],
        docs_url: Some("https://github.com/ValveSoftware/gamescope/issues".to_owned()),
    }
}

fn tool(id: &str, required: bool, with_guidance: bool) -> ToolNag {
    ToolNag {
        tool_id: id.to_owned(),
        display_name: id.to_uppercase(),
        is_required: required,
        guidance: with_guidance.then(|| guidance(id)),
    }
}

/// What the probe reports for the Classic matrix (`readiness/system.rs`):
/// umu guidance only when umu-run is missing under Flatpak, the caveats only
/// on a Steam Deck. A dismissal is modelled the way the service applies it:
/// the guidance is gone from the result.
fn inputs(
    steam_deck: bool,
    umu_missing: bool,
    umu_dismissed: bool,
    deck_dismissed: bool,
) -> NagInputs {
    NagInputs {
        readiness: Readiness {
            checked_at: Some("2026-12-02 10:00".to_owned()),
            umu: (umu_missing && !umu_dismissed).then(|| guidance("umu-launcher")),
            deck_caveats: (steam_deck && !deck_dismissed).then(deck_caveats),
            tools: Vec::new(),
            steam_client: true,
            umu_available: !umu_missing,
        },
        platform: PlatformFacts {
            flatpak: true,
            steam_deck,
            ..PlatformFacts::default()
        },
        persisted_dismissals: BTreeSet::new(),
    }
}

fn load(vm: &mut NagRegistry, inputs: NagInputs) {
    let [Effect::Load(id)] = vm.reduce(Intent::Reload)[..] else {
        panic!("expected a probe request");
    };
    vm.reduce(Intent::Loaded(id, Ok(inputs)));
}

fn everything(steam_deck: bool, umu_missing: bool) -> NagInputs {
    let mut value = inputs(steam_deck, umu_missing, false, false);
    value.readiness.tools = vec![
        tool("gamescope", true, false),
        tool("mangohud", false, true),
        tool("gamemode", false, false),
    ];
    value
}

fn ids(nags: &[Nag]) -> Vec<NagId> {
    nags.iter().map(Nag::id).collect()
}

const ALL: &[Surface] = &[
    Surface::Library,
    Surface::HostTools,
    Surface::Launch,
    Surface::Settings,
];

#[test]
fn decision_table_matches_the_classic_conditions() {
    for steam_deck in [false, true] {
        for umu_missing in [false, true] {
            for (umu_dismissed, deck_dismissed) in
                [(false, false), (true, false), (false, true), (true, true)]
            {
                let mut vm = NagRegistry::default();
                load(
                    &mut vm,
                    inputs(steam_deck, umu_missing, umu_dismissed, deck_dismissed),
                );
                let mut expected = Vec::new();
                if umu_missing && !umu_dismissed {
                    expected.push(NagId::UmuInstall);
                }
                if steam_deck && !deck_dismissed {
                    expected.push(NagId::SteamDeckCaveats);
                }
                for surface in [Surface::Library, Surface::HostTools] {
                    assert_eq!(
                        ids(&vm.nags_for(surface, None)),
                        expected,
                        "deck={steam_deck} umu_missing={umu_missing} \
                         umu_dismissed={umu_dismissed} deck_dismissed={deck_dismissed} on {surface:?}"
                    );
                }
                // Settings never shows a nag; the launch area shows the umu
                // nag only for a `proton_run` profile.
                assert!(vm.nags_for(Surface::Settings, None).is_empty());
                let launch = ids(&vm.nags_for(Surface::Launch, None));
                assert_eq!(
                    launch,
                    expected
                        .iter()
                        .filter(|id| **id != NagId::UmuInstall)
                        .cloned()
                        .collect::<Vec<_>>(),
                    "umu nag needs a proton_run profile"
                );
                let proton = ids(&vm.nags_for(Surface::Launch, Some(LaunchMethod::ProtonRun)));
                assert_eq!(proton, expected);
                for method in [LaunchMethod::SteamApplaunch, LaunchMethod::Native] {
                    assert_eq!(
                        ids(&vm.nags_for(Surface::Launch, Some(method))),
                        launch,
                        "umu-run is not used by {method:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn tools_missing_show_on_host_tools_and_only_the_relevant_ones_in_the_launch_area() {
    let mut vm = NagRegistry::default();
    load(&mut vm, everything(false, false));
    assert_eq!(
        ids(&vm.nags_for(Surface::Library, None)),
        Vec::<NagId>::new(),
        "the Library does not list tools"
    );
    assert_eq!(
        ids(&vm.nags_for(Surface::HostTools, None)),
        [
            NagId::Tool("gamescope".to_owned()),
            NagId::Tool("mangohud".to_owned()),
            NagId::Tool("gamemode".to_owned()),
        ]
    );
    assert_eq!(
        ids(&vm.nags_for(Surface::Launch, Some(LaunchMethod::ProtonRun))),
        [
            // required, and optional with guidance: gamemode is optional
            // and has no command to offer.
            NagId::Tool("gamescope".to_owned()),
            NagId::Tool("mangohud".to_owned()),
        ]
    );
    assert!(vm.nags_for(Surface::Settings, None).is_empty());
}

#[test]
fn nags_come_in_show_order_and_carry_their_guidance() {
    let mut vm = NagRegistry::default();
    load(&mut vm, everything(true, true));
    let nags = vm.nags_for(Surface::HostTools, None);
    assert_eq!(
        ids(&nags),
        [
            NagId::UmuInstall,
            NagId::SteamDeckCaveats,
            NagId::Tool("gamescope".to_owned()),
            NagId::Tool("mangohud".to_owned()),
            NagId::Tool("gamemode".to_owned()),
        ]
    );
    assert_eq!(
        nags[0]
            .guidance()
            .and_then(|g| g.install_command.as_deref()),
        Some("sudo pacman -S umu-launcher")
    );
    assert!(nags[1].guidance().is_none());
    assert!(nags[3].guidance().is_some());
    assert!(nags[4].guidance().is_none());
}

#[test]
fn nothing_is_active_before_the_first_probe() {
    let vm = NagRegistry::default();
    for surface in ALL {
        assert!(vm.nags_for(*surface, None).is_empty());
    }
    assert!(!vm.gamescope_banner());
    assert!(vm.platform_status().is_none());
    assert!(!vm.can_reset());
}

#[test]
fn a_dismissal_hides_at_once_and_comes_back_when_the_write_fails() {
    let offline = ServiceError::new(
        crate::ServiceErrorKind::Unavailable,
        "Offline mode is enabled",
    );
    let script = Script::new(NagRegistry::default())
        .step(Intent::Reload, [Effect::Load(1)])
        .step(Intent::Loaded(1, Ok(everything(false, true))), [])
        .assert_state(|vm| {
            assert_eq!(
                ids(&vm.nags_for(Surface::Library, None)),
                [NagId::UmuInstall]
            );
        })
        .step(
            Intent::Dismiss(NagId::UmuInstall),
            [Effect::Dismiss(NagId::UmuInstall)],
        )
        .assert_state(|vm| {
            assert!(
                vm.nags_for(Surface::Library, None).is_empty(),
                "hidden on the same reduce"
            );
            assert!(!vm.can_reset(), "the dismissal write is in flight");
        })
        // A second click on the hidden nag writes nothing twice.
        .step(Intent::Dismiss(NagId::UmuInstall), [])
        .step(
            Intent::Dismissed(NagId::UmuInstall, Err(offline.clone())),
            [],
        )
        .assert_state(|vm| {
            assert_eq!(
                ids(&vm.nags_for(Surface::Library, None)),
                [NagId::UmuInstall],
                "the nag reappears"
            );
            assert_eq!(vm.dismiss_error(), Some((NagId::UmuInstall, &offline)));
            assert!(!vm.can_reset(), "nothing was persisted");
        })
        .step(Intent::ClearErrors, [])
        .assert_state(|vm| assert!(vm.dismiss_error().is_none()));
    let _ = script.into_inner();
}

#[test]
fn a_successful_dismissal_stays_hidden_across_reloads() {
    let _ = Script::new(NagRegistry::default())
        .step(Intent::Reload, [Effect::Load(1)])
        .step(Intent::Loaded(1, Ok(everything(false, true))), [])
        .step(
            Intent::Dismiss(NagId::UmuInstall),
            [Effect::Dismiss(NagId::UmuInstall)],
        )
        // A probe that raced the write still reports the guidance.
        .step(Intent::Reload, [Effect::Load(2)])
        .step(Intent::Loaded(2, Ok(everything(false, true))), [])
        .assert_state(|vm| assert!(vm.nags_for(Surface::Library, None).is_empty()))
        .step(Intent::Dismissed(NagId::UmuInstall, Ok(())), [])
        .step(Intent::Reload, [Effect::Load(3)])
        .step(Intent::Loaded(3, Ok(everything(false, false))), [])
        .assert_state(|vm| {
            assert!(vm.nags_for(Surface::Library, None).is_empty());
            assert!(vm.dismiss_error().is_none());
            assert!(vm.can_reset(), "the dismissal can be restored");
        });
}

#[test]
fn each_nag_dismisses_by_its_own_key() {
    let mut vm = NagRegistry::default();
    load(&mut vm, everything(true, true));
    for id in [
        NagId::UmuInstall,
        NagId::SteamDeckCaveats,
        NagId::Tool("mangohud".to_owned()),
    ] {
        assert_eq!(
            vm.reduce(Intent::Dismiss(id.clone())),
            vec![Effect::Dismiss(id.clone())]
        );
        vm.reduce(Intent::Dismissed(id.clone(), Ok(())));
        assert!(
            !vm.nags_for(Surface::HostTools, None)
                .iter()
                .any(|nag| nag.id() == id),
            "{id:?} stays dismissed"
        );
    }
    assert_eq!(
        ids(&vm.nags_for(Surface::HostTools, None)),
        [
            NagId::Tool("gamescope".to_owned()),
            NagId::Tool("gamemode".to_owned()),
        ]
    );
    assert_eq!(NagId::UmuInstall.key(), Some("umu_run"));
    assert_eq!(NagId::SteamDeckCaveats.key(), Some("steam_deck_caveats"));
    assert_eq!(NagId::Tool("gamescope".to_owned()).key(), Some("gamescope"));
    assert_eq!(NagId::GamescopeSession.key(), None);
}

#[test]
fn the_gamescope_banner_needs_a_gamescope_session_and_is_session_only() {
    let mut inside = everything(false, false);
    inside.platform.gamescope = true;
    let mut vm = NagRegistry::default();
    load(&mut vm, everything(false, false));
    assert!(!vm.gamescope_banner(), "outside gamescope: no banner");
    load(&mut vm, inside);
    assert!(
        vm.gamescope_banner(),
        "inside gamescope (GAMESCOPE_WAYLAND_DISPLAY)"
    );
    assert_eq!(
        vm.reduce(Intent::Dismiss(NagId::GamescopeSession)),
        Vec::<Effect>::new(),
        "a session-only dismissal never reaches the service"
    );
    assert!(!vm.gamescope_banner());
    assert!(!vm.can_reset(), "nothing was persisted for it");
    load(&mut vm, everything(false, false));
    assert!(!vm.gamescope_banner(), "still hidden for this session");
}

#[test]
fn the_live_refresh_updates_gamescope_and_background_only() {
    use BackgroundProtection::{Denied, Granted};
    let mut inside = everything(false, false);
    inside.platform.gamescope = true;
    inside.platform.background = Granted;
    let mut vm = NagRegistry::default();
    load(&mut vm, everything(false, false));
    let status = vm.platform_status().expect("loaded");
    assert_eq!(
        (
            status.flatpak,
            status.steam_client,
            status.umu_available,
            status.background
        ),
        (true, true, true, BackgroundProtection::Pending)
    );
    assert_eq!(
        vm.reduce(Intent::RefreshPlatform),
        vec![Effect::RefreshPlatform(1)]
    );
    assert_eq!(
        vm.reduce(Intent::PlatformLoaded(
            1,
            PlatformLive {
                gamescope: true,
                background: Granted,
            }
        )),
        Vec::<Effect>::new()
    );
    assert!(vm.gamescope_banner());
    assert_eq!(vm.platform_status().map(|s| s.background), Some(Granted));
    // A stale answer cannot undo a newer one.
    assert_eq!(
        vm.reduce(Intent::RefreshPlatform),
        vec![Effect::RefreshPlatform(2)]
    );
    vm.reduce(Intent::PlatformLoaded(
        2,
        PlatformLive {
            gamescope: false,
            background: Denied,
        },
    ));
    vm.reduce(Intent::PlatformLoaded(
        1,
        PlatformLive {
            gamescope: true,
            background: Granted,
        },
    ));
    assert!(!vm.gamescope_banner());
    assert_eq!(vm.platform_status().map(|s| s.background), Some(Denied));
    assert_eq!(
        vm.reduce(Intent::Loaded(2, Ok(inside))),
        Vec::<Effect>::new(),
        "a stale probe is dropped"
    );
    assert!(!vm.gamescope_banner());
}

#[test]
fn a_failed_probe_keeps_the_previous_inputs_and_reports_why() {
    let broken = ServiceError::new(crate::ServiceErrorKind::Io, "readiness probe failed");
    let mut vm = NagRegistry::default();
    assert_eq!(vm.reduce(Intent::Reload), vec![Effect::Load(1)]);
    vm.reduce(Intent::Loaded(1, Err(broken.clone())));
    assert!(vm.platform_status().is_none());
    assert_eq!(vm.load_error(), Some(&broken));
    load(&mut vm, everything(false, true));
    assert!(vm.load_error().is_none());
    let [Effect::Load(id)] = vm.reduce(Intent::Reload)[..] else {
        panic!("probe");
    };
    vm.reduce(Intent::Loaded(id, Err(broken.clone())));
    assert_eq!(
        ids(&vm.nags_for(Surface::Library, None)),
        [NagId::UmuInstall]
    );
    assert_eq!(vm.load_error(), Some(&broken));
    // Not a notice: it survives ClearErrors and goes when a probe succeeds.
    vm.reduce(Intent::ClearErrors);
    assert_eq!(vm.load_error(), Some(&broken));
    load(&mut vm, everything(false, false));
    assert!(vm.load_error().is_none());
}

#[test]
fn reset_restores_every_nag_and_probes_again() {
    let mut dismissed = everything(true, true);
    dismissed.readiness.umu = None;
    dismissed.readiness.deck_caveats = None;
    dismissed
        .persisted_dismissals
        .extend(["umu_run".to_owned(), "steam_deck_caveats".to_owned()]);
    let script = Script::new(NagRegistry::default())
        .step(Intent::Reload, [Effect::Load(1)])
        .step(Intent::Loaded(1, Ok(dismissed)), [])
        .assert_state(|vm| {
            // Only the two legacy nags were dismissed; the tools still nag.
            assert_eq!(
                ids(&vm.nags_for(Surface::HostTools, None)),
                [
                    NagId::Tool("gamescope".to_owned()),
                    NagId::Tool("mangohud".to_owned()),
                    NagId::Tool("gamemode".to_owned()),
                ]
            );
            assert!(vm.nags_for(Surface::Library, None).is_empty());
            assert!(vm.can_reset());
        });
    let mut vm = script.into_inner();
    assert_eq!(
        vm.reduce(Intent::ResetDismissals),
        vec![Effect::ResetDismissals]
    );
    assert!(vm.is_resetting());
    assert!(!vm.can_reset(), "one reset at a time");
    assert_eq!(vm.reduce(Intent::ResetDismissals), Vec::<Effect>::new());
    // A failed reset keeps the dismissals and says why.
    let denied = ServiceError::new(
        crate::ServiceErrorKind::Unavailable,
        "metadata store unavailable",
    );
    vm.reduce(Intent::DismissalsReset(Err(denied.clone())));
    assert!(!vm.is_resetting());
    assert_eq!(vm.reset_error(), Some(&denied));
    assert!(vm.can_reset());
    assert_eq!(
        vm.reduce(Intent::ResetDismissals),
        vec![Effect::ResetDismissals]
    );
    assert!(matches!(
        vm.reduce(Intent::DismissalsReset(Ok(())))[..],
        [Effect::Load(2)]
    ));
    assert!(!vm.can_reset(), "until a probe reports a dismissal again");
    vm.reduce(Intent::Loaded(2, Ok(everything(true, true))));
    assert_eq!(
        ids(&vm.nags_for(Surface::HostTools, None)),
        [
            NagId::UmuInstall,
            NagId::SteamDeckCaveats,
            NagId::Tool("gamescope".to_owned()),
            NagId::Tool("mangohud".to_owned()),
            NagId::Tool("gamemode".to_owned()),
        ]
    );
    assert!(vm.reset_error().is_none());
}

#[test]
fn a_session_dismissal_counts_as_restorable_even_when_the_probe_has_not_seen_it() {
    let mut vm = NagRegistry::default();
    load(&mut vm, everything(false, true));
    assert!(!vm.can_reset());
    vm.reduce(Intent::Dismiss(NagId::UmuInstall));
    assert!(!vm.can_reset(), "the dismissal write is in flight");
    vm.reduce(Intent::Dismissed(NagId::UmuInstall, Ok(())));
    assert!(
        vm.can_reset(),
        "the written dismissal is restorable before the next probe sees it"
    );
}

#[test]
fn platform_status_mirrors_the_inputs() {
    let mut value = everything(true, true);
    value.platform = PlatformFacts {
        flatpak: true,
        steam_deck: true,
        gamescope: true,
        unshare_net: false,
        background: BackgroundProtection::Denied,
    };
    value.readiness.steam_client = false;
    let status = value.platform_status();
    assert_eq!(
        (
            status.flatpak,
            status.steam_deck,
            status.gamescope,
            status.unshare_net,
            status.steam_client,
            status.umu_available,
            status.background,
        ),
        (
            true,
            true,
            true,
            false,
            false,
            false,
            BackgroundProtection::Denied
        )
    );
    let mut vm = NagRegistry::default();
    load(&mut vm, value);
    assert_eq!(vm.platform_status(), Some(status));
    assert_eq!(vm.checked_at(), Some("2026-12-02 10:00"));
}

#[test]
fn a_persisted_tool_dismissal_keeps_a_required_reminder_hidden_after_a_restart() {
    // A required tool the user dismissed earlier: the service removed its
    // guidance but kept its row, and the bridge loaded the SQLite key.
    let mut after_restart = everything(false, false);
    after_restart.readiness.tools = vec![
        tool("winetricks", true, false),
        tool("mangohud", false, true),
    ];
    after_restart
        .persisted_dismissals
        .insert("winetricks".to_owned());
    let mut vm = NagRegistry::default();
    load(&mut vm, after_restart);
    assert_eq!(
        ids(&vm.nags_for(Surface::HostTools, None)),
        [NagId::Tool("mangohud".to_owned())],
        "a persisted dismissal is not a nag on Host tools"
    );
    assert_eq!(
        ids(&vm.nags_for(Surface::Launch, Some(LaunchMethod::ProtonRun))),
        [NagId::Tool("mangohud".to_owned())],
        "nor in the launch area, even though the tool is required"
    );
    assert!(vm.can_reset(), "the dismissal can be restored");
    // The reset restores it: the key is gone at once (a plain reminder until
    // the probe brings the guidance back).
    vm.reduce(Intent::ResetDismissals);
    let [Effect::Load(id)] = vm.reduce(Intent::DismissalsReset(Ok(())))[..] else {
        panic!("a probe after the reset");
    };
    assert_eq!(
        ids(&vm.nags_for(Surface::Launch, Some(LaunchMethod::ProtonRun))),
        [
            NagId::Tool("winetricks".to_owned()),
            NagId::Tool("mangohud".to_owned())
        ],
        "winetricks is restored by the reset, before the probe answers"
    );
    let mut restored = everything(false, false);
    restored.readiness.tools = vec![
        tool("winetricks", true, true),
        tool("mangohud", false, true),
    ];
    vm.reduce(Intent::Loaded(id, Ok(restored)));
    assert_eq!(
        ids(&vm.nags_for(Surface::Launch, Some(LaunchMethod::ProtonRun))),
        [
            NagId::Tool("winetricks".to_owned()),
            NagId::Tool("mangohud".to_owned())
        ]
    );
}

#[test]
fn a_live_refresh_during_a_probe_wins_over_the_probe_snapshot() {
    use BackgroundProtection::{Denied, Granted, Pending};
    let mut vm = NagRegistry::default();
    // The probe is requested (marker 0) and a refresh lands before it
    // answers: kept, not dropped, and applied once the probe loads.
    let [Effect::Load(id)] = vm.reduce(Intent::Reload)[..] else {
        panic!("probe");
    };
    assert_eq!(
        vm.reduce(Intent::RefreshPlatform),
        vec![Effect::RefreshPlatform(1)]
    );
    vm.reduce(Intent::PlatformLoaded(
        1,
        PlatformLive {
            gamescope: true,
            background: Granted,
        },
    ));
    assert!(vm.platform_status().is_none(), "nothing to apply to yet");
    vm.reduce(Intent::Loaded(id, Ok(everything(false, false))));
    assert!(vm.gamescope_banner(), "the newer live gamescope flag wins");
    assert_eq!(
        vm.platform_status().map(|s| s.background),
        Some(Granted),
        "the newer live protection state wins over the probe's Pending"
    );

    // A refresh requested before the next probe started is older than that
    // probe's snapshot: the probe wins.
    vm.reduce(Intent::RefreshPlatform);
    vm.reduce(Intent::PlatformLoaded(
        2,
        PlatformLive {
            gamescope: false,
            background: Denied,
        },
    ));
    let [Effect::Load(next)] = vm.reduce(Intent::Reload)[..] else {
        panic!("probe");
    };
    vm.reduce(Intent::Loaded(next, Ok(everything(false, false))));
    assert!(!vm.gamescope_banner());
    assert_eq!(vm.platform_status().map(|s| s.background), Some(Pending));
}

#[test]
fn a_reset_waits_for_in_flight_dismissals_and_ignores_their_late_answers() {
    let mut vm = NagRegistry::default();
    load(&mut vm, everything(false, true));
    vm.reduce(Intent::Dismiss(NagId::UmuInstall));
    assert!(!vm.can_reset(), "a dismissal write is in flight");
    assert!(vm.reduce(Intent::ResetDismissals).is_empty());
    vm.reduce(Intent::Dismissed(NagId::UmuInstall, Ok(())));
    assert!(vm.can_reset());

    // A late or repeated answer for a write no longer in flight is a no-op:
    // no nag is resurrected and no stale error is shown.
    vm.reduce(Intent::Dismissed(
        NagId::UmuInstall,
        Err(ServiceError::new(
            crate::ServiceErrorKind::Io,
            "settings.toml is read-only",
        )),
    ));
    assert!(
        vm.dismiss_error().is_none(),
        "the late failure is not shown"
    );
    assert!(vm.nags_for(Surface::Library, None).is_empty());

    // A reset answer nobody asked for (no reset running) changes nothing.
    assert!(vm.reduce(Intent::DismissalsReset(Ok(()))).is_empty());
    assert!(vm.can_reset(), "the dismissal is still restorable");
}

#[test]
fn a_reset_keeps_the_session_only_gamescope_notice_hidden() {
    let mut inside = everything(false, false);
    inside.platform.gamescope = true;
    inside.persisted_dismissals.insert("umu_run".to_owned());
    let mut vm = NagRegistry::default();
    load(&mut vm, inside.clone());
    assert!(vm.gamescope_banner());
    vm.reduce(Intent::Dismiss(NagId::GamescopeSession));
    assert!(!vm.gamescope_banner());
    assert!(vm.can_reset(), "the persisted umu dismissal can be reset");
    vm.reduce(Intent::ResetDismissals);
    vm.reduce(Intent::DismissalsReset(Ok(())));
    load(&mut vm, inside);
    assert!(
        !vm.gamescope_banner(),
        "the gamescope notice is not a tip: a reset does not bring it back"
    );
}

#[test]
fn a_live_answer_requested_before_the_shown_probe_never_overwrites_it() {
    use BackgroundProtection::{Denied, Pending};
    let mut vm = NagRegistry::default();
    load(&mut vm, everything(false, false));
    // A refresh is requested, then a probe starts; the probe answers first.
    assert_eq!(
        vm.reduce(Intent::RefreshPlatform),
        vec![Effect::RefreshPlatform(1)]
    );
    let [Effect::Load(id)] = vm.reduce(Intent::Reload)[..] else {
        panic!("probe");
    };
    vm.reduce(Intent::Loaded(id, Ok(everything(false, false))));
    vm.reduce(Intent::PlatformLoaded(
        1,
        PlatformLive {
            gamescope: true,
            background: Denied,
        },
    ));
    assert!(!vm.gamescope_banner(), "the older live answer is dropped");
    assert_eq!(vm.platform_status().map(|s| s.background), Some(Pending));

    // A refresh requested after that probe still applies.
    vm.reduce(Intent::RefreshPlatform);
    vm.reduce(Intent::PlatformLoaded(
        2,
        PlatformLive {
            gamescope: true,
            background: Denied,
        },
    ));
    assert!(vm.gamescope_banner());
    assert_eq!(vm.platform_status().map(|s| s.background), Some(Denied));
}
