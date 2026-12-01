# Native parity checklist: profile editor

- **Classic**: `ProfileFormSections.tsx` (Profiles page) and `HeroProfileEditorSections.tsx` (Hero Detail Profiles tab), with `profile-sections/`, `profile-form/`, `AutoPopulate.tsx`, `profileValidation.ts` and `createEmptyProfile.ts`.
- **Native**: `crosshook-ui/src/screens/profiles/editor/` (view), `crosshook-view-model/src/profile/editor/` (state and validation), `crosshook-ui/src/bridge/profile_editor.rs` (services). Not routed yet; the Profiles route and Hero Profiles tab mount it. For a manual run, use a `gallery` build: `crosshook-ui --gallery=profile-editor[:<profile>]` against an isolated `XDG_*` setup.
- **Tracking**: Linear YAN-881 and YAN-819, GitHub #745 and #769.
- **Tests**: view-model unit tests (`profile/editor/tests/`, `profile/editor/app/tests.rs`), bridge tests (`bridge/profile_editor/tests.rs`), behavior tests on fixture stores (`crosshook-ui/tests/profile_editor.rs`), and media/backdrop simulator and style snapshots (`screens/profiles/editor/sim_tests.rs`).

Status: ✅ ported and tested · ➖ intentionally different (reason given) · ⏭ gap, linked issue.

## Fields

The labels, placeholders, help texts and messages are copied verbatim from Classic (`fields.rs`). The fields shown for each launch method match `RuntimeSection.tsx` and `TrainerSection.tsx` (`EditorSection::fields`).

| Section  | Classic field (label → profile key)                                  | Control                                                                      | Status                                                                |
| -------- | -------------------------------------------------------------------- | ---------------------------------------------------------------------------- | --------------------------------------------------------------------- |
| Identity | Profile Name → file name                                             | text; read-only once saved                                                   | ✅                                                                    |
| Identity | Game Name → `game.name`                                              | text                                                                         | ✅                                                                    |
| Identity | Game Path → `game.executable_path` (derives the working directory)   | path + Browse (`.exe` filter unless native)                                  | ✅                                                                    |
| Identity | Steam App ID (read-only, resolved art id)                            | row                                                                          | ✅                                                                    |
| Identity | Cover art source (read-only)                                         | row                                                                          | ✅                                                                    |
| Runtime  | Runner Method → `launch.method` (+ `steam.enabled`)                  | select                                                                       | ✅                                                                    |
| Runtime  | Steam App ID → `steam.app_id` (steam)                                | text                                                                         | ✅                                                                    |
| Runtime  | Prefix Path → `steam.compatdata_path` (steam)                        | path + Browse (directory)                                                    | ✅                                                                    |
| Runtime  | Launcher Name → `steam.launcher.display_name` (steam, proton_run)    | text                                                                         | ✅                                                                    |
| Runtime  | Proton Path → `steam.proton_path` (steam)                            | detected installs + path + Browse                                            | ✅                                                                    |
| Runtime  | Auto-Populate Steam (cards, Apply, diagnostics, hints)               | panel                                                                        | ✅                                                                    |
| Runtime  | Prefix Path → `runtime.prefix_path` (proton_run)                     | path + Browse (directory)                                                    | ✅                                                                    |
| Runtime  | Steam App ID → `runtime.steam_app_id` (proton_run)                   | text with inline check                                                       | ✅                                                                    |
| Runtime  | umu store / umu codename → `runtime.umu_store` / `umu_codename`      | text                                                                         | ✅                                                                    |
| Runtime  | Working Directory → `runtime.working_directory` (proton_run, native) | path + Browse (directory)                                                    | ✅                                                                    |
| Runtime  | Runner → `runtime.umu_preference` (proton_run)                       | select with "Use global default (…)"                                         | ✅                                                                    |
| Runtime  | umu coverage hint                                                    | tooltip + hint                                                               | ⏭ YAN-2690                                                           |
| Runtime  | Proton Path → `runtime.proton_path` (proton_run)                     | detected installs + path + Browse                                            | ✅                                                                    |
| Runtime  | ProtonDB lookup card and apply (Classic page only)                   | panel                                                                        | ⏭ YAN-776                                                            |
| Trainer  | Trainer Path → `trainer.path`                                        | path + Browse (`.exe`)                                                       | ✅                                                                    |
| Trainer  | Trainer type (offline scoring) → `trainer.trainer_type`              | select over the catalog, Classic fallback                                    | ✅                                                                    |
| Trainer  | Offline help button and modal                                        | modal                                                                        | ⏭ YAN-783                                                            |
| Trainer  | Trainer Loading Mode → `trainer.loading_mode`                        | select                                                                       | ✅                                                                    |
| Trainer  | Prefix dependencies → `trainer.required_protontricks`                | input + Add + removable chips                                                | ✅ (known-verb suggestions ⏭ YAN-2690)                               |
| Trainer  | Network isolation → `launch.network_isolation`                       | checkbox, forced off for network trainers                                    | ✅                                                                    |
| Trainer  | Trainer gamescope → `launch.trainer_gamescope` (Hero)                | checkbox + derived-config notice                                             | ✅ switch; full config panel ⏭ YAN-891                               |
| Trainer  | Trainer Version (read-only) and Set Trainer Version                  | field + action                                                               | ⏭ YAN-777                                                            |
| Media    | Cover / Portrait / Background → `game.custom_*_art_path` (Hero)      | preview, source badge, Import / Fetch / Clear, contrast-safe cached backdrop | ✅ YAN-819; Fetch and the pre-blur follow that issue's explicit scope |
| Media    | Icon Path → `steam.launcher.icon_path` (non-native)                  | path + Browse (images)                                                       | ✅                                                                    |
| Other    | Custom environment variables (Classic page only)                     | key/value table                                                              | ⏭ YAN-885                                                            |
| Other    | Load Profile selector and pin (Classic page only)                    | select + pin                                                                 | ➖ the Library selects profiles; favorites YAN-861 (✅ below)         |
| Other    | Profile name suggestions (`datalist`)                                | suggestions                                                                  | ⏭ YAN-2690                                                           |
| Other    | Game metadata bar, runtime suggestion banner (Hero)                  | panels                                                                       | ⏭ YAN-2690                                                           |
| Other    | Prefix dependencies panel, health block (Hero)                       | panels                                                                       | ⏭ YAN-806, YAN-783                                                   |
| Other    | Review mode, autosave, rename, duplicate, delete                     | modes and modals                                                             | ✅ see [Workspace](#workspace-yan-887)                                |

## Validation

| Rule                                      | Message (verbatim)                                                                 | When                       | Native                                                             |
| ----------------------------------------- | ---------------------------------------------------------------------------------- | -------------------------- | ------------------------------------------------------------------ |
| Blank profile name                        | Profile name is required.                                                          | Save                       | ✅ by the field, focus, assertive announcement (➖ Classic banner) |
| Blank game path                           | Game executable path is required before saving a profile.                          | Save                       | ✅ by the field (➖ Classic banner)                                |
| `proton_run` Steam App ID not 1–12 digits | App ID must contain digits only                                                    | While typing, non-blocking | ✅                                                                 |
| Backend name or Steam App ID error        | Backend message (`Validation { field: "profile" \| "runtime.steam_app_id" }`)      | Save result                | ✅ by the field; banner if the method hides the field              |
| Other backend errors                      | Backend message                                                                    | Save result                | ✅ banner, announced                                               |
| Prefix dependency verb                    | Use lowercase letters, numbers, underscores, or hyphens; do not start with a flag. | Add                        | ✅                                                                 |
| Duplicate prefix dependency               | `<verb>` is already declared.                                                      | Add                        | ✅                                                                 |

## IPC and application services

| Classic command                     | Native                                                                                                                                                               | Test                                                            |
| ----------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------- |
| `profile_load` (no collection)      | `profiles.load` + `collections.apply_defaults(None)` + `clear_extra` + `normalize_profile_for_edit`                                                                  | behavior: golden and every-section saves                        |
| `profile_save`                      | `apply_draft` (changed fields only) + `ProfileWriter::save`                                                                                                          | behavior: byte-identical with Classic and the M1-38 `save.toml` |
| `createEmptyProfile()`              | `empty_profile()`                                                                                                                                                    | view-model `app` tests, behavior new-profile save               |
| `list_proton_installs`              | `steam.list_proton_installs` on load, Reload, and a changed Steam root on blur or pick                                                                               | view-model async tests                                          |
| `default_steam_client_install_path` | `steam.default_client_install_path` in the editor context                                                                                                            | view-model tests                                                |
| `get_trainer_type_catalog`          | `offline.trainer_type_catalog` in the editor context                                                                                                                 | view-model tests                                                |
| `settings_load` (umu default)       | `settings.load` in the editor context                                                                                                                                | —                                                               |
| `auto_populate_steam`               | `steam.auto_populate`                                                                                                                                                | view-model async tests                                          |
| `normalize_host_path` (Host)        | `resolve_picked_host_path_default` after the chooser                                                                                                                 | bridge tests                                                    |
| `import_custom_art`                 | M1-22 art portal with image globs + MIME filters, host normalization, bounded `steam.import_custom_art`; result enters the existing draft                            | view-model, bridge and simulator tests; real portal ⏭ YAN-2705 |
| `fetch_game_cover_art` (shared)     | `steam.fetch_cover_art`: keyless Steam CDN preserved; cache-only when offline or settings are unreadable                                                             | service tests                                                   |
| YAN-819 Media Fetch                 | `steam.fetch_profile_art`: cache-only when offline/keyless; keyed online uses SteamGridDB → CDN → stale; `GameArtChanged` invalidates Library / Hero / editor caches | service and simulator tests                                     |

- [x] Typing calls no service (behavior test counts port calls).
- [x] Stale answers (load, Proton, auto-populate, chooser) are dropped by request id.
- [x] Writes go through `ProfileWriter`; the saved profile reloads unless edited meanwhile.

## Focus and accessibility

- [x] A failed save selects the first invalid field's section and focuses it; the error shows under the field with `Role::Alert`.
- [x] Errors and the save confirmation are spoken through the live-region announcer (assertive and polite).
- [x] Every control is a focus-layer stop with a role and an accessible name; tabs use the form `TabStrip`.
- [ ] Screen reader (Orca) and controller checks: not run for this port; covered by the M5 platform runs (YAN-818).

## Manual runs

- [x] E1 (Omarchy, Hyprland, AMD): opened a seeded profile on the real display with an isolated `XDG_*` setup, edited the game name with the keyboard, saved, switched sections; the TOML on disk changed as expected.
- [ ] Portal pickers in Flatpak on GNOME and KDE: YAN-2682 (needs Yandy).
- [ ] Steam Deck Desktop Mode: YAN-2493.
- [ ] YAN-819 media imports and on-screen backdrop contrast on GNOME/KDE: YAN-2705 (needs Yandy).

## Workspace (YAN-887)

- **Native**: `crosshook-ui/src/screens/profiles/workspace/` (actions bar, rename, delete, duplicate, new-profile review), `screens/profiles/autosave.rs` (driver over the M2-12 machine), `screens/profiles/editor/{autosave_view,chip,conflict}.rs`, `screens/profiles/review.rs` (reusable review dialog), `bridge/profile_autosave.rs` and `bridge/profile_actions.rs` (services). `--gallery=profile-editor[:<profile>]` opens the workspace.
- **Tracking**: Linear YAN-887, GitHub #761.
- **Tests**: driver sequences (`screens/profiles/autosave/tests.rs`), workspace rules, bridge revision tests, fixture-store behavior tests (`crosshook-ui/tests/profile_workspace.rs`).

| Classic                                                         | Native                                                                                                     | Status                                                                                                                        |
| --------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| Hero autosave, 350 ms debounce (`useHeroProfilesAutosave`)      | M2-12 machine, 350 ms debounce, 2 s max wait, retries 1/2/4/8 s; one one-shot timer only while needed      | ✅; ➖ max wait and retries are the machine's defaults. YAN-1987 (edits after the first save dropped) does not occur (tested) |
| `validateProfileForSave` before an autosave                     | Same check; the chip shows the message and the next edit tries again                                       | ✅                                                                                                                            |
| Chip: "Saving profile…", "Profile saved", "Profile save failed" | Machine labels; error chip with Retry; conflict chip with Resolve; polite live region                      | ✅; ➖ Retry and Resolve are new                                                                                              |
| No external-change handling (a stale autosave overwrites)       | Writes are refused when the file changed since it was read; conflict dialog with a field summary           | ➖ new: "Keep my changes" replays only the user's edited fields onto the newer file; "Reload from disk" drops the edits       |
| `selectCard` flushes before switching                           | `open_after_save`, `leave_then`, window-close guard: flush, and stay when the write fails                  | ✅                                                                                                                            |
| Rename overlay, F2, validation (empty, unchanged, taken)        | Dialog with inline errors (also invalid file-name characters and backend refusals), F2 outside text fields | ✅; ➖ the dialog stays open on a backend error and shows it under the field (Classic closes and shows a page error)          |
| Rename toast "Renamed to ‘…’" with Undo                         | Toast with Undo; body when an exported launcher was removed                                                | ✅; ➖ the launcher re-export prompt is a toast body, not a pending-export flag                                               |
| Duplicate: backend names the copy `"<name> (Copy)"`, opens it   | Same `ProfileWriter::duplicate`; writes pending edits first                                                | ✅ (no name prompt: Classic has none and the store picks the name in one write)                                               |
| Delete overlay naming the profile and its launcher files        | Destructive confirm naming the profile; "Delete Profile and Launcher" when one exists                      | ✅; ➖ launcher paths are not printed (path-free dialogs). Pending edits are dropped and no write runs behind the delete      |
| After delete: keep selection or load `names[0]`                 | Opens the next profile in sorted order, else the previous, else a new profile; `WorkspaceEvent::Deleted`   | ➖ hosts move card focus from the event                                                                                       |
| `ProfileReviewModal` (install, community import)                | `review::open` with status chip, rows (`Not set`), description, Cancel / confirm                           | ✅ reusable; used before a new profile replaces a saved one of the same name                                                  |

## Exchange, favorites and known-good (YAN-861)

- **Native**: `crosshook-view-model/src/profile/exchange.rs` (flow and disabled reasons), `crosshook-ui/src/screens/profiles/workspace/{exchange,exchange_bar}.rs` (actions, dialogs, toasts), `screens/hero/known_good.rs` (hero quick action), `bridge/profile_exchange.rs` and the `OpenDirectory` seam in `bridge/portals.rs`; app side `crosshook-app/src/services/profiles/exchange.rs` and `ProfileWriter::mark_latest_known_good`.
- **Tracking**: Linear YAN-861.
- **Tests**: view-model flows (`profile/exchange/tests.rs`), `ProfileWriter` import/export/known-good tests (`services/profiles/tests/exchange.rs`), community export without machine-local data (`services/community/tests/imports.rs`), fixture-store workspace flows (`crosshook-ui/tests/profile_exchange.rs`).

| Classic                                                            | Native                                                                                                                                                           | Status                                                                                                                                                                              |
| ------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Favorite toggle (Library card, context rail)                       | Library and hero header (YAN-854/872); workspace toggle emits `WorkspaceEvent::ToggleFavorite` for the host's Library toggle                                     | ✅ one path (`LibraryIntent::ToggleFavorite` → `ProfileWriter::set_favorite`); `favorite_toggled` refreshes favorites only (tested). Command palette entry is M4-10                 |
| Preview (`profile_export_toml`, hooks stripped) in a modal         | Export TOML…: portal save dialog (`<slug>.toml`), then `ProfileWriter::export_toml_file`, the same text byte for byte, written atomically                        | ➖ writes a file instead of a preview modal; refuses targets inside CrossHook's config, data and state folders and non-regular files; "Open folder" toast (OpenURI `OpenDirectory`) |
| Community Export (`community_export_profile`, save dialog)         | Community Export…: portal save dialog (`<slug>.json`, Classic name), then `CommunityService::export_profile_file`                                                | ✅; toast names the file, not the path                                                                                                                                              |
| Mark known good (history panel, per revision)                      | Mark Known-Good in the workspace and hero: tags the newest revision; disabled without metadata with Classic's text                                               | ➖ per-revision marking stays with history (M4-13)                                                                                                                                  |
| Legacy import (`profile_import_legacy`, removed in #593; CLI only) | Import Legacy…: portal open dialog (`.profile`), review modal, `ProfileWriter::import_legacy` (one `O_NOFOLLOW` read, regular file, ≤ 64 KiB), opens the profile | ➖ never replaces a profile: a taken name stops before the review                                                                                                                   |
