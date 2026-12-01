# Native parity checklist: profile editor

- **Classic**: `ProfileFormSections.tsx` (Profiles page) and `HeroProfileEditorSections.tsx` (Hero Detail Profiles tab), with `profile-sections/`, `profile-form/`, `AutoPopulate.tsx`, `profileValidation.ts` and `createEmptyProfile.ts`.
- **Native**: `crosshook-ui/src/screens/profiles/editor/` (view), `crosshook-view-model/src/profile/editor/` (state and validation), `crosshook-ui/src/bridge/profile_editor.rs` (services). Not routed yet; the Profiles route and Hero Profiles tab mount it. For a manual run, use a `gallery` build: `crosshook-ui --gallery=profile-editor[:<profile>]` against an isolated `XDG_*` setup.
- **Tracking**: Linear YAN-881, GitHub #745.
- **Tests**: view-model unit tests (`profile/editor/tests/`, `profile/editor/app/tests.rs`), bridge tests (`bridge/profile_editor/tests.rs`), behavior tests on fixture stores (`crosshook-ui/tests/profile_editor.rs`).

Status: ✅ ported and tested · ➖ intentionally different (reason given) · ⏭ gap, linked issue.

## Fields

The labels, placeholders, help texts and messages are copied verbatim from Classic (`fields.rs`). The fields shown for each launch method match `RuntimeSection.tsx` and `TrainerSection.tsx` (`EditorSection::fields`).

| Section  | Classic field (label → profile key)                                  | Control                                     | Status                                             |
| -------- | -------------------------------------------------------------------- | ------------------------------------------- | -------------------------------------------------- |
| Identity | Profile Name → file name                                             | text; read-only once saved                  | ✅                                                 |
| Identity | Game Name → `game.name`                                              | text                                        | ✅                                                 |
| Identity | Game Path → `game.executable_path` (derives the working directory)   | path + Browse (`.exe` filter unless native) | ✅ (Browse ⏭ YAN-2689)                             |
| Identity | Steam App ID (read-only, resolved art id)                            | row                                         | ✅                                                 |
| Identity | Cover art source (read-only)                                         | row                                         | ✅                                                 |
| Runtime  | Runner Method → `launch.method` (+ `steam.enabled`)                  | select                                      | ✅                                                 |
| Runtime  | Steam App ID → `steam.app_id` (steam)                                | text                                        | ✅                                                 |
| Runtime  | Prefix Path → `steam.compatdata_path` (steam)                        | path + Browse (directory)                   | ✅ (Browse ⏭ YAN-2689)                             |
| Runtime  | Launcher Name → `steam.launcher.display_name` (steam, proton_run)    | text                                        | ✅                                                 |
| Runtime  | Proton Path → `steam.proton_path` (steam)                            | detected installs + path + Browse           | ✅ (Browse ⏭ YAN-2689)                             |
| Runtime  | Auto-Populate Steam (cards, Apply, diagnostics, hints)               | panel                                       | ✅                                                 |
| Runtime  | Prefix Path → `runtime.prefix_path` (proton_run)                     | path + Browse (directory)                   | ✅ (Browse ⏭ YAN-2689)                             |
| Runtime  | Steam App ID → `runtime.steam_app_id` (proton_run)                   | text with inline check                      | ✅                                                 |
| Runtime  | umu store / umu codename → `runtime.umu_store` / `umu_codename`      | text                                        | ✅                                                 |
| Runtime  | Working Directory → `runtime.working_directory` (proton_run, native) | path + Browse (directory)                   | ✅ (Browse ⏭ YAN-2689)                             |
| Runtime  | Runner → `runtime.umu_preference` (proton_run)                       | select with "Use global default (…)"        | ✅                                                 |
| Runtime  | umu coverage hint                                                    | tooltip + hint                              | ⏭ YAN-2690                                         |
| Runtime  | Proton Path → `runtime.proton_path` (proton_run)                     | detected installs + path + Browse           | ✅ (Browse ⏭ YAN-2689)                             |
| Runtime  | ProtonDB lookup card and apply (Classic page only)                   | panel                                       | ⏭ YAN-776                                          |
| Trainer  | Trainer Path → `trainer.path`                                        | path + Browse (`.exe`)                      | ✅ (Browse ⏭ YAN-2689)                             |
| Trainer  | Trainer type (offline scoring) → `trainer.trainer_type`              | select over the catalog, Classic fallback   | ✅                                                 |
| Trainer  | Offline help button and modal                                        | modal                                       | ⏭ YAN-783                                          |
| Trainer  | Trainer Loading Mode → `trainer.loading_mode`                        | select                                      | ✅                                                 |
| Trainer  | Prefix dependencies → `trainer.required_protontricks`                | input + Add + removable chips               | ✅ (known-verb suggestions ⏭ YAN-2690)             |
| Trainer  | Network isolation → `launch.network_isolation`                       | checkbox, forced off for network trainers   | ✅                                                 |
| Trainer  | Trainer gamescope → `launch.trainer_gamescope` (Hero)                | checkbox + derived-config notice            | ✅ switch; full config panel ⏭ YAN-891             |
| Trainer  | Trainer Version (read-only) and Set Trainer Version                  | field + action                              | ⏭ YAN-777                                          |
| Media    | Cover / Portrait / Background → `game.custom_*_art_path` (Hero)      | text, source badge, Clear                   | ✅; previews, import, fetch ⏭ YAN-819              |
| Media    | Icon Path → `steam.launcher.icon_path` (non-native)                  | path + Browse (images)                      | ✅ (Browse ⏭ YAN-2689)                             |
| Other    | Custom environment variables (Classic page only)                     | key/value table                             | ⏭ YAN-885                                          |
| Other    | Load Profile selector and pin (Classic page only)                    | select + pin                                | ➖ the Library selects profiles; favorites YAN-861 |
| Other    | Profile name suggestions (`datalist`)                                | suggestions                                 | ⏭ YAN-2690                                         |
| Other    | Game metadata bar, runtime suggestion banner (Hero)                  | panels                                      | ⏭ YAN-2690                                         |
| Other    | Prefix dependencies panel, health block (Hero)                       | panels                                      | ⏭ YAN-806, YAN-783                                 |
| Other    | Review mode, autosave, rename, duplicate, delete                     | modes and modals                            | ⏭ YAN-887                                          |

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

| Classic command                     | Native                                                                                              | Test                                                            |
| ----------------------------------- | --------------------------------------------------------------------------------------------------- | --------------------------------------------------------------- |
| `profile_load` (no collection)      | `profiles.load` + `collections.apply_defaults(None)` + `clear_extra` + `normalize_profile_for_edit` | behavior: golden and every-section saves                        |
| `profile_save`                      | `apply_draft` (changed fields only) + `ProfileWriter::save`                                         | behavior: byte-identical with Classic and the M1-38 `save.toml` |
| `createEmptyProfile()`              | `empty_profile()`                                                                                   | view-model `app` tests, behavior new-profile save               |
| `list_proton_installs`              | `steam.list_proton_installs` on load, Reload, and a changed Steam root on blur or pick              | view-model async tests                                          |
| `default_steam_client_install_path` | `steam.default_client_install_path` in the editor context                                           | view-model tests                                                |
| `get_trainer_type_catalog`          | `offline.trainer_type_catalog` in the editor context                                                | view-model tests                                                |
| `settings_load` (umu default)       | `settings.load` in the editor context                                                               | —                                                               |
| `auto_populate_steam`               | `steam.auto_populate`                                                                               | view-model async tests                                          |
| `normalize_host_path` (Host)        | `resolve_picked_host_path_default` after the chooser                                                | bridge tests                                                    |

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
- [ ] Portal pickers in Flatpak on GNOME and KDE: YAN-2689 (needs Yandy).
- [ ] Steam Deck Desktop Mode: YAN-2493.
