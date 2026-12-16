//! A Steam game's gamescope (YAN-3024): Steam runs the launch-options line,
//! so `gamescope_active`, `gamescope_decision`, `effective_command` and
//! `steam_launch_options` must all follow the line the launch-options builder
//! returns, inside and outside a gamescope session. Without nesting, a
//! gamescope session leaves gamescope out, as for `proton_run`.

use super::*;
use crate::launch::optimizations::build_steam_launch_options_line;
use crate::launch::request::is_inside_gamescope_session;
use crate::launch::{build_steam_launch_options_command, gamescope_wraps_launch};

#[test]
fn steam_game_gamescope_preview_agrees_with_the_launch_options() {
    let (_tools, _search_path) = stub_tools();
    for optimizations in [false, true] {
        for allow_nested in [false, true] {
            for inside_gamescope_session in [false, true] {
                let case = Case {
                    runner: Runner::Steam,
                    mode: Mode::Game,
                    gamescope: true,
                    mangohud_config: false,
                    optimizations,
                    network_isolation: false,
                    flatpak: false,
                };
                let label = format!(
                    "optimizations={optimizations} allow_nested={allow_nested} \
                     inside={inside_gamescope_session}"
                );
                let work_dir = tempfile::tempdir().expect("work dir");
                let (_fixture_dir, mut request) = request_for(case, work_dir.path());
                request.gamescope.allow_nested = allow_nested;

                let preview = builder::build_launch_preview_with(
                    &request,
                    case.flatpak,
                    inside_gamescope_session,
                )
                .expect("preview");

                // The `proton_run` rule: nesting allowed, or no session.
                let wraps = allow_nested || !inside_gamescope_session;
                assert_eq!(
                    gamescope_wraps_launch(&request.gamescope, inside_gamescope_session),
                    wraps,
                    "{label}"
                );
                let line = build_steam_launch_options_line(
                    &request.optimizations.enabled_option_ids,
                    &request.custom_env_vars,
                    wraps.then_some(&request.gamescope),
                    None,
                    None,
                    None,
                )
                .expect("launch options");
                // The public builder decides from this process's session:
                // check it on the arm that matches.
                if inside_gamescope_session == is_inside_gamescope_session() {
                    let public = build_steam_launch_options_command(
                        &request.optimizations.enabled_option_ids,
                        &request.custom_env_vars,
                        Some(&request.gamescope),
                    )
                    .expect("public launch options");
                    assert_eq!(public, line, "public builder: {label}");
                }

                assert_eq!(preview.directives_error, None, "{label}");
                assert_eq!(
                    preview.steam_launch_options.as_deref(),
                    Some(line.as_str()),
                    "steam_launch_options: {label}"
                );
                assert_eq!(
                    preview.effective_command.as_deref(),
                    Some(line.as_str()),
                    "effective_command: {label}"
                );
                let runs_gamescope = line.split(' ').any(|token| token == "gamescope");
                assert_eq!(runs_gamescope, wraps, "line runs gamescope: {label}");
                assert_eq!(preview.gamescope_active, wraps, "gamescope_active: {label}");
                let decision = &preview.gamescope_decision;
                assert_eq!(decision.active, wraps, "decision.active: {label}");
                assert_eq!(
                    decision.inside_gamescope_session, inside_gamescope_session,
                    "decision.inside: {label}"
                );
                assert_eq!(
                    decision.reason.starts_with("skipped"),
                    !wraps,
                    "decision.reason {:?}: {label}",
                    decision.reason
                );
                // The MangoHud overlay folds into gamescope only when it wraps.
                assert_eq!(
                    decision.mangohud_folded_into_gamescope,
                    wraps && optimizations,
                    "mangoapp: {label}"
                );
                assert_eq!(
                    line.contains("--mangoapp"),
                    wraps && optimizations,
                    "{label}"
                );
            }
        }
    }
}
