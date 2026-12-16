#![cfg(test)]
//! The launch preview must show what the builders run (YAN-2859, YAN-2860,
//! YAN-2864).
//!
//! For a matrix of profiles (native, `proton_run` on direct Proton and on
//! umu-run, `steam_applaunch`; game, trainer-only and game + trainer;
//! gamescope, MangoHud config, launch optimizations and network isolation on
//! and off; the builders' native and Flatpak gamescope branches through their
//! `flatpak` seams), the preview's command, wrappers and environment are
//! compared with the command the real builder returns, so the two cannot drift.
//!
//! Compared: the command, the environment (host session values by key only,
//! see [`HOST_PASSTHROUGH_KEYS`]), the wrappers, the working directory, and
//! the diagnostic sections: `cleared_variables` (the variables the builder
//! removes from the command), `proton_setup` (the prefix, compat-data and
//! Steam client the builder sets, and the Proton or umu-run it runs),
//! `gamescope_active`/`gamescope_decision` (whether gamescope wraps the
//! command) and `umu_decision` (whether umu-run runs it).
//!
//! Not compared here: a `steam_applaunch` game, which Steam starts from the
//! launch-options string (the preview shows that string; the helper script
//! only calls `steam -applaunch`), except its `WINEPREFIX`,
//! `STEAM_COMPAT_DATA_PATH`, `STEAM_COMPAT_CLIENT_INSTALL_PATH`, Proton,
//! `cleared_variables` and `proton_setup`, which
//! `diagnostics::steam_game_preview_matches_the_steam_helper` compares with
//! the helper's, and its gamescope, which `steam_gamescope` compares with the
//! launch-options builder inside and outside a gamescope session;
//! `MANGOHUD_CONFIGFILE` for a Proton game,
//! which the preview shows even before the profile's config file exists;
//! the Flatpak custom-env file (the native cases cover the custom map).

use std::collections::BTreeMap;
use std::path::Path;

mod diagnostics;
mod steam_client;
mod steam_gamescope;

use diagnostics::assert_diagnostic_sections;

use super::super::*;
use crate::launch::script_runner::{
    build_native_game_command, build_proton_game_command_inner, build_proton_trainer_command_inner,
    steam_trainer_request,
};
use crate::launch::test_support::*;
use crate::launch::LaunchRequest;
use crate::profile::GamescopeConfig;
use crate::settings::UmuPreference;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Runner {
    Native,
    ProtonDirect,
    ProtonUmu,
    Steam,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Game,
    TrainerOnly,
    GameAndTrainer,
}

#[derive(Debug, Clone, Copy)]
struct Case {
    runner: Runner,
    mode: Mode,
    gamescope: bool,
    mangohud_config: bool,
    optimizations: bool,
    network_isolation: bool,
    flatpak: bool,
}

/// Optimizations with wrappers (`gamemoderun`, `mangohud`) and env
/// (`PROTON_NO_STEAMINPUT`).
const OPTIMIZATION_IDS: &[&str] = &[
    "use_gamemode",
    "show_mangohud_overlay",
    "disable_steam_input",
];

/// Host session values both sides copy from this process's environment.
/// Other tests in this binary change some of them (`HOME`) while this one
/// runs, so only their presence is compared.
const HOST_PASSTHROUGH_KEYS: &[&str] = &[
    "HOME",
    "USER",
    "LOGNAME",
    "SHELL",
    "PATH",
    "DISPLAY",
    "XAUTHORITY",
    "WAYLAND_DISPLAY",
    "XDG_RUNTIME_DIR",
    "DBUS_SESSION_BUS_ADDRESS",
];

/// What a builder's command runs: argv, environment and working directory,
/// with the Flatpak host-spawn and gamescope PID-capture shells unwrapped.
#[derive(Debug, PartialEq)]
struct Executed {
    argv: Vec<String>,
    environment: BTreeMap<String, String>,
    working_directory: String,
}

fn executed(command: &tokio::process::Command, flatpak: bool) -> Executed {
    let command = command.as_std();
    let program = command.get_program().to_string_lossy().into_owned();
    let args: Vec<String> = command
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    if program != "flatpak-spawn" {
        assert!(!flatpak, "a Flatpak gamescope launch spawns on the host");
        return Executed {
            argv: std::iter::once(program).chain(args).collect(),
            environment: command
                .get_envs()
                .filter_map(|(key, value)| {
                    value.map(|value| {
                        (
                            key.to_string_lossy().into_owned(),
                            value.to_string_lossy().into_owned(),
                        )
                    })
                })
                .collect(),
            working_directory: command
                .get_current_dir()
                .map(|dir| dir.to_string_lossy().into_owned())
                .unwrap_or_default(),
        };
    }

    let mut env = BTreeMap::new();
    let mut working_directory = String::new();
    let mut rest = args.iter();
    let mut argv: Vec<String> = Vec::new();
    for arg in rest.by_ref() {
        if let Some(pair) = arg.strip_prefix("--env=") {
            let (key, value) = pair.split_once('=').expect("--env=KEY=VALUE");
            env.insert(key.to_string(), value.to_string());
        } else if let Some(directory) = arg.strip_prefix("--directory=") {
            working_directory = directory.to_string();
        } else if !arg.starts_with("--") {
            argv.push(arg.clone());
            break;
        }
    }
    argv.extend(rest.cloned());
    // `bash -c <pid capture script> bash <pid file> gamescope …`
    assert_eq!(argv.first().map(String::as_str), Some("bash"), "{argv:?}");
    assert_eq!(argv.get(1).map(String::as_str), Some("-c"), "{argv:?}");
    assert!(
        argv.get(4)
            .is_some_and(|path| path.ends_with(".gamescope.pid")),
        "{argv:?}"
    );
    Executed {
        argv: argv.split_off(5),
        environment: env,
        working_directory,
    }
}

fn request_for(case: Case, temp_dir: &Path) -> (tempfile::TempDir, LaunchRequest) {
    let (fixture_dir, mut request) = match case.runner {
        Runner::Native => native_request(),
        Runner::ProtonDirect | Runner::ProtonUmu => proton_request(),
        Runner::Steam => steam_request(),
    };
    request.umu_preference = match case.runner {
        Runner::ProtonDirect => UmuPreference::Proton,
        // A Steam trainer ignores the preference: umu is always off for it.
        Runner::ProtonUmu | Runner::Steam | Runner::Native => UmuPreference::Umu,
    };
    // A configured Steam client path keeps its resolution off `$HOME`.
    if request.steam.steam_client_install_path.is_empty() {
        let steam_client = fixture_dir.path().join("steam");
        request.steam.steam_client_install_path = steam_client.display().to_string();
    }
    if case.runner == Runner::Steam {
        std::fs::create_dir_all(Path::new(&request.steam.compatdata_path).join("pfx"))
            .expect("Steam pfx");
    }
    (request.launch_game_only, request.launch_trainer_only) = match case.mode {
        Mode::Game => (true, false),
        Mode::TrainerOnly => (false, true),
        Mode::GameAndTrainer => (false, false),
    };
    request.runtime.working_directory = temp_dir.display().to_string();
    request.network_isolation = case.network_isolation;
    if case.gamescope {
        let gamescope = GamescopeConfig {
            enabled: true,
            internal_width: Some(1280),
            internal_height: Some(720),
            allow_nested: true,
            ..Default::default()
        };
        request.gamescope = gamescope.clone();
        request.trainer_gamescope = Some(GamescopeConfig {
            internal_width: Some(800),
            internal_height: Some(600),
            ..gamescope
        });
    }
    request.mangohud.enabled = case.mangohud_config;
    if case.optimizations {
        request.optimizations.enabled_option_ids = OPTIMIZATION_IDS
            .iter()
            .map(|id| (*id).to_string())
            .collect();
    }
    // Inside Flatpak the custom map travels in a temporary env file; the
    // native cases cover it.
    if !case.flatpak {
        request.custom_env_vars = BTreeMap::from([
            ("CROSSHOOK_PARITY".to_string(), "custom".to_string()),
            ("PROTON_NO_STEAMINPUT".to_string(), "0".to_string()),
            // In the trainer builder's clear list: a custom value is kept.
            ("WINEDEBUG".to_string(), "-all".to_string()),
        ]);
    }
    (fixture_dir, request)
}

/// The command the launch service builds for `case`, or `None` when the
/// preview does not show a built command (a Steam game).
fn built_command(
    case: Case,
    request: &LaunchRequest,
    log_path: &Path,
) -> Option<tokio::process::Command> {
    let command = match (case.runner, case.mode) {
        (Runner::Native, _) => build_native_game_command(request, log_path),
        (Runner::Steam, Mode::TrainerOnly) => build_proton_trainer_command_inner(
            &steam_trainer_request(request),
            log_path,
            /*force_no_umu=*/ true,
            case.flatpak,
        ),
        (Runner::Steam, _) => return None,
        (_, Mode::TrainerOnly) => build_proton_trainer_command_inner(
            request,
            log_path,
            /*force_no_umu=*/ false,
            case.flatpak,
        ),
        (_, Mode::Game | Mode::GameAndTrainer) => {
            build_proton_game_command_inner(request, log_path, case.flatpak)
        }
    };
    Some(command.expect("builder"))
}

fn assert_case(case: Case) {
    assert_case_with(case, |_| {});
}

/// [`assert_case`] for the case's request after `adjust`.
fn assert_case_with(case: Case, adjust: impl FnOnce(&mut LaunchRequest)) {
    let work_dir = tempfile::tempdir().expect("work dir");
    let (_fixture_dir, mut request) = request_for(case, work_dir.path());
    adjust(&mut request);
    // The native builder attaches its stdio to an existing private log file.
    let log_dir = tempfile::tempdir().expect("log dir");
    let log_path = log_dir.path().join("launch.log");
    std::fs::write(&log_path, "").expect("log file");
    let Some(command) = built_command(case, &request, &log_path) else {
        return;
    };
    let built = executed(&command, case.flatpak);
    // Every case allows nesting, so the session does not change what runs.
    let preview = builder::build_launch_preview_with(
        &request,
        case.flatpak,
        /*inside_gamescope_session=*/ false,
    )
    .expect("preview");

    assert_eq!(preview.directives_error, None, "{case:?}");
    assert_eq!(
        preview.effective_command.as_deref(),
        Some(built.argv.join(" ").as_str()),
        "command: {case:?}"
    );
    let previewed_env: BTreeMap<String, String> = preview
        .environment
        .as_ref()
        .expect("environment")
        .iter()
        .map(|var| (var.key.clone(), var.value.clone()))
        .collect();
    assert_eq!(
        previewed_env.keys().collect::<Vec<_>>(),
        built.environment.keys().collect::<Vec<_>>(),
        "environment keys: {case:?}"
    );
    for (key, value) in &built.environment {
        if !HOST_PASSTHROUGH_KEYS.contains(&key.as_str()) {
            assert_eq!(previewed_env.get(key), Some(value), "{key}: {case:?}");
        }
    }

    let wrappers = preview.wrappers.as_ref().expect("wrappers");
    if case.mode == Mode::TrainerOnly {
        let expected: &[&str] = if case.network_isolation
            && crate::launch::runtime_helpers::is_unshare_net_available()
        {
            &["unshare", "--net"]
        } else {
            &[]
        };
        assert_eq!(wrappers, expected, "trainer wrappers: {case:?}");
    }
    // Every wrapper the preview lists is in the command that runs, except
    // MangoHud, which gamescope replaces with `--mangoapp`.
    for wrapper in wrappers {
        assert!(
            built.argv.contains(wrapper) || (case.gamescope && wrapper == "mangohud"),
            "wrapper {wrapper} not in {:?}: {case:?}",
            built.argv
        );
    }
    if case.runner != Runner::Native {
        assert_eq!(
            preview.working_directory, built.working_directory,
            "working directory: {case:?}"
        );
    }
    assert_diagnostic_sections(case, &preview, &command, &built);
}

fn cases() -> Vec<Case> {
    let mut cases = Vec::new();
    for runner in [
        Runner::Native,
        Runner::ProtonDirect,
        Runner::ProtonUmu,
        Runner::Steam,
    ] {
        for mode in [Mode::Game, Mode::TrainerOnly, Mode::GameAndTrainer] {
            // A native profile has no trainer, and Steam starts a Steam
            // game itself (see the module doc).
            if (runner == Runner::Native && mode != Mode::Game)
                || (runner == Runner::Steam && mode != Mode::TrainerOnly)
            {
                continue;
            }
            for bits in 0..32u8 {
                let case = Case {
                    runner,
                    mode,
                    gamescope: bits & 1 != 0,
                    mangohud_config: bits & 2 != 0,
                    optimizations: bits & 4 != 0,
                    network_isolation: bits & 8 != 0,
                    flatpak: bits & 16 != 0,
                };
                // The `flatpak` seam only decides the gamescope PID-capture
                // shape; native launches never use it, and reject launch
                // optimizations.
                if case.flatpak && (!case.gamescope || runner == Runner::Native) {
                    continue;
                }
                if runner == Runner::Native && case.optimizations {
                    continue;
                }
                cases.push(case);
            }
        }
    }
    cases
}

/// Stubs for every wrapper and `umu-run`, on the command search path.
fn stub_tools() -> (tempfile::TempDir, ScopedCommandSearchPath) {
    let dir = tempfile::tempdir().expect("tool dir");
    for tool in ["umu-run", "gamemoderun", "mangohud", "gamescope"] {
        write_executable_file(&dir.path().join(tool));
    }
    let guard = ScopedCommandSearchPath::new(dir.path());
    (dir, guard)
}

#[test]
fn preview_matches_the_builders_across_the_profile_matrix() {
    let (_tools, _search_path) = stub_tools();
    let cases = cases();
    assert!(cases.len() >= 150, "{}", cases.len());
    for case in cases {
        assert_case(case);
    }
}

#[test]
fn trainer_only_preview_shows_no_launch_optimizations() {
    let (_tools, _search_path) = stub_tools();
    for runner in [Runner::ProtonDirect, Runner::ProtonUmu, Runner::Steam] {
        let case = Case {
            runner,
            mode: Mode::TrainerOnly,
            gamescope: true,
            mangohud_config: true,
            optimizations: true,
            network_isolation: false,
            flatpak: false,
        };
        let work_dir = tempfile::tempdir().expect("work dir");
        let (_fixture_dir, request) = request_for(case, work_dir.path());

        let preview = build_launch_preview(&request).expect("preview");

        assert_eq!(preview.wrappers.as_deref(), Some(&[][..]), "{runner:?}");
        assert!(
            preview
                .wrapper_details
                .as_deref()
                .is_some_and(|details| details
                    .iter()
                    .all(|detail| detail.source != PreviewWrapperSource::Optimization)),
            "{runner:?}"
        );
        let command = preview.effective_command.as_deref().expect("command");
        assert!(!command.contains("gamemoderun"), "{command}");
        assert!(!command.contains("--mangoapp"), "{command}");
        let env = preview.environment.as_ref().expect("environment");
        assert!(
            env.iter()
                .all(|var| var.source != EnvVarSource::LaunchOptimization),
            "{runner:?}: {env:?}"
        );
        assert!(
            !env.iter().any(|var| var.key == "MANGOHUD_CONFIG"),
            "{runner:?}"
        );
    }
}

#[test]
fn umu_preview_shows_the_builders_gameid_and_store() {
    let (_tools, _search_path) = stub_tools();
    for mode in [Mode::Game, Mode::TrainerOnly] {
        let case = Case {
            runner: Runner::ProtonUmu,
            mode,
            gamescope: false,
            mangohud_config: false,
            optimizations: false,
            network_isolation: false,
            flatpak: false,
        };
        assert_case_with(case, |request| {
            request.resolved_umu_game_id = Some(crate::launch::request::UmuGameIdResolution {
                game_id: "umu-golden".to_string(),
                store: Some("gog".to_string()),
                source: crate::launch::request::UmuGameIdResolutionSource::FreshLookup,
                ..Default::default()
            });
        });
    }
}

/// Inputs outside the matrix: umu preference Auto, a staged trainer, the
/// auto-generated trainer gamescope, a Steam app ID on umu, MangoHud config
/// on a native profile with a name, and Flatpak `/run/host` paths.
#[test]
fn preview_matches_the_builders_for_edge_inputs() {
    let (_tools, _search_path) = stub_tools();
    let base = Case {
        runner: Runner::ProtonDirect,
        mode: Mode::Game,
        gamescope: false,
        mangohud_config: false,
        optimizations: false,
        network_isolation: false,
        flatpak: false,
    };
    let trainer = |runner| Case {
        runner,
        mode: Mode::TrainerOnly,
        ..base
    };
    type Adjust = Box<dyn Fn(&mut LaunchRequest)>;
    let staged: Adjust = Box::new(|request| {
        request.trainer_loading_mode = crate::profile::TrainerLoadingMode::CopyToPrefix;
    });
    let auto: Adjust = Box::new(|request| request.umu_preference = UmuPreference::Auto);
    let app_id: Adjust = Box::new(|request| request.runtime.steam_app_id = "4242".to_string());
    let run_host: Adjust = Box::new(|request| {
        request.game_path = format!("/run/host{}", request.game_path);
        request.runtime.prefix_path = format!("/run/host{}", request.runtime.prefix_path);
    });
    let cases: Vec<(Case, Adjust)> = vec![
        (trainer(Runner::ProtonDirect), staged),
        (
            trainer(Runner::Steam),
            Box::new(|request| {
                request.trainer_loading_mode = crate::profile::TrainerLoadingMode::CopyToPrefix;
            }),
        ),
        (base, auto),
        (
            trainer(Runner::ProtonUmu),
            Box::new(|request| request.umu_preference = UmuPreference::Auto),
        ),
        (
            Case {
                gamescope: true,
                ..trainer(Runner::ProtonDirect)
            },
            Box::new(|request| request.trainer_gamescope = None),
        ),
        (
            Case {
                runner: Runner::ProtonUmu,
                ..base
            },
            app_id,
        ),
        (
            Case {
                runner: Runner::Native,
                mangohud_config: true,
                ..base
            },
            Box::new(|request| request.profile_name = Some("parity".to_string())),
        ),
        (base, run_host),
        (
            Case {
                runner: Runner::Native,
                ..base
            },
            Box::new(|request| request.game_path = format!("/run/host{}", request.game_path)),
        ),
    ];
    for (case, adjust) in cases {
        assert_case_with(case, adjust);
    }
}
