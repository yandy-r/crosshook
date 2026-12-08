# Native parity checklist: Prefix dependencies and Windows-version repair

- Classic screen and route: `src/components/PrefixDepsPanel.tsx` in Hero Detail → Profiles (`components/library/profiles/HeroProfileEditorSections.tsx`), with `hooks/usePrefixDeps.ts` and `types/prefix-deps.ts`
- Native screen and route: `crates/crosshook-ui/src/screens/prefix_deps/` (`PrefixDepsPanel`: `panel.rs`, `repair.rs`), mounted by `screens/hero/profiles_tab.rs` and shared with the launch gate (`screens/launch/flow.rs`); view-model `crosshook-view-model/src/prefix_deps.rs`; bridge `crates/crosshook-ui/src/bridge/prefix_deps.rs` over the launch gate's `DepGatePort` (`bridge/launch/`)
- Tracking issue: Linear YAN-806 (M3-04); GitHub [#892](https://github.com/yandy-r/crosshook/issues/892); PR [#894](https://github.com/yandy-r/crosshook/pull/894). Repair Proton naming: YAN-2843 ([#962](https://github.com/yandy-r/crosshook/pull/962), [#982](https://github.com/yandy-r/crosshook/pull/982)). Interaction tests: YAN-905
- Fixture and test paths: `crates/crosshook-ui/src/shell/view/prefix_deps_tests.rs` (shell with a fake port), `crates/crosshook-ui/src/screens/prefix_deps/tests.rs`, `tests/a11y.rs`, `tests/errors.rs`, `tests/repair_confirm.rs`; view-model `crosshook-view-model/src/prefix_deps/tests.rs`. The launch gate side of the same port is in [launch.md](launch.md)

Status legend: **Ported** (same behaviour), **Differs** (approved difference, reason given), **Waived** (not covered by a native test, or not ported; the linked issue owns it).

## Controls

| Classic control                                                   | Native                                                                                            | Status  | Test / note                                                                                                                                                                                   |
| ----------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- | ------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Panel `aria-label="Prefix dependencies"`                          | `prefix-deps.panel`, named "Prefix Dependencies"                                                  | Ported  | `every_control_has_a_name`                                                                                                                                                                    |
| "No prefix dependencies are declared for this profile."           | same text                                                                                         | Ported  | `an_empty_dependency_list_draws_its_empty_state_in_the_shell`.                                                                                                                                |
| No prefix set                                                     | "Set a Wine prefix or Steam compatdata path to manage dependencies." (native-only caption)        | Ported  | `dependencies_without_a_prefix_draw_the_native_guidance_in_the_shell`.                                                                                                                        |
| Package status chips (`role="status"`, "pkg: state")              | `prefix-deps.package.<n>` rows with Installed / Missing / Install failed / Check failed / Unknown | Ported  | `every_control_has_a_name`, `journal_and_recovery_states_and_a_completion_refresh`                                                                                                            |
| Row Install / Retry (missing or failed packages)                  | the row's "Install <package>" button                                                              | Ported  | `install_confirmation_can_be_cancelled_and_completion_refreshes`, `every_control_has_a_name`                                                                                                  |
| Install All Missing (n)                                           | `prefix-deps.install-all`, same label                                                             | Ported  | `every_control_has_a_name`, `tab_and_the_d_pad_reach_every_control`                                                                                                                           |
| Check Now / Checking...                                           | `prefix-deps.check`; Checking… while it runs                                                      | Ported  | `a_failed_check_shows_its_error_and_check_now_comes_back`                                                                                                                                     |
| Check error (`role="alert"`)                                      | `prefix-deps.error`, a fixed path-free text; the status is re-read                                | Ported  | `a_failed_check_shows_its_error_and_check_now_comes_back`, `a_failed_check_keeps_its_error_through_the_refresh`                                                                               |
| Protontricks refused for a bad Steam App ID                       | names the fix                                                                                     | Ported  | `a_check_refused_for_the_steam_app_id_names_the_fix`                                                                                                                                          |
| No Refresh in Classic (status reloads after actions)              | `prefix-deps.refresh` "Refresh Status"                                                            | Differs | Native addition from PR [#894](https://github.com/yandy-r/crosshook/pull/894). `tab_and_the_d_pad_reach_every_control`                                                                        |
| No host-tool hint in Classic                                      | "Detected host tool · …" or Copy Protontricks install command (`prefix-deps.copy`)                | Differs | Native addition from PR [#894](https://github.com/yandy-r/crosshook/pull/894). `without_a_host_tool_the_install_command_copy_is_reachable`                                                    |
| Install confirmation modal (package list, Install / Cancel)       | shared overlay confirm listing the packages; Cancel, Escape and B close it and return focus       | Ported  | `install_confirmation_can_be_cancelled_and_completion_refreshes` (B via `DismissOverlayBack`), `escape_closes_the_install_confirm_without_installing`                                         |
| `<progress aria-label="Dependency installation in progress">`     | `prefix-deps.progress` "Installing dependencies…"                                                 | Ported  | `install_confirmation_can_be_cancelled_and_completion_refreshes`                                                                                                                              |
| Install log (`<pre>`, last 200 lines, "Waiting for output...")    | `prefix-deps.log` `LogView` "Dependency install log", bounded; Show Full Log / Hide Full Log      | Ported  | The full-log toggle is a native addition (PR [#894](https://github.com/yandy-r/crosshook/pull/894)). `the_shell_install_log_toggles_between_the_tail_and_full_log`.                           |
| Completion refreshes the status (`prefix-dep-complete`)           | the install feed's completion refreshes; "Dependencies installed." or a failure caption           | Ported  | `install_confirmation_can_be_cancelled_and_completion_refreshes`, `terminal_pending_install_refreshes_and_a_stale_result_cannot_change_scope`                                                 |
| Busy prefix note; the hook re-polls until it ends                 | `prefix-deps.busy` "Prefix busy. A job is using this prefix."; event-driven, no polling           | Differs | No polling in the native UI (CLAUDE.md native UI rules). `pending_repair_checks_the_job_result_and_busy_updates_are_event_driven`, `one_click_during_an_external_job_cannot_start_an_install` |
| Actions blocked while repair is required or its status is unknown | install buttons disabled; "Windows-version repair status is unavailable…" caption                 | Ported  | `offline_and_unverified_journals_block_install_but_not_check`                                                                                                                                 |
| Offline install refusal                                           | "Offline mode is on…" caption; install blocked, check allowed                                     | Ported  | `offline_and_unverified_journals_block_install_but_not_check`                                                                                                                                 |
| Live check vs. stale cache                                        | a live check result wins over a readable stale cache                                              | Ported  | `a_live_check_survives_readable_stale_cache_until_a_newer_observation`                                                                                                                        |

## Windows-version repair

| Classic control                                                        | Native                                                                                                 | Status  | Test / note                                                                                                                                                                    |
| ---------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------ | ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| "Prefix repair required" banner (`role="alert"`) with last error       | same heading; pending and failed rows get their own captions                                           | Ported  | `journal_and_recovery_states_and_a_completion_refresh`                                                                                                                         |
| Repair Prefix button, Repairing...                                     | `prefix-deps.repair`: "Restore Windows Version" or "Retry Windows Version Restore"; a progress caption | Ported  | `every_control_has_a_name`, `tab_and_the_d_pad_reach_every_control`                                                                                                            |
| Repair runs at once (no confirm)                                       | a confirm dialog first                                                                                 | Differs | PR [#894](https://github.com/yandy-r/crosshook/pull/894) confirms repairs through the shared overlay. `pending_repair_checks_the_job_result_and_busy_updates_are_event_driven` |
| Repair Proton notice (`data-testid="prefix-deps-repair-proton"`)       | `prefix-deps.repair-proton`; the confirm names the Proton build (YAN-2843)                             | Ported  | `repair_confirm_names_the_requesting_profiles_proton_build`                                                                                                                    |
| Escape on the repair confirm                                           | closes it; nothing repairs; the same confirm still works after                                         | Ported  | `escape_closes_the_repair_confirm_without_repairing`                                                                                                                           |
| Gamepad B on the repair confirm                                        | same as Escape                                                                                         | Ported  | `gamepad_b_closes_the_repair_confirm_without_repairing`                                                                                                                        |
| "CrossHook restored this prefix's Windows compatibility version…" note | recovery captions: restored, failed with its detail, repair cleared                                    | Ported  | `journal_and_recovery_states_and_a_completion_refresh`, `pending_repair_checks_the_job_result_and_busy_updates_are_event_driven`                                               |

## IPC and application services

| Classic command or event                                               | Native service call                                                   | Test                                                                                                                                 |
| ---------------------------------------------------------------------- | --------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------ |
| `get_dependency_status`                                                | `DepGatePort::dependency_status` (through `PrefixDepsPort::snapshot`) | `journal_and_recovery_states_and_a_completion_refresh`                                                                               |
| `get_prefix_version_repair_status`                                     | `DepGatePort::repair_status` (through `PrefixDepsPort::snapshot`)     | `journal_and_recovery_states_and_a_completion_refresh`                                                                               |
| `check_prefix_dependencies`                                            | `PrefixDepsPort::check` (the unkeyed `prefix-deps-check` job)         | `a_failed_check_shows_its_error_and_check_now_comes_back`                                                                            |
| `install_prefix_dependency` + `prefix-dep-log` / `prefix-dep-complete` | `DepGatePort::start_install` and its install feed                     | `install_confirmation_can_be_cancelled_and_completion_refreshes`; refusal mapping `install_errors_are_classified_without_their_text` |
| `repair_prefix_windows_version`                                        | `DepGatePort::repair` with the requesting profile                     | `pending_repair_checks_the_job_result_and_busy_updates_are_event_driven`                                                             |
| (polling while busy)                                                   | `PrefixDepsPort::activity` prefix activity feed                       | `pending_repair_checks_the_job_result_and_busy_updates_are_event_driven`                                                             |

- [x] The app implementation of `PrefixDepsPort` is Ported. `the_app_port_maps_the_fixture_services_into_a_snapshot` covers it at the bridge.
- [x] Completion and stale results cannot change the panel's scope (`terminal_pending_install_refreshes_and_a_stale_result_cannot_change_scope`).

## Focus and zones

- Zone: Content (Hero Detail → Profiles); the confirms open in the Overlay zone.
- Tab, Shift+Tab, Down and Right reach the package row, Check Now, Install All Missing and Refresh Status: `tab_and_the_d_pad_reach_every_control`. With a repair pending, Tab and Up also reach the repair button (same test).
- Without a host tool, Tab reaches Copy Protontricks install command: `without_a_host_tool_the_install_command_copy_is_reachable`.
- Escape and B close the repair confirm: `escape_closes_the_repair_confirm_without_repairing`, `gamepad_b_closes_the_repair_confirm_without_repairing`.
- Escape and B close the install confirm without installing: `escape_closes_the_install_confirm_without_installing`, `install_confirmation_can_be_cancelled_and_completion_refreshes` (B via `DismissOverlayBack`).

## Accessibility

- Every control has a name, including "Install <package>", "Check Now", "Install All Missing (1)", "Refresh Status" and "Retry Windows Version Restore": `every_control_has_a_name`.
- No service path reaches an accessible name: `a_failed_check_shows_its_error_and_check_now_comes_back`.
- The busy caption is named; the progress row is named "Installing dependencies".
- Frame budget: not required for this panel; no gate exists (n/a).

## Hardware

- [ ] Screen reader (Orca) pass over the panel, both confirms and the log: needs hardware run.
- [ ] Real controller through the panel and the confirms: needs hardware run.
- [ ] Steam Deck Game Mode ([YAN-2493](https://linear.app/itcn/issue/YAN-2493)): needs hardware run.
- [ ] Real Flatpak prefix install, interrupt and recovery (PR [#894](https://github.com/yandy-r/crosshook/pull/894) manual steps): needs hardware run.
- [x] Real Proton Wine re-check of the check, install, restore replay, repair and hung-check cleanup on g7, Classic, native and Flatpak (YAN-2839, 2026-12-05): see [m2-prefix-deps-recheck.md](../native-desktop-e1/m2-prefix-deps-recheck.md). The native check now names the missing Proton build (YAN-3199). A repair with the requesting profile's build fails once the prefix's own build is uninstalled (YAN-3203).

## Snapshots

`prefix-deps-repair` captures the failed Windows-version restore prompt on Hero Detail's Profiles tab at 1280x800 and 2560x1440, in both contrasts (YAN-3038; fixture `tests/support/m3_prefix_deps.rs`). The panel's buttons centre their labels, and the repair button keeps its content width (`prefix_deps::tests::layout`).

| Scenario                     | Fixture state and viewport                        | Approved hash | CI evidence |
| ---------------------------- | ------------------------------------------------- | ------------- | ----------- |
| Panel with a missing package | 1280x800 and 2560x1440, default and high contrast | none yet      | none yet    |
| Repair required banner       | 1280x800 and 2560x1440, default and high contrast | none yet      | none yet    |
| Install running with log     | 1280x800 and 2560x1440, default and high contrast | none yet      | none yet    |

- [x] Pixel baselines approved from the CI reference runners ([YAN-3038](https://linear.app/itcn/issue/YAN-3038)).
