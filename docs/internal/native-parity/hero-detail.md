# Native parity checklist: Hero Detail

- Classic screen and route: the per-game mode of the Library, `src/components/library/GameDetail.tsx` with `HeroDetailHeader.tsx`, `HeroDetailTabs.tsx` (`hero-detail-model.ts`), `HeroDetailPanels.tsx`, `HeroDetailProfilesTab.tsx`, `HeroProfileCardList.tsx`, `HeroDetailLaunchTab.tsx`, `HeroDetailTrainerTab.tsx`, `GameDetailsMetadataSection.tsx`, `GameDetailsHealthSection.tsx` and `GameDetailsCompatibilitySection.tsx`
- Native screen and route: `crates/crosshook-ui/src/screens/hero/` (M2-03), drawn by the shell (`shell/view/hero.rs`) on `Route::Library` with a `HeroLocation`; state in `crosshook-view-model/src/hero/`
- Tracking issues: Linear YAN-872 (M2-03), YAN-827 (M2-10), YAN-887 (M2-05), YAN-861 (M2-13), all Done; GitHub #765. Open: YAN-2782, YAN-878 (M3-08), YAN-852 (M4-13), YAN-858 (M4-14)
- Fixture and test paths: `crates/crosshook-ui/tests/core_loop/hero.rs` (the production shell over fixture stores, with the real profile and health services), `crates/crosshook-ui/src/screens/hero/tests.rs` and `trainer_tab/tests.rs` (shell and fakes), `crates/crosshook-ui/tests/hero_trainer.rs` (byte-identical save), `src/bridge/hero/tests.rs`, `src/bridge/hero_trainer.rs`, `crosshook-view-model/src/hero/detail/tests.rs`; text snapshot `crates/crosshook-ui/tests/snapshots/hero_layout.txt`

Status legend: **Ported** (same behaviour), **Seam** (control present, its target is a later issue), **Deferred** (not drawn; owned by the named issue), **Differs** (approved difference, reason and issue given).

## Controls

| Classic control                                                                     | Native                                                                                  | Status                               | Test / note                                                                                                                       |
| ----------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------- | ------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------- |
| Open details: Enter, double click, the card's details button                        | Enter on the focused grid → `Shell::open_hero`; Overview, or the game's remembered tab  | Ported                               | core_loop `enter_opens_hero_detail_on_the_stored_profile_and_back_returns_to_the_grid`; hero `enter_opens_overview_and_escape…`   |
| Back button, Escape, gamepad B, Alt+Left                                            | `hero.back`, Escape and the shell's history; the grid cursor and focus come back        | Ported                               | same core_loop test; hero `gamepad_b_and_the_back_button_leave_the_hero`; hardware gamepad: YAN-2696                              |
| Focus on entry                                                                      | the shown tab (`hero.tab.N`)                                                            | Ported                               | core_loop `ctrl_pgdn_and_pgup_cycle_every_tab_with_focus_on_the_strip`                                                            |
| Header: portrait, title, status chips                                               | `header.rs`                                                                             | Ported                               | pixel snapshots `hero-detail-*`                                                                                                   |
| Quick action Launch                                                                 | `hero.launch` → the launch flow, then the Launch options tab                            | Ported                               | core_loop `the_hero_launch_button_gates_validates_and_streams_logs_into_the_console_until_exit`; see [Launch](launch.md)          |
| Quick action Favorite                                                               | `hero.favorite` → the Library's one toggle path (`ProfileWriter::set_favorite`)         | Ported                               | hero `launch_and_favorite_go_through_the_shell`; core_loop favorite test                                                          |
| Quick action Mark Known-Good                                                        | `hero.known-good` → `ProfileWriter::mark_latest_known_good`, success toast              | Ported                               | core_loop `mark_known_good_from_the_hero_tags_the_newest_revision_and_toasts`                                                     |
| Quick action Edit profile                                                           | `hero.edit` → the Profiles tab                                                          | Ported                               | core_loop `the_hero_profiles_tab_has_no_embedded_profile_editor_until_yan_2782`                                                   |
| Tab strip: Overview, Profiles, Launch options, Trainer, History, Compatibility      | all six for every method; `ctrl-pageup` / `ctrl-pagedown` wrap, focus follows           | Ported (LB/RB on hardware: YAN-2696) | core_loop `ctrl_pgdn_and_pgup_cycle_every_tab_with_focus_on_the_strip`; hero `ctrl_page_keys_cycle_tabs…`                         |
| Tab remembered per game                                                             | `HeroDetailViewModel::remembered_tab`                                                   | Ported                               | hero `ctrl_page_keys_cycle_tabs_and_the_tab_survives_route_switches`                                                              |
| Overview: metadata, health and path sections and their buttons                      | `overview.rs`                                                                           | Ported                               | pixel snapshots; the Launch options cards it links to are YAN-878                                                                 |
| Profiles tab: the game's profile cards with the active selector                     | `hero.profile.N`, `aria-selected`; selecting one switches the active profile            | Ported                               | core_loop `profiles_tab_lists_the_games_profiles_and_switches_the_active_profile`                                                 |
| Profiles tab: the embedded editor and actions bar (`HeroProfileEditorSections.tsx`) | a placeholder next to the cards                                                         | Deferred YAN-2782                    | core_loop `the_hero_profiles_tab_has_no_embedded_profile_editor_until_yan_2782` pins the gap (YAN-887's Hero mounting)            |
| Launch options tab                                                                  | the launch section and pipeline; a Classic card for the option cards                    | Seam YAN-878                         | see [Launch](launch.md)                                                                                                           |
| Trainer tab: trainer fields (inline edit), hooks, injection config, 200-row tail    | `trainer_tab.rs`                                                                        | Ported                               | core_loop `trainer_tab_inline_edit_autosaves_byte_identical_to_classic`, `trainer_tail_shows_only_trainer_session_injection_rows` |
| History tab                                                                         | "Open in Classic" placeholder                                                           | Deferred YAN-852                     | hero `placeholders_name_their_issue_and_hand_off_to_classic`                                                                      |
| Compatibility tab                                                                   | "Open in Classic" placeholder                                                           | Deferred YAN-858                     | same                                                                                                                              |
| "Switch to Classic at this tab"                                                     | `hero.open-classic`; a pending trainer write settles first, or the handoff is cancelled | Ported (hardware: YAN-2702)          | `hero/tests.rs`; `bridge/handoff.rs`                                                                                              |
| The open game is renamed or deleted                                                 | Hero Detail closes to the Library with a toast                                          | Ported                               | hero `the_hero_closes_when_its_game_leaves_the_library`                                                                           |

## IPC and application services

| Classic command or event                 | Payload or observable result   | Native service, effect or event                                                                      | Test                                                                                                |
| ---------------------------------------- | ------------------------------ | ---------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------- |
| `profile_load` (summary)                 | the header and overview values | `HeroPort::load_profile` (`normalize_profile_for_edit`)                                              | core_loop `enter_opens_hero_detail…` (the stored fixture values)                                    |
| health check of the open profile         | chips and the health section   | `HeroPort::load_health` (one profile, not a batch scan)                                              | core_loop (health loaded)                                                                           |
| `fetch_game_metadata`                    | Steam store section            | `HeroPort::load_metadata`; offline or keyless leaves it unavailable                                  | `src/bridge/hero/tests.rs`                                                                          |
| `profile_set_favorite`                   | flag stored                    | `HeroEvent::ToggleFavorite` → the Library → `ProfileWriter`                                          | core_loop `the_favorite_key_saves_through_the_writer_and_the_favorites_chip_filters`                |
| `profile_mark_known_good`                | newest revision tagged         | `AppProfileExchange::mark_known_good` → `HeroEvent::Notice`                                          | core_loop exchange test (flags equal a Classic twin's)                                              |
| `launch_game` / `launch_trainer`         | session events                 | `HeroEvent::Launch` → `LaunchFlow` → `LaunchService`                                                 | see [Launch](launch.md)                                                                             |
| `profiles-changed`                       | reload                         | only the active profile reloads; a favorite-only change never reloads; a clean Trainer tab refetches | hero `a_profile_change_reloads_only_the_active_profile`; trainer `refresh_refetches_a_clean_draft…` |
| `launch-log`, `injection-log`            | console output, trainer tail   | `SessionUpdate` streams scoped by session id                                                         | core_loop `trainer_tail_shows_only_trainer_session_injection_rows`                                  |
| `fetch_game_cover_art`, `convertFileSrc` | portrait and backdrop          | `AppCoverArt` per visible image                                                                      | hero `an_art_change_reloads_hero_art_without_reloading_the_profile`                                 |

- [x] Success, failure and event ordering: the trainer tail takes only trainer-session rows of the open profile; game output goes to the console.
- [x] Writes go through the application service and reload from the fixture store (byte-identical TOML, `tests/hero_trainer.rs` and the core-loop trainer edit).

## Focus and zones

- [x] Entry focuses the shown tab; Back and Escape return the grid's cursor and focus (core_loop).
- [x] Ctrl+PgUp/PgDn move the selection and the focus together; a route switch restores the remembered tab.
- [x] The page is one scroll container: keyboard moves reveal controls below the fold at deck size (`keyboard_moves_reveal_controls_below_the_fold_at_deck_size`).
- [ ] Gamepad LB/RB, A and B on hardware: YAN-2696 (needs Yandy).

## Accessibility

- [x] Tabs expose role, name and selection; the card list exposes `aria-selected`; quick actions carry Classic's labels.
- [x] Toasts and status changes go through the live-region announcer.
- [ ] Screen-reader pass (Orca): YAN-867 (M2-14), YAN-899.

## Responsive (Playwright `smoke.spec.ts`)

| Scenario                                                              | Native                                                                                 | Status | Test / note                                                                    |
| --------------------------------------------------------------------- | -------------------------------------------------------------------------------------- | ------ | ------------------------------------------------------------------------------ |
| "hero detail opens and Back returns to library grid at desktop width" | 1920x1080: desk bucket, inspector rail                                                 | Ported | core_loop Back test; pixel snapshot `hero-detail-1920x1080`                    |
| "hero detail overview deep-link opens launch options tab"             | the card's Launch button opens the tab                                                 | Ported | `LibraryCard` Launch → `open_detail(LaunchOptions)`                            |
| "hero detail works at deck width without inspector" (1024x800)        | Deck bucket (below 1100): no inspector, status-bar console                             | Ported | `shell/view/tests.rs` `layout_snapshots_match_at_the_acceptance_sizes`         |
| "hero detail responsive no-horizontal-overflow"                       | the page scrolls vertically only                                                       | Ported | `hero_layout.txt`; pixel snapshots at 1280, 1920 and 3440                      |
| "launch pipeline node count is stable on hero detail launch options"  | `launch_pipeline.txt`                                                                  | Ported | `pipeline_snapshots_match_for_every_fixture_state_at_deck_and_desk_widths`     |
| Context rail at ultrawide (3440x1440)                                 | drawn next to the inspector from 3300 px (Classic's `CONTEXT_RAIL_MIN_VIEWPORT_WIDTH`) | Ported | pixel snapshot `hero-detail-3440x1440`; `shell_sizes_show_the_selected_rails…` |

## Snapshots

Approved hashes live in `crates/crosshook-ui/tests/snapshots/` and are verified three times per PR by `.github/workflows/native-ui-snapshots.yml` on lavapipe.

| Scenario                        | Fixture state and viewport                | Approved hash (SHA-256)                                            |
| ------------------------------- | ----------------------------------------- | ------------------------------------------------------------------ |
| `hero-detail-1280x800`          | Overview, "Alpha Quest", deck             | `91215b3cc527d93d3814a5b26d6d30a3835f339c11debd075b07bd5a69ba21f4` |
| `hero-detail-1920x1080`         | Overview, desk                            | `e61ae9c4d7eb62dcc43559156db766004a941ebed682ac2dd633c3ba4167b7aa` |
| `hero-detail-3440x1440`         | Overview, ultrawide with the context rail | `e94f4e510eff291fb9e9d3d9c63485740867eabbd20da2f748de9e65787f990c` |
| `hero-launch-options-1280x800`  | Launch options, deck                      | `383fbce0950f07533b09c854e11072da03a1b8c2278c9ead25d4d5af4e2809ac` |
| `hero-launch-options-1920x1080` | Launch options, desk                      | `8669589de0bba94870a5c6c322cebe4d3411f6b67c13fe28160468cf670d5077` |

- [x] Reviewed: the deck-width images (header, chips, quick actions, the six-tab strip, the summary sections and the console status bar); the desk and ultrawide images by dimensions and content profile.
