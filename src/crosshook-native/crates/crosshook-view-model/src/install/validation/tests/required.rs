//! The required-field gate (`evaluateInstallRequiredFields`).

use crate::install::install_form::InstallGameForm;

use super::*;

fn args(
    profile_name: &'static str,
    game_name: &'static str,
    launch_method: LaunchMethod,
    proton_path: &'static str,
    prefix_path: &'static str,
    steam_app_id: &'static str,
    installer_path: &'static str,
) -> InstallRequiredArgs<'static> {
    InstallRequiredArgs {
        profile_name,
        game_name,
        launch_method,
        proton_path,
        prefix_path,
        steam_app_id,
        installer_path,
    }
}

const BASE_IDS: [&str; 4] = [
    "profile-name",
    "game-name",
    "game-executable-path",
    "runner-method",
];
const PROTON_RUN_IDS: [&str; 2] = ["runtime-prefix-path", "runtime-proton-path"];
const STEAM_IDS: [&str; 3] = ["steam-app-id", "steam-compatdata-path", "steam-proton-path"];

fn expected_field_id(id: &str) -> &'static str {
    match id {
        "profile-name" => "profile_name",
        "game-name" => "display_name",
        "game-executable-path" => "installed_game_executable_path",
        "runner-method" => "runner_method",
        "steam-app-id" => "steam_app_id",
        "steam-compatdata-path" | "runtime-prefix-path" => "prefix_path",
        "steam-proton-path" | "runtime-proton-path" => "proton_path",
        "installer-path" => "installer_path",
        other => panic!("unknown check {other}"),
    }
}

#[test]
fn required_gate_lists_the_checks_in_classic_order() {
    let proton =
        evaluate_install_required_fields(args("", "", LaunchMethod::ProtonRun, "", "", "", ""));
    let ids: Vec<&str> = proton.fields().iter().map(|f| f.id).collect();
    let mut expected = BASE_IDS.to_vec();
    expected.extend_from_slice(&PROTON_RUN_IDS);
    expected.push("installer-path");
    assert_eq!(ids, expected);

    let steam = evaluate_install_required_fields(args(
        "",
        "",
        LaunchMethod::SteamApplaunch,
        "",
        "",
        "",
        "",
    ));
    let ids: Vec<&str> = steam.fields().iter().map(|f| f.id).collect();
    let mut expected = BASE_IDS.to_vec();
    expected.extend_from_slice(&STEAM_IDS);
    expected.push("installer-path");
    assert_eq!(ids, expected);

    let native =
        evaluate_install_required_fields(args("", "", LaunchMethod::Native, "", "", "", ""));
    let ids: Vec<&str> = native.fields().iter().map(|f| f.id).collect();
    let mut expected = BASE_IDS.to_vec();
    expected.push("installer-path");
    assert_eq!(ids, expected);

    // Every check names the form field that satisfies it, with a label.
    for field in proton
        .fields()
        .iter()
        .chain(steam.fields())
        .chain(native.fields())
    {
        assert_eq!(
            field.field.id(),
            expected_field_id(field.id),
            "{}",
            field.id
        );
        assert!(!field.label.is_empty(), "{}", field.id);
    }
    // Classic's labels.
    let labels: Vec<&str> = steam.fields().iter().map(|f| f.label).collect();
    assert_eq!(
        labels,
        [
            "Profile name",
            "Game name",
            "Game executable path",
            "Runner method",
            "Steam App ID",
            "Steam prefix (compatdata) path",
            "Proton path",
            "Installer EXE",
        ]
    );
}

#[test]
fn required_gate_table() {
    let cases: &[(&str, InstallRequiredArgs<'static>, bool, Option<&str>)] = &[
        (
            "blank",
            args("", "", LaunchMethod::ProtonRun, "", "", "", ""),
            false,
            Some("profile-name"),
        ),
        (
            "whitespace name",
            args(
                "  ",
                "g",
                LaunchMethod::ProtonRun,
                "/proton",
                "/pfx",
                "",
                "/setup.exe",
            ),
            false,
            Some("profile-name"),
        ),
        (
            "no game name",
            args(
                "p",
                "",
                LaunchMethod::ProtonRun,
                "/proton",
                "/pfx",
                "",
                "/setup.exe",
            ),
            false,
            Some("game-name"),
        ),
        (
            "no proton",
            args(
                "p",
                "g",
                LaunchMethod::ProtonRun,
                "",
                "/pfx",
                "",
                "/setup.exe",
            ),
            false,
            Some("runtime-proton-path"),
        ),
        (
            "no prefix",
            args(
                "p",
                "g",
                LaunchMethod::ProtonRun,
                "/proton",
                "",
                "",
                "/setup.exe",
            ),
            false,
            Some("runtime-prefix-path"),
        ),
        (
            "no installer",
            args(
                "p",
                "g",
                LaunchMethod::ProtonRun,
                "/proton",
                "/pfx",
                "",
                "  ",
            ),
            false,
            Some("installer-path"),
        ),
        (
            "proton_run without a Steam App ID is ready",
            args(
                "p",
                "g",
                LaunchMethod::ProtonRun,
                "/proton",
                "/pfx",
                "",
                "/setup.exe",
            ),
            true,
            None,
        ),
        (
            "steam without app id",
            args(
                "p",
                "g",
                LaunchMethod::SteamApplaunch,
                "/proton",
                "/pfx",
                "",
                "/setup.exe",
            ),
            false,
            Some("steam-app-id"),
        ),
        (
            "steam without compatdata",
            args(
                "p",
                "g",
                LaunchMethod::SteamApplaunch,
                "/proton",
                "",
                "123",
                "/setup.exe",
            ),
            false,
            Some("steam-compatdata-path"),
        ),
        (
            "steam without proton",
            args(
                "p",
                "g",
                LaunchMethod::SteamApplaunch,
                "",
                "/pfx",
                "123",
                "/setup.exe",
            ),
            false,
            Some("steam-proton-path"),
        ),
        (
            "steam without installer",
            args(
                "p",
                "g",
                LaunchMethod::SteamApplaunch,
                "/proton",
                "/pfx",
                "123",
                "",
            ),
            false,
            Some("installer-path"),
        ),
        (
            "steam complete",
            args(
                "p",
                "g",
                LaunchMethod::SteamApplaunch,
                "/proton",
                "/pfx",
                "123",
                "/setup.exe",
            ),
            true,
            None,
        ),
        (
            "native needs neither runner paths nor app id",
            args("p", "g", LaunchMethod::Native, "", "", "", "/setup.exe"),
            true,
            None,
        ),
        (
            "native without installer",
            args("p", "g", LaunchMethod::Native, "", "", "", ""),
            false,
            Some("installer-path"),
        ),
        (
            "whitespace everywhere",
            args(" ", "\t", LaunchMethod::Native, " ", " ", " ", " "),
            false,
            Some("profile-name"),
        ),
    ];
    for (name, input, ready, first_missing) in cases {
        let gate = evaluate_install_required_fields(*input);
        assert_eq!(gate.is_ready(), *ready, "{name}");
        assert_eq!(gate.first_missing_id(), *first_missing, "{name}");
        // The game executable and the runner method are never the missing one.
        for field in gate.fields() {
            if matches!(field.id, "game-executable-path" | "runner-method") {
                assert!(field.is_satisfied, "{name}: {}", field.id);
            }
        }
        // `first_missing` is the first unsatisfied check in display order.
        match gate.fields().iter().position(|f| !f.is_satisfied) {
            Some(index) => assert_eq!(gate.fields()[index].id, first_missing.unwrap(), "{name}"),
            None => assert!(first_missing.is_none(), "{name}"),
        }
    }
}

#[test]
fn the_form_feeds_the_gate_through_its_resolved_runner() {
    let mut form = InstallGameForm::default();
    assert_eq!(
        form.required_fields().first_missing_id(),
        Some("profile-name")
    );
    form.profile_name = "p".to_owned();
    form.display_name = "g".to_owned();
    form.installer_path = "/setup.exe".to_owned();
    form.proton_path = "/proton".to_owned();
    // `proton_run` needs the prefix, not the Steam App ID.
    assert!(!form.required_fields().is_ready());
    form.steam_app_id = "123".to_owned();
    assert!(!form.required_fields().is_ready());
    form.prefix_path = "/pfx".to_owned();
    assert!(form.required_fields().is_ready());
    // Switching the runner swaps the checks; both pass with these values.
    form.runner_method = "steam_applaunch".to_owned();
    assert!(form.required_fields().is_ready());
    assert!(form
        .required_fields()
        .fields()
        .iter()
        .any(|f| f.id == "steam-app-id"));
    form.runner_method = "native".to_owned();
    assert!(form.required_fields().is_ready());
    assert!(!form
        .required_fields()
        .fields()
        .iter()
        .any(|f| f.id == "steam-app-id"));
    // An unknown runner resolves to `proton_run`, as the backend does.
    form.runner_method = "nonsense".to_owned();
    assert_eq!(form.launch_method(), LaunchMethod::ProtonRun);
    form.prefix_path.clear();
    assert_eq!(
        form.required_fields().first_missing_id(),
        Some("runtime-prefix-path")
    );
}

#[test]
fn required_gate_hint_names_the_first_missing_field() {
    let gate =
        evaluate_install_required_fields(args("p", "", LaunchMethod::ProtonRun, "", "", "", ""));
    assert_eq!(
        gate.hint(),
        "Complete required fields (first missing: Game name)."
    );
    assert_eq!(gate.first_missing().map(|f| f.label), Some("Game name"));
    let gate = evaluate_install_required_fields(args(
        "p",
        "g",
        LaunchMethod::ProtonRun,
        "/proton",
        "/pfx",
        "",
        "/setup.exe",
    ));
    assert_eq!(gate.hint(), "");
}
