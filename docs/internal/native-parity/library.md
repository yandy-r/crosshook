# Native parity checklist: Library

- Classic screen and route: `src/components/pages/LibraryPage.tsx` (`library`), with `LibraryToolbar.tsx`, `LibraryGrid.tsx`, `LibraryList.tsx`, `LibraryCard.tsx`, `LibraryListRow.tsx`, `useLibraryProfiles.ts`, `useLibraryHitboxClicks.ts`
- Native screen and route: `crates/crosshook-ui/src/screens/library/` (`Route::Library`, the home route)
- Tracking issue: Linear YAN-854 (M2-01), GitHub #757
- Fixture and test paths: `crates/crosshook-ui/src/screens/library/tests.rs` (shell + fake `LibraryHost`), `crates/crosshook-ui/src/bridge/library/tests.rs`, `crates/crosshook-ui/src/bridge/library/view_mode.rs` (tempdir `settings.toml`), `crates/crosshook-view-model/src/library/{tests,prefs_tests,proptests}.rs`

Status legend: **Ported** (same behaviour), **Seam** (control present, its target is a later issue), **Deferred** (not drawn; owned by the named issue), **Differs** (approved difference, reason given).

## Controls

| Classic control                                                                   | Native                                                                       | Status        | Test / note                                                                                                          |
| --------------------------------------------------------------------------------- | ---------------------------------------------------------------------------- | ------------- | -------------------------------------------------------------------------------------------------------------------- |
| Search field (`Search games...`)                                                  | `library.search`, GPUI Kit `Input`                                           | Ported        | `typing_in_search_filters_in_memory_on_each_keystroke`; trim + lowercase on name or game name                        |
| Search timing                                                                     | filters on every keystroke                                                   | Ported        | Classic `useLibraryProfiles` has no debounce; no service call per key                                                |
| Sort chip Recent / Name                                                           | `library.sort.recent` / `library.sort.name`                                  | Ported        | `chips_switch_sort_and_filter`; comparator divergences documented in the view-model README                           |
| Filter chip All                                                                   | `library.filter.all`                                                         | Ported        | `chips_switch_sort_and_filter`                                                                                       |
| Filter chip Favorites                                                             | `library.filter.favorites`                                                   | Ported        | disabled with a tooltip when the metadata store is disabled (`without_metadata_the_favorites_controls_are_inert`)    |
| Filter chip Installed                                                             | `library.filter.installed`                                                   | Ported        | Steam App ID non-empty and not `0`                                                                                   |
| Filter chip Running                                                               | `library.filter.running` with a count badge                                  | Ported        | `currently_playing_follows_session_events_without_polling`; badge hidden at 0                                        |
| Grid / List toggle                                                                | `library.view.grid` / `library.view.list`                                    | Ported        | persisted to `[ui] library_view_mode`; `view_mode_toggles_persists_and_is_restored_on_the_next_start`                |
| Import from Steam                                                                 | `library.import-steam`, disabled + tooltip                                   | Seam          | Steam import dialog not ported yet                                                                                   |
| Add game                                                                          | `library.add-game`, disabled + tooltip                                       | Seam          | onboarding wizard: YAN-870 (M3-07)                                                                                   |
| Command palette button (⌘K)                                                       | not drawn                                                                    | Deferred      | YAN-840 (M4-10)                                                                                                      |
| Card click (select for inspector)                                                 | VirtualList cursor → `Select`                                                | Ported        | `enter_opens_hero_detail_and_the_cursor_selects`; inspector rail content: YAN-865                                    |
| Card double click / Enter (details)                                               | `LibraryHost::open_detail(Overview)`                                         | Seam          | Hero Detail: YAN-872 (M2-03); production shows an info toast until then                                              |
| Card details button                                                               | `library.details` icon button                                                | Seam          | same seam                                                                                                            |
| Card Launch button                                                                | `library.launch` → `open_detail(LaunchOptions)`                              | Seam          | Classic also opens Hero Detail's launch tab; YAN-872 / YAN-803                                                       |
| Card Edit button                                                                  | `library.edit` → `open_detail(Profiles)`                                     | Seam          | YAN-872                                                                                                              |
| Card favorite heart                                                               | `library.favorite`, optimistic                                               | Ported        | `favorite_toggle_is_immediate_and_its_event_skips_reload_and_health`, `a_failed_favorite_save_rolls_back_and_toasts` |
| Card context menu (right click, Shift+F10)                                        | not drawn                                                                    | Deferred      | YAN-865 (M2-02)                                                                                                      |
| Card cover / skeleton / initials                                                  | M1-21 `CoverArt` per visible window + prefetch; static placeholder; initials | Ported        | custom cover art: YAN-2686; animated skeletons: YAN-841                                                              |
| Card title when no art                                                            | title in the footer                                                          | Ported        |                                                                                                                      |
| Card selected style                                                               | accent border                                                                | Ported        |                                                                                                                      |
| List columns: thumbnail, favorite badge, game name (`Unnamed Game`), profile name | same                                                                         | Ported        |                                                                                                                      |
| List actions: details, Launch, favorite, edit                                     | same order                                                                   | Ported / Seam | as for cards                                                                                                         |
| Empty library ("Add your first game")                                             | same text, CTA buttons disabled + tooltip                                    | Ported / Seam | `empty_library_and_no_matches_are_different_states`                                                                  |
| No matches ("No games match your search or filters.")                             | same                                                                         | Ported        | same test                                                                                                            |
| Loading                                                                           | 12 static placeholder tiles (grid) or rows (list)                            | Ported        | M1-44 / YAN-841 animates them                                                                                        |
| Load failure                                                                      | first load: message + Retry (`library.retry`); reload: banner + Retry        | Differs       | Classic shows nothing useful; native offers a retry                                                                  |
| Keyboard: arrows, Page Up/Down, Home/End                                          | VirtualList cursor                                                           | Ported        | grid moves by row/column                                                                                             |
| Keyboard: F on a card                                                             | toggles its favorite                                                         | Differs       | Classic reaches the heart with Tab; the native list is one focus stop                                                |

## IPC and application services

| Classic command or event                            | Payload or observable result                  | Native service, effect or event                                                      | Test                                                                                         |
| --------------------------------------------------- | --------------------------------------------- | ------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------- |
| `profile_list_summaries` + `profile_list_favorites` | cards                                         | `LibraryEffect::LoadProfiles` → `ProfilesService::list_summaries` / `list_favorites` | `mounts_with_one_load_one_snapshot_and_the_grid`                                             |
| `profile_set_favorite`                              | flag stored                                   | `LibraryEffect::SetFavorite` → `ProfileWriter` (metadata only)                       | `favorite_toggle_is_immediate_…`, isolated real run                                          |
| `profiles-changed` (`favorite_toggled`)             | full reload + health re-validation in Classic | `RefreshFavorites` → favorites list only; never health                               | `favorite_toggle_is_immediate_and_its_event_skips_reload_and_health`                         |
| `profiles-changed` (other reasons)                  | reload                                        | `Refresh`                                                                            | `app_events_map_to_library_intents`                                                          |
| `list_running_profiles` polled every 3 s            | running set                                   | one `running_sessions_snapshot` at mount + `SessionStarted`/`SessionExited`          | `currently_playing_follows_session_events_without_polling`, `nothing_polls_running_profiles` |
| `fetch_game_cover_art` per card                     | cover URL                                     | `CoverArt::want` per visible window (`AppCoverArt`)                                  | M1-21 tests                                                                                  |
| WebKit `localStorage` view mode                     | grid / list                                   | `[ui] library_view_mode` via `SettingsService` (ordered writer)                      | `view_mode.rs` tests                                                                         |

## Focus and zones

- [x] Initial focus: none; F6 reaches the content zone, whose first control is the search field.
- [x] Tab order: search, sort chips, filter chips, view toggle, (disabled trailing buttons skipped), grid or list (one stop), Retry when shown.
- [x] The grid/list is one focus stop; arrows move its cursor; a move off the edge returns to the layer.
- [ ] Gamepad A on a card (maps to `ActivateItem`): not run; needs a controller (YAN-2493 / Needs Yandy).

## Accessibility

- [x] Chips and view toggles expose `aria-toggled`; the Running chip's name includes the count.
- [x] Card buttons carry Classic's labels (`Launch …`, `Favorite …`/`Unfavorite …`, `Edit …`, `View details for …`).
- [ ] Screen-reader pass (Orca): not run in this change; covered by YAN-899.

## Real display check

Run on E1 (Omarchy/Hyprland, AMD, Vulkan) against an isolated `HOME`/`XDG_*` root with 500 fixture profiles: grid with covers, search, list toggle, restart restores list, favorite with F persisted to the isolated `metadata.db`. Frame-time and keystroke-latency numbers were **not** recorded (machine under build load); see YAN-2692 for the bench scenarios.

## Snapshots

| Scenario | Fixture state and viewport | Approved hash | CI evidence                                                                                          |
| -------- | -------------------------- | ------------- | ---------------------------------------------------------------------------------------------------- |
| —        | none added in this change  | —             | lavapipe is not available on the development host; a Library baseline is part of YAN-2692 |
