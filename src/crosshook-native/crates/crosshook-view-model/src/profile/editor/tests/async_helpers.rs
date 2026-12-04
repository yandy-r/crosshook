//! Proton discovery, Steam auto-populate and the file chooser.

use super::*;

fn installs() -> Vec<ProtonInstallOption> {
    vec![
        ProtonInstallOption {
            name: "Proton 9.0".to_owned(),
            path: "/s/p9/proton".to_owned(),
            is_official: true,
        },
        ProtonInstallOption {
            name: "GE".to_owned(),
            path: "/c/ge/proton".to_owned(),
            is_official: false,
        },
    ]
}

#[test]
fn proton_install_choice_fills_the_active_methods_field() {
    let editor = Script::new(opened())
        .step(
            Intent::ReloadProtonInstalls,
            [Effect::ListProtonInstalls {
                request: rid(4),
                steam_client_path: root_input(Some("/steam")),
            }],
        )
        .step(
            Intent::ProtonInstallsLoaded {
                request: rid(4),
                result: Ok(installs()),
            },
            [],
        )
        .step(Intent::ChooseProtonInstall("/c/ge/proton".to_owned()), [])
        .assert_state(|e| {
            assert_eq!(e.draft().runtime.runtime_proton_path, "/c/ge/proton");
            assert_eq!(e.proton_options().2, Some(1));
        })
        .step(Intent::ChooseProtonInstall("  ".to_owned()), [])
        .step(Intent::SetLaunchMethod(LaunchMethod::SteamApplaunch), [])
        .step(Intent::ChooseProtonInstall("/s/p9/proton".to_owned()), [])
        .into_inner();
    assert_eq!(editor.draft().runtime.steam_proton_path, "/s/p9/proton");
    assert_eq!(editor.draft().runtime.runtime_proton_path, "/c/ge/proton");
}

#[test]
fn proton_discovery_failure_keeps_the_path_editable() {
    let editor = Script::new(opened())
        .step(
            Intent::ReloadProtonInstalls,
            [Effect::ListProtonInstalls {
                request: rid(4),
                steam_client_path: root_input(Some("/steam")),
            }],
        )
        // A stale answer is dropped.
        .step(
            Intent::ProtonInstallsLoaded {
                request: rid(2),
                result: Ok(installs()),
            },
            [],
        )
        .step(
            Intent::ProtonInstallsLoaded {
                request: rid(4),
                result: Err(ServiceError::new(ServiceErrorKind::Io, "no Steam")),
            },
            [],
        )
        .step(text(ProfileField::RuntimeProtonPath, "/typed/proton"), [])
        .into_inner();
    assert_eq!(editor.proton_error(), Some("no Steam"));
    assert_eq!(editor.draft().runtime.runtime_proton_path, "/typed/proton");
}

#[test]
fn derived_steam_root_refetches_on_blur_not_per_keystroke() {
    let mut no_default = context();
    no_default.configured_steam_client_install_path.clear();
    no_default.discovered_steam_client_path.clear();
    let _ = Script::new(Editor::default())
        .step(Intent::ContextLoaded(Ok(no_default)), [])
        .step(
            Intent::Open(OpenTarget::New),
            [Effect::CreateProfile { request: rid(1) }],
        )
        .step(
            Intent::Loaded {
                request: rid(1),
                result: loaded(None, ProfileDraft::default()),
            },
            [Effect::ListProtonInstalls {
                request: rid(2),
                steam_client_path: root_input(None),
            }],
        )
        .step(
            text(
                ProfileField::SteamCompatdataPath,
                "/h/.steam/root/steamapps/compatdata/5",
            ),
            [],
        )
        .step(
            Intent::Blur(ProfileField::SteamCompatdataPath),
            [Effect::ListProtonInstalls {
                request: rid(3),
                steam_client_path: compatdata_input("/h/.steam/root/steamapps/compatdata/5"),
            }],
        )
        // Same root again: nothing to refetch.
        .step(Intent::Blur(ProfileField::SteamCompatdataPath), []);
}

fn steam_editor() -> Editor {
    Script::new(opened())
        .step(Intent::SetLaunchMethod(LaunchMethod::SteamApplaunch), [])
        .step(
            text(
                ProfileField::SteamCompatdataPath,
                "/st/steamapps/compatdata/1",
            ),
            [],
        )
        .into_inner()
}

fn found(value: &str) -> Discovery {
    Discovery {
        state: DiscoveryState::Found,
        value: value.to_owned(),
    }
}

#[test]
fn auto_populate_scans_and_applies_found_values() {
    let result = AutoPopulateResult {
        app_id: found("1245620"),
        compatdata_path: found("/st/steamapps/compatdata/1"),
        proton_path: Discovery {
            state: DiscoveryState::Ambiguous,
            value: String::new(),
        },
        diagnostics: vec!["scanned".to_owned()],
        manual_hints: Vec::new(),
    };
    let editor = Script::new(steam_editor())
        .assert_state(|e| {
            let card = e.autopopulate_card(AutoPopulateTarget::CompatdataPath);
            assert_eq!(card.state, CardState::Saved);
            assert_eq!(
                e.autopopulate_card(AutoPopulateTarget::AppId).state.label(),
                "Not Scanned"
            );
        })
        .step(
            Intent::RunAutoPopulate,
            [Effect::AutoPopulate {
                request: rid(4),
                game_path: "/games/alpha/alpha.exe".to_owned(),
                steam_client_path: SteamClientPathInput {
                    compatdata_path: "/st/steamapps/compatdata/1".to_owned(),
                    configured_default: "/steam".to_owned(),
                },
            }],
        )
        .assert_state(|e| assert!(!e.can_autopopulate()))
        .step(Intent::RunAutoPopulate, [])
        .step(
            Intent::AutoPopulated {
                request: rid(4),
                result: Ok(result),
            },
            [],
        )
        .assert_state(|e| {
            let app = e.autopopulate_card(AutoPopulateTarget::AppId);
            assert!(app.can_apply);
            assert_eq!(app.state.label(), "Found");
            // Same value as the field: no Apply.
            assert!(
                !e.autopopulate_card(AutoPopulateTarget::CompatdataPath)
                    .can_apply
            );
            assert_eq!(
                e.autopopulate_card(AutoPopulateTarget::ProtonPath)
                    .state
                    .label(),
                "Ambiguous"
            );
        })
        .step(
            Intent::ApplyAutoPopulate(AutoPopulateTarget::ProtonPath),
            [],
        )
        // Applying an App ID commits it: the game metadata lookup follows
        // (the global runner is not umu, so the coverage check does not).
        .step(
            Intent::ApplyAutoPopulate(AutoPopulateTarget::AppId),
            [Effect::FetchGameMetadata {
                request: rid(5),
                app_id: "1245620".to_owned(),
            }],
        )
        .into_inner();
    assert_eq!(editor.draft().runtime.steam_app_id, "1245620");
    assert_eq!(editor.draft().runtime.steam_proton_path, "");
}

#[test]
fn auto_populate_needs_steam_and_a_game_path_and_reports_errors() {
    let _ = Script::new(opened()).step(Intent::RunAutoPopulate, []);
    let editor = Script::new(steam_editor())
        .step(text(ProfileField::ExecutablePath, " "), [])
        .step(Intent::RunAutoPopulate, [])
        .step(text(ProfileField::ExecutablePath, "/g.exe"), [])
        .step(
            Intent::RunAutoPopulate,
            [Effect::AutoPopulate {
                request: rid(4),
                game_path: "/g.exe".to_owned(),
                steam_client_path: SteamClientPathInput {
                    compatdata_path: "/st/steamapps/compatdata/1".to_owned(),
                    configured_default: "/steam".to_owned(),
                },
            }],
        )
        .step(
            Intent::AutoPopulated {
                request: rid(4),
                result: Err(ServiceError::new(ServiceErrorKind::Internal, "scan failed")),
            },
            [],
        )
        .into_inner();
    assert_eq!(
        editor.autopopulate(),
        &AutoPopulateState::Failed("scan failed".to_owned())
    );
}

#[test]
fn browse_fills_the_field_or_falls_back_to_typing() {
    let spec = ProfileField::TrainerPath
        .picker(LaunchMethod::ProtonRun)
        .unwrap();
    let mut editor = Script::new(opened())
        .step(Intent::Browse(ProfileField::GameName), [])
        .step(
            Intent::Browse(ProfileField::TrainerPath),
            [Effect::PickPath {
                request: rid(4),
                field: ProfileField::TrainerPath,
                spec,
            }],
        )
        // One chooser at a time.
        .step(Intent::Browse(ProfileField::TrainerPath), [])
        .step(
            Intent::PathPicked {
                request: rid(4),
                field: ProfileField::TrainerPath,
                result: Ok(Some("/t/trainer.exe".to_owned())),
            },
            [],
        )
        .assert_state(|e| assert_eq!(e.draft().trainer.path, "/t/trainer.exe"))
        .step(
            Intent::Browse(ProfileField::WorkingDirectory),
            [Effect::PickPath {
                request: rid(5),
                field: ProfileField::WorkingDirectory,
                spec: ProfileField::WorkingDirectory
                    .picker(LaunchMethod::ProtonRun)
                    .unwrap(),
            }],
        )
        .step(
            Intent::PathPicked {
                request: rid(5),
                field: ProfileField::WorkingDirectory,
                result: Err(ServiceError::new(
                    ServiceErrorKind::Unavailable,
                    "The file chooser is unavailable.",
                )),
            },
            [],
        )
        .into_inner();
    let notice = "The file chooser is unavailable. Type the path instead.";
    assert_eq!(
        editor
            .field_error(ProfileField::WorkingDirectory)
            .as_deref(),
        Some(notice)
    );
    assert_eq!(
        editor.take_signals(),
        [EditorSignal::Announce {
            message: notice.to_owned(),
            assertive: true,
        }]
    );
    editor.reduce(text(ProfileField::WorkingDirectory, "/typed"));
    assert_eq!(editor.field_error(ProfileField::WorkingDirectory), None);
}

#[test]
fn a_pick_for_the_previous_profile_is_dropped() {
    let mut editor = opened();
    editor.reduce(Intent::Browse(ProfileField::TrainerPath));
    editor.reduce(Intent::Open(OpenTarget::Existing("Beta".to_owned())));
    editor.reduce(Intent::Loaded {
        request: rid(5),
        result: loaded(Some("Beta"), ProfileDraft::default()),
    });
    editor.reduce(Intent::PathPicked {
        request: rid(4),
        field: ProfileField::TrainerPath,
        result: Ok(Some("/stale.exe".to_owned())),
    });
    assert_eq!(editor.draft().trainer.path, "");
}

#[test]
fn picking_a_steam_prefix_refreshes_the_proton_list() {
    let mut no_default = context();
    no_default.configured_steam_client_install_path.clear();
    no_default.discovered_steam_client_path.clear();
    let mut editor = Editor::default();
    editor.reduce(Intent::ContextLoaded(Ok(no_default)));
    editor.reduce(Intent::Open(OpenTarget::New));
    editor.reduce(Intent::Loaded {
        request: rid(1),
        result: loaded(None, ProfileDraft::default()),
    });
    editor.reduce(Intent::SetLaunchMethod(LaunchMethod::SteamApplaunch));
    editor.reduce(Intent::Browse(ProfileField::SteamCompatdataPath));
    let effects = editor.reduce(Intent::PathPicked {
        request: rid(3),
        field: ProfileField::SteamCompatdataPath,
        result: Ok(Some("/s/steamapps/compatdata/9".to_owned())),
    });
    assert_eq!(
        effects,
        [Effect::ListProtonInstalls {
            request: rid(4),
            steam_client_path: compatdata_input("/s/steamapps/compatdata/9"),
        }]
    );
}

#[test]
fn a_cancelled_context_load_is_retried_on_the_next_mount() {
    let mut editor = Editor::default();
    assert_eq!(editor.reduce(Intent::Mount), [Effect::LoadContext]);
    editor.reduce(Intent::ContextLoaded(Err(ServiceError::new(
        ServiceErrorKind::Cancelled,
        "",
    ))));
    assert_eq!(editor.reduce(Intent::Mount), [Effect::LoadContext]);
}

#[test]
fn adding_a_dependency_without_a_profile_keeps_the_input() {
    let mut editor = Editor::default();
    editor.reduce(Intent::DependencyInput("dxvk".to_owned()));
    editor.reduce(Intent::AddDependency);
    assert_eq!(editor.dependency_input(), "dxvk");
}
